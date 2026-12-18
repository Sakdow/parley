use protocol::{PastSession, Timestamp};
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

/// What is read at each end of a file. A conversation can have hundreds of megabytes.
const WINDOW: u64 = 64 * 1024;
const TITLE_CHARS: usize = 120;
/// Claude Code cuts a longer folder name here and adds a hash.
const FOLDER_CHARS: usize = 200;

/// Text that Claude Code or an editor puts in a message of the user.
const ADDED: [&str; 7] =
    ["ide_", "command-", "local-command-", "system-reminder", "task-notification", "bash-", "user-prompt-submit-hook"];

/// The conversations of Claude Code in `cwd`, from the most recent. `projects_dir` is `~/.claude/projects`.
///
/// It reads the two ends of each file, so call it outside the async threads.
#[tracing::instrument(skip_all, fields(files, found))]
pub fn past_sessions(projects_dir: &Path, cwd: &Path) -> Vec<PastSession> {
    let name = folder_name(cwd);
    let folders = std::fs::read_dir(projects_dir).into_iter().flatten().flatten();
    let folders = folders.filter(|entry| {
        let entry = entry.file_name();
        let entry = entry.to_string_lossy();
        entry == name || (name.len() > FOLDER_CHARS && entry.starts_with(&name[..FOLDER_CHARS]))
    });
    let files: Vec<PathBuf> = folders
        .flat_map(|folder| std::fs::read_dir(folder.path()).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    let mut sessions: Vec<PastSession> = files.iter().filter_map(|path| read(path, cwd)).collect();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.at));
    let span = tracing::Span::current();
    span.record("files", files.len());
    span.record("found", sessions.len());
    sessions
}

fn folder_name(cwd: &Path) -> String {
    let text = cwd.to_string_lossy();
    text.encode_utf16()
        .map(|unit| char::from_u32(unit.into()).filter(char::is_ascii_alphanumeric).unwrap_or('-'))
        .collect()
}

fn read(path: &Path, cwd: &Path) -> Option<PastSession> {
    let session = path.file_stem()?.to_str()?.to_owned();
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    let mut head = Vec::new();
    file.by_ref().take(WINDOW).read_to_end(&mut head).ok()?;
    let mut tail = Vec::new();
    if meta.len() > WINDOW {
        file.seek(SeekFrom::Start(WINDOW.max(meta.len() - WINDOW))).ok()?;
        file.take(WINDOW).read_to_end(&mut tail).ok()?;
    }
    let facts = Facts::of(&[head, tail]);
    // Two folders can have the same cleaned name.
    if facts.cwd.as_deref().is_some_and(|found| found != cwd) {
        return None;
    }
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let turns = facts.turns.max(facts.prompts).max(1);
    let at = Timestamp(modified.as_millis() as i64);
    Some(PastSession { session, title: facts.title()?, cwd: cwd.to_owned(), at, turns })
}

#[derive(Default)]
struct Facts {
    cwd: Option<PathBuf>,
    /// The name that the user gave.
    chosen: Option<String>,
    written: Option<String>,
    first: Option<String>,
    last: Option<String>,
    command: Option<String>,
    /// The counter that Claude Code writes in each message.
    turns: u32,
    prompts: u32,
}

impl Facts {
    fn of(windows: &[Vec<u8>]) -> Self {
        let mut facts = Self::default();
        for line in windows.iter().flat_map(|window| window.split(|b| *b == b'\n')) {
            // A window cuts its first or its last line.
            if let Ok(row) = serde_json::from_slice::<Value>(line) {
                facts.add(&row);
            }
        }
        facts
    }

    fn add(&mut self, row: &Value) {
        let text = |key: &str| row[key].as_str().map(str::to_owned);
        if self.cwd.is_none() {
            self.cwd = row["cwd"].as_str().map(PathBuf::from);
        }
        match row["type"].as_str().unwrap_or_default() {
            "custom-title" => self.chosen = text("customTitle"),
            "ai-title" => self.written = text("aiTitle"),
            "summary" => self.written = text("summary"),
            "last-prompt" => self.last = text("lastPrompt"),
            "user" if row["isMeta"] != true && row["isSidechain"] != true && row["isCompactSummary"] != true => {
                let turn = row["turnPosition"]["turnIndex"].as_u64().unwrap_or_default();
                self.turns = self.turns.max(turn.min(u32::MAX.into()) as u32);
                let content = &row["message"]["content"];
                let blocks = content.as_array().into_iter().flatten().filter_map(|block| block["text"].as_str());
                let Some(text) = content.as_str().or_else(|| blocks.into_iter().next()) else { return };
                match typed(text) {
                    Typed::Text(text) if text.starts_with("[Request interrupted") => {}
                    Typed::Text(text) => {
                        self.prompts += 1;
                        self.first.get_or_insert(text);
                    }
                    Typed::Command(name) => {
                        self.command.get_or_insert(name);
                    }
                    Typed::Nothing => {}
                }
            }
            _ => {}
        }
    }

    fn title(self) -> Option<String> {
        let last = self.last.and_then(|text| match typed(&text) {
            Typed::Text(text) => Some(text),
            _ => None,
        });
        let title = self.chosen.or(self.written).filter(|title| !title.trim().is_empty());
        let title = title.or(self.first).or(last).or(self.command)?;
        Some(short(&title))
    }
}

enum Typed {
    Text(String),
    Command(String),
    Nothing,
}

/// The part of a message that the user typed.
fn typed(text: &str) -> Typed {
    let (mut rest, mut command) = (text.trim_start(), None);
    while let Some((tag, body, after)) = block(rest) {
        if tag == "command-name" {
            command = Some(body.trim().to_owned());
        }
        rest = after.trim_start();
    }
    match (rest.trim_end(), command) {
        (_, Some(command)) => Typed::Command(command),
        ("", None) => Typed::Nothing,
        (text, None) => Typed::Text(text.to_owned()),
    }
}

/// The tag, the content and the rest, if the text starts with a block that the user did not type.
fn block(text: &str) -> Option<(&str, &str, &str)> {
    let (tag, after) = text.strip_prefix('<')?.split_once('>')?;
    let tag = tag.split_whitespace().next()?;
    if !ADDED.iter().any(|added| tag.starts_with(added)) {
        return None;
    }
    let (body, rest) = after.split_once(&format!("</{tag}>"))?;
    Some((tag, body, rest))
}

fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(TITLE_CHARS) {
        Some((cut, _)) => format!("{}…", line[..cut].trim_end()),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{fs, time::Duration};

    struct Projects(tempfile::TempDir);

    impl Projects {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn write(&self, cwd: &str, session: &str, age_secs: u64, rows: &[Value]) {
            let folder = self.0.path().join(folder_name(Path::new(cwd)));
            fs::create_dir_all(&folder).unwrap();
            let path = folder.join(format!("{session}.jsonl"));
            let text: String = rows.iter().map(|row| format!("{row}\n")).collect();
            fs::write(&path, text).unwrap();
            let at = UNIX_EPOCH + Duration::from_secs(2_000_000 - age_secs);
            File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
        }

        fn list(&self, cwd: &str) -> Vec<PastSession> {
            past_sessions(self.0.path(), Path::new(cwd))
        }
    }

    fn user(cwd: &str, text: &str, turn: u32) -> Value {
        json!({"type": "user", "cwd": cwd, "message": {"role": "user", "content": text}, "turnPosition": {"turnIndex": turn}})
    }

    #[test]
    fn the_title_is_the_first_message_and_the_order_is_the_date() {
        let projects = Projects::new();
        projects.write(
            "/w/a_b",
            "old",
            100,
            &[json!({"type": "session-owner"}), user("/w/a_b", "Fix  the\nparser", 1)],
        );
        projects.write("/w/a_b", "new", 5, &[user("/w/a_b", "Add a test", 1), user("/w/a_b", "And another", 2)]);
        let list = projects.list("/w/a_b");
        let seen: Vec<_> = list.iter().map(|s| (s.session.as_str(), s.title.as_str(), s.turns)).collect();
        assert_eq!(seen, [("new", "Add a test", 2), ("old", "Fix the parser", 1)]);
        assert_eq!(list[0].at, Timestamp(1_999_995_000));
        assert_eq!(list[0].cwd, Path::new("/w/a_b"));
    }

    #[test]
    fn two_folders_with_the_same_cleaned_name_do_not_mix() {
        let projects = Projects::new();
        projects.write("/w/a-b", "one", 1, &[user("/w/a-b", "One", 1)]);
        projects.write("/w/a_b", "two", 1, &[user("/w/a_b", "Two", 1)]);
        assert_eq!(projects.list("/w/a-b").len(), 1);
        assert_eq!(projects.list("/w/a_b")[0].title, "Two");
        assert!(projects.list("/w/other").is_empty());
        assert!(past_sessions(Path::new("/nowhere"), Path::new("/w")).is_empty());
    }

    #[test]
    fn a_stored_title_wins_and_the_last_one_counts() {
        let projects = Projects::new();
        let ai = json!({"type": "ai-title", "aiTitle": "Parser work"});
        let custom = |title: &str| json!({"type": "custom-title", "customTitle": title});
        projects.write("/w", "a", 1, &[user("/w", "Hello", 1), ai.clone()]);
        projects.write("/w", "b", 2, &[user("/w", "Hello", 1), custom("One"), custom("Two"), ai]);
        let titles: Vec<_> = projects.list("/w").into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Parser work", "Two"]);
    }

    #[test]
    fn a_long_file_is_read_by_its_ends() {
        let projects = Projects::new();
        let filler = json!({"type": "assistant", "message": {"content": "x".repeat(5000)}});
        let mut rows = vec![user("/w", "Start here", 1)];
        rows.extend(std::iter::repeat_n(filler, 60));
        rows.extend([user("/w", "The end", 41), json!({"type": "custom-title", "customTitle": "Long one"})]);
        projects.write("/w", "long", 1, &rows);
        let list = projects.list("/w");
        assert_eq!((list[0].title.as_str(), list[0].turns), ("Long one", 41));
    }

    #[test]
    fn the_text_that_the_user_did_not_type_is_no_title() {
        let projects = Projects::new();
        let meta = json!({"type": "user", "isMeta": true, "cwd": "/w", "message": {"content": "Caveat"}});
        let opened = "<ide_opened_file>The user opened /w/a.rs</ide_opened_file>\nExplain this";
        projects.write("/w", "ide", 1, &[meta.clone(), user("/w", opened, 1)]);
        let command = "<command-name>/compact</command-name>\n<command-args></command-args>";
        projects.write("/w", "command", 2, &[user("/w", command, 1)]);
        projects.write("/w", "html", 3, &[user("/w", "<div> is not closed, why?", 1)]);
        projects.write("/w", "empty", 4, &[meta, json!({"type": "session-owner"})]);
        let titles: Vec<_> = projects.list("/w").into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["Explain this", "/compact", "<div> is not closed, why?"]);
    }

    #[test]
    fn an_image_or_a_broken_line_does_not_stop_the_reading() {
        let projects = Projects::new();
        let blocks = json!([{"type": "image", "source": {}}, {"type": "text", "text": "Look at this"}]);
        let image = json!({"type": "user", "cwd": "/w", "message": {"content": blocks}});
        projects.write("/w", "image", 1, &[json!("broken"), image]);
        assert_eq!(projects.list("/w")[0].title, "Look at this");
        assert_eq!(short(&"é".repeat(300)).chars().count(), TITLE_CHARS + 1);
    }

    #[test]
    fn the_folder_name_follows_claude_code() {
        assert_eq!(folder_name(Path::new("/home/dev/my_app.v2")), "-home-dev-my-app-v2");
        let projects = Projects::new();
        let cwd = format!("/w/{}", "a".repeat(300));
        let folder = projects.0.path().join(format!("{}-k3j2", &folder_name(Path::new(&cwd))[..FOLDER_CHARS]));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("s.jsonl"), user(&cwd, "Deep", 1).to_string()).unwrap();
        assert_eq!(projects.list(&cwd)[0].title, "Deep");
    }
}
