//! The values of the messages about a pull request. The app gives all that it knows, so Claude spends its time on proof,
//! and it says what it could not read.

use crate::{
    Commits, Discussion, OnDisk, about, news,
    prompt::{language, name},
};
use prompts::{Values, line};
use protocol::{
    ArchMap, DiffLine, FileDiff, FileStatus, LineKind, Pull, Repo, ReviewMessage, ReviewSettings, Timestamp,
};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

/// What the app knows about a pull request. A part that the engine could not read is `None`, with its reason in
/// `unread`.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub pull: &'a Pull,
    pub files: Option<&'a [FileDiff]>,
    pub commits: Option<&'a Commits>,
    pub map: Option<&'a ArchMap>,
    pub discussion: Option<&'a Discussion>,
    /// Each ticket that the pull request names, as Claude reads it.
    pub tickets: &'a [String],
    /// The key of each ticket that Claude read, and its last change that the app knows.
    pub dates: &'a [(String, Timestamp)],
    /// The points of the earlier passes and of the user on the pull request.
    pub points: &'a [ReviewMessage],
    /// The commit that Claude read before in the same conversation. `None` if it is the one of today.
    pub before: Option<&'a str>,
    pub place: Place<'a>,
    /// One line for each submodule of the head commit.
    pub submodules: &'a [String],
    /// Each part that is missing, and why. The missing parts of `discussion` and the checks that did not come are not
    /// in this list.
    pub unread: &'a [(String, String)],
    /// The logs and the files that the engine wrote for Claude. `None` when it wrote none, so the text has their
    /// addresses.
    pub disk: Option<&'a OnDisk>,
}

/// Where Claude finds the files of the pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// The current folder has them, at the head commit.
    Here,
    /// This clone has both commits, on another branch.
    Clone(&'a Path),
    /// No clone is on the disk. The app wrote the whole diff in this file.
    Patch(&'a Path),
    /// No clone is on the disk, and the app could not read the diff.
    Nowhere,
}

impl Place<'_> {
    /// How to start a command of Git that reads the two commits.
    fn git(self) -> String {
        match self {
            Self::Here => "git".into(),
            Self::Clone(path) => format!("git -C {}", path.display()),
            Self::Patch(_) | Self::Nowhere => String::new(),
        }
    }

    fn patch(self) -> String {
        if let Self::Patch(path) = self { path.display().to_string() } else { String::new() }
    }
}

impl Known<'_> {
    fn map_text(&self) -> String {
        self.map.map(about::map).unwrap_or_default()
    }

    fn files_text(&self) -> String {
        let Pull { base, head, .. } = self.pull;
        let unread = || "(the app could not read the diff)".to_string();
        self.files.map_or_else(unread, |files| about::files(files, &base.sha, &head.sha, &self.place.git()))
    }

    fn facts_text(&self) -> String {
        about::facts(self.pull, self.me(), self.disk)
    }

    fn talks_text(&self) -> String {
        self.discussion.map(|discussion| about::talks_of(discussion, &self.now())).unwrap_or_default()
    }

    /// The login of the user. Without the discussion, only a pull request of the user tells it.
    pub(crate) fn me(&self) -> &str {
        let author = if self.pull.mine { self.pull.author.as_str() } else { "" };
        self.discussion.map_or(author, |discussion| &discussion.me)
    }

    pub(crate) fn now(&self) -> about::Now<'_> {
        about::Now { head: &self.pull.head.sha, files: self.files, disk: self.disk }
    }

    /// One line for each part that Claude does not have.
    pub(crate) fn missing(&self) -> String {
        let checks = about::old_checks(self.pull);
        let parts = self.discussion.iter().flat_map(|discussion| &discussion.unread).chain(&checks);
        let lines = self.unread.iter().chain(parts).map(|(part, why)| format!("- {}: {}", line(part), line(why)));
        lines.collect::<Vec<_>>().join("\n")
    }
}

/// The values of the text that says all that the app knows about a pull request.
pub fn about(known: &Known) -> Values {
    let pull = known.pull;
    let (base, head) = (&pull.base.sha, &pull.head.sha);
    let is_silent = |all: &Discussion| all.talks.is_empty() && all.unread.is_empty() && all.unsent.is_empty();
    let clone = match known.place {
        Place::Clone(path) => path.display().to_string(),
        Place::Here | Place::Patch(_) | Place::Nowhere => String::new(),
    };
    Values::default()
        .with("pull", name(pull))
        .with("pull_request", known.facts_text())
        .with("checks", about::checks(pull, known.disk))
        .with(
            "commits",
            known.commits.map(|all| about::commits(all, base, head, &known.place.git())).unwrap_or_default(),
        )
        .with("tickets", known.tickets.join("\n\n"))
        .with("base", base)
        .with("head", head)
        .with("before", known.before.unwrap_or_default())
        .with("git", known.place.git())
        .with("intent", pull.review.intent.trim())
        .with("focus", pull.review.focus.trim())
        .with("files", known.files_text())
        .flag("here", known.place == Place::Here)
        .with("clone", clone)
        .with("patch", known.place.patch())
        .with("submodules", if known.place == Place::Here { known.submodules.join("\n") } else { String::new() })
        .with("map", known.map_text())
        .with("talks", known.talks_text())
        .flag("silent", known.discussion.is_some_and(is_silent))
        .with("points", about::points(known.points))
        .with("unread", known.missing())
}

/// The values of the request that starts a pass. `about` is the text of [`about`]. The parts have their own values too,
/// for a text of the user that places them alone.
pub fn values(known: &Known, about: &str, repos: &[Repo], copy: Option<&Path>, settings: &ReviewSettings) -> Values {
    let pull = known.pull;
    let repos = repos.iter().map(|repo| format!("- {} in `{}`", repo.name, repo.path.display()));
    Values::default()
        .with("about", about.trim())
        .with("pull", name(pull))
        .with("pull_request", known.facts_text())
        .with("checks", about::checks(pull, known.disk))
        .with("base", &pull.base.sha)
        .with("head", &pull.head.sha)
        .with("intent", pull.review.intent.trim())
        .with("focus", pull.review.focus.trim())
        .with("files", known.files_text())
        .with("map", known.map_text())
        .with("talks", known.talks_text())
        .with("points", about::points(known.points))
        .with("repos", repos.collect::<Vec<_>>().join("\n"))
        .with("copy", copy.map(|path| path.display().to_string()).unwrap_or_default())
        .with("language", language(&settings.language))
        .flag("short", settings.short)
}

/// The values of what Claude reads before a question of the user: the whole pull request in `about`, or the `news` of a
/// conversation that has it.
pub fn talk(known: &Known, about: &str, news: Option<Values>) -> Values {
    let pull = known.pull;
    news.unwrap_or_else(news::nothing)
        .with("about", about.trim())
        .with("pull", name(pull))
        .with("base", &pull.base.sha)
        .with("head", &pull.head.sha)
        .with("git", known.place.git())
        .with("patch", known.place.patch())
        .flag("here", known.place == Place::Here)
}

/// The folder where a conversation changes the code of a pull request.
#[derive(Debug, Clone, Default)]
pub struct Folder {
    pub path: PathBuf,
    /// Its branch or its commit, in words.
    pub on: String,
    /// It has the last commit of the pull request.
    pub has: bool,
    /// The branch of the pull request has the name of a branch that is not its own, such as the `main` of a fork.
    pub shares_name: bool,
    /// The folder is not on the branch of the pull request.
    pub apart: bool,
    /// Why the app could not get the last commit. Empty if it is there.
    pub why: String,
}

/// The values of the text that says where the pull request is, for a conversation that changes its code.
pub fn place(pull: &Pull, folder: Option<Folder>) -> Values {
    let Folder { path, on, has, shares_name, apart, why } = folder.unwrap_or_default();
    Values::default()
        .with("pull", name(pull))
        .with("path", path.display().to_string())
        .with("folder", on)
        .with("why", why)
        .flag("own", !shares_name)
        .flag("apart", apart)
        .with("branch", prompts::name(&pull.head.branch))
        .with("base", &pull.base.sha)
        .with("head", &pull.head.sha)
        .flag("has", has)
}

/// The whole diff as a file that Claude can read.
pub fn patch(files: &[FileDiff]) -> String {
    let mut text = String::new();
    for file in files {
        let path = prompts::name(&file.path);
        let before = file.old_path.as_deref().map_or_else(|| path.clone(), prompts::name);
        let _ = writeln!(text, "diff --git a/{before} b/{path}");
        match file.status {
            FileStatus::Added => text.push_str("new file\n"),
            FileStatus::Deleted => text.push_str("deleted file\n"),
            FileStatus::Renamed => {
                let _ = writeln!(text, "rename from {before}\nrename to {path}");
            }
            FileStatus::Modified => {}
        }
        if file.binary {
            text.push_str("Binary file\n");
        }
        if file.cut {
            let _ =
                writeln!(text, "Too large: its {} new lines and {} old lines are not here", file.added, file.removed);
        }
        for hunk in &file.hunks {
            let count =
                |side: fn(&DiffLine) -> Option<u32>| hunk.lines.iter().filter(|line| side(line).is_some()).count();
            let (old, new) = (count(|line| line.old), count(|line| line.new));
            let _ = writeln!(text, "@@ -{},{old} +{},{new} @@ {}", hunk.old_start, hunk.new_start, hunk.context);
            for line in &hunk.lines {
                let sign = match line.kind() {
                    LineKind::Same => ' ',
                    LineKind::Added => '+',
                    LineKind::Removed => '-',
                };
                let _ = writeln!(text, "{sign}{}", line.text);
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Commit, RemoteRemark, Talk, message::tests::message};
    use prompts::{Original, template::render};
    use protocol::{
        Anchor, Change3, Check, CheckState, Checks, DiffSide, FileStatus, Link, MessageKind, MessageState, Module,
        Reader, RemovedName, Review, Timestamp, fixtures,
    };

    fn known(pull: &Pull) -> Known<'_> {
        Known {
            pull,
            files: None,
            commits: None,
            map: None,
            discussion: None,
            tickets: &[],
            points: &[],
            before: None,
            place: Place::Here,
            submodules: &[],
            dates: &[],
            unread: &[],
            disk: None,
        }
    }

    fn text(original: &Original, values: &Values) -> String {
        render(original.text, values).unwrap()
    }

    /// The whole message that starts a pass.
    fn pass(known: &Known, repos: &[Repo], copy: Option<&Path>, settings: &ReviewSettings) -> String {
        let about = text(&prompts::PULL, &about(known));
        text(&prompts::REVIEW, &values(known, &about, repos, copy, settings).with("since", ""))
    }

    #[test]
    fn a_pull_request_of_the_user_says_so_without_its_discussion() {
        let pull = Pull { mine: true, author: "sam".into(), ..fixtures::pull("p") };
        assert_has(&known(&pull).facts_text(), &["sam (the user)"]);
        let other = Pull { mine: false, ..pull };
        assert!(!known(&other).facts_text().contains("(the user)"));
    }

    fn assert_has(text: &str, parts: &[&str]) {
        for part in parts {
            assert!(text.contains(part), "{part}\n---\n{text}");
        }
    }

    #[test]
    fn a_pass_gives_all_that_the_app_knows() {
        let review = Review {
            intent: "Nothing breaks for the nodes".into(),
            focus: "The key of the row".into(),
            ..Review::default()
        };
        let check = Check {
            name: "lint".into(),
            state: CheckState::Failure,
            detail: "1 error".into(),
            url: "https://ci.test/1".into(),
        };
        let checks = Checks { state: Some(CheckState::Failure), all: vec![check] };
        let pull = Pull { review, checks: Some(checks), body: "The why.".into(), ..fixtures::pull("pr_1") };
        let file = FileDiff {
            path: "src/store.py".into(),
            old_path: None,
            status: FileStatus::Modified,
            added: 12,
            removed: 3,
            hunks: Vec::new(),
            binary: false,
            cut: false,
        };
        let commit = Commit {
            sha: "b".repeat(40),
            author: "heron".into(),
            at: Timestamp(0),
            message: "feat: the key\n\nBecause.".into(),
        };
        let commits = Commits { list: vec![commit], count: 1 };
        let anchor = Anchor { path: "src/store.py".into(), side: DiffSide::Old, line: 9, text: String::new() };
        let reader = Reader { repo: "nodes".into(), path: "node.ts".into(), line: 12, text: String::new() };
        let removed =
            RemovedName { name: "full_text".into(), anchor, readers: vec![reader], common: false, ignored: false };
        let module = Module {
            id: "src/store.py".into(),
            label: "store".into(),
            files: 1,
            lines_before: 90,
            lines_after: 99,
            added: 12,
            removed: 3,
            change: Change3::Changed,
        };
        let link = Link { from: "src/api.py".into(), to: "src/store.py".into(), change: Change3::Added, line: None };
        let map = ArchMap { modules: vec![module], links: vec![link], removed: vec![removed], ..ArchMap::default() };
        let remark = RemoteRemark {
            id: 1,
            author: "wren".into(),
            body: "Why this key?".into(),
            at: Timestamp(0),
            place: Some(("src/store.py".into(), DiffSide::New, 4)),
            ..RemoteRemark::default()
        };
        let talk = Talk { place: remark.place.clone(), messages: vec![remark], resolved: false, waits: true };
        let discussion = Discussion { talks: vec![talk], me: "me".into(), ..Discussion::default() };
        let point = ReviewMessage {
            original: Some("x".into()),
            state: MessageState::Discarded,
            ..message("m", MessageKind::Nitpick, "Name of the key", "x")
        };
        let known = Known {
            files: Some(&[file]),
            commits: Some(&commits),
            map: Some(&map),
            discussion: Some(&discussion),
            tickets: &["<ticket key=\"SHOP-12\">\nThe row has no key.\n</ticket>".into()],
            points: &[point],
            before: Some("0ld"),
            ..known(&pull)
        };
        let repos = [fixtures::repo("nodes", "/work/nodes")];
        let text = pass(&known, &repos, Some(Path::new("/state/copies/pr-7")), &ReviewSettings::default());
        assert_has(
            &text,
            &[
                "team/repo#7",
                "The why.",
                "1 failed.\n<checks>\n- `lint`: failed. 1 error\n  Log: https://ci.test/1",
                "Nothing breaks for the nodes",
                "The key of the row",
                "feat: the key\n\nBecause.",
                "The row has no key.",
                "- `src/store.py`: changed, +12 -3",
                &format!("git diff {} {}", pull.base.sha, pull.head.sha),
                &format!("git diff 0ld {}", pull.head.sha),
                "- `src/api.py` reads `src/store.py`: new",
                "- `full_text`: still read by nodes `node.ts` line 12",
                "`src/store.py`, line 4:\n<remark by=\"wren\" on=\"1970-01-01 00:00 UTC\">\nWhy this key?",
                "Name of the key\n\nx\n</point>",
                "- nodes in `/work/nodes`",
                "`/state/copies/pr-7` is a copy",
                "`add_point`",
                "`finish_review`",
                "in French",
                "in 2 to 4 sentences",
                "Post nothing on the forge",
            ],
        );
        for gone in ["What the app could not read", "Nobody wrote", "{{"] {
            assert!(!text.contains(gone), "{gone}\n---\n{text}");
        }
    }

    #[test]
    fn a_part_that_the_app_could_not_read_says_so() {
        let settings = ReviewSettings { language: "en".into(), short: false, ..ReviewSettings::default() };
        let pull = fixtures::pull("pr_1");
        let unread = [("The comments".to_string(), "The forge does not answer".to_string())];
        let text = pass(&Known { unread: &unread, ..known(&pull) }, &[], None, &settings);
        assert_has(
            &text,
            &[
                "(the app could not read the diff)",
                "The app could not read the checks",
                "- The comments: The forge does not answer",
                "You have no copy",
                "in English",
            ],
        );
        for gone in ["The user says", "The user asks", "### The map", "Nobody wrote", "### Your points", "2 to 4"] {
            assert!(!text.contains(gone), "{gone}\n---\n{text}");
        }
    }

    #[test]
    fn a_silent_pull_request_is_not_an_unread_one() {
        let pull = fixtures::pull("pr_1");
        let text = text(&prompts::PULL, &about(&Known { discussion: Some(&Discussion::default()), ..known(&pull) }));
        assert_has(&text, &["Nobody wrote on the pull request."]);
        assert!(!text.contains("What the app could not read"), "{text}");
    }

    #[test]
    fn a_small_part_that_did_not_come_hides_nothing_else() {
        let why = || "The forge does not answer.".to_string();
        let unread = vec![("The messages of the conversation".to_string(), why())];
        let discussion = Discussion { unread, ..Discussion::default() };
        let checks = Checks { state: None, all: Vec::new() };
        let read_at = Some(Timestamp(951_782_400_000));
        let pull =
            Pull { checks: Some(checks), checks_at: read_at, checks_failed: Some(why()), ..fixtures::pull("pr_1") };
        let text = text(&prompts::PULL, &about(&Known { discussion: Some(&discussion), ..known(&pull) }));
        assert_has(
            &text,
            &[
                "These are the checks of 2000-02-29 00:00 UTC. The app could not read them again",
                "- The messages of the conversation: The forge does not answer.",
                "- The checks of now. The ones here are of 2000-02-29 00:00 UTC: The forge does not answer.",
            ],
        );
        assert!(!text.contains("Nobody wrote"), "{text}");
    }

    #[test]
    fn the_place_of_the_files_depends_on_the_conversation() {
        let pull = fixtures::pull("pr_1");
        let at = |place| text(&prompts::PULL, &about(&Known { place, ..known(&pull) }));
        let diff = format!("diff {} {}", pull.base.sha, pull.head.sha);
        assert_has(&at(Place::Here), &["The current folder has the files", &format!("`git {diff}`")]);
        let other = at(Place::Clone(Path::new("/work/repo")));
        assert_has(&other, &[&format!("`git -C /work/repo {diff}`")]);
        assert!(!other.contains("The current folder has the files"), "{other}");
        assert!(!at(Place::Nowhere).contains("git "));
    }

    #[test]
    fn a_question_gets_the_pull_request_one_time_then_only_what_changed() {
        let pull = fixtures::pull("pr_1");
        let first = text(&prompts::REVIEW_TALK, &talk(&known(&pull), "ALL OF IT", None));
        assert_has(&first, &["ALL OF IT", "team/repo#7"]);
        assert!(!first.contains("changed since"), "{first}");
        let news = |values: &[(&'static str, &str)]| {
            values.iter().fold(news::nothing(), |all, (name, value)| all.with(name, *value))
        };
        let later = |place, values: &[(&'static str, &str)]| {
            text(&prompts::REVIEW_TALK, &talk(&Known { place, ..known(&pull) }, "", Some(news(values))))
        };
        let commits = later(Place::Here, &[("before", "0ld")]);
        let diff = format!("`git diff 0ld {}`", pull.head.sha);
        assert_has(&commits, &["new commits", &diff, "The current folder has the files", "`read_review`"]);
        for gone in ["What the app knows", "The checks of now", "What people wrote", "The points that", "It goes into"]
        {
            assert!(!commits.contains(gone), "{gone}\n---\n{commits}");
        }
        let far = later(Place::Patch(Path::new("/state/pr.diff")), &[("before", "0ld")]);
        assert_has(&far, &["The whole diff of now is in `/state/pr.diff`", "does not have the files of this commit"]);
        assert!(!far.contains("git ") && !far.contains("The current folder has"), "{far}");
        let other = later(Place::Clone(Path::new("/work/repo")), &[("into", "next"), ("checks", "2 failed.")]);
        let whole = format!("`git -C /work/repo diff {} {}`", pull.base.sha, pull.head.sha);
        assert_has(&other, &["into the branch `next`", &whole, "The checks of now:\n\n2 failed."]);
        assert!(!other.contains("new commits"), "{other}");
    }

    #[test]
    fn a_computer_without_a_clone_reads_the_whole_diff_in_a_file() {
        let line = |old, new, text: &str| DiffLine { old, new, text: text.into() };
        let hunk = protocol::Hunk {
            old_start: 1,
            new_start: 1,
            context: "fn main()".into(),
            lines: vec![line(Some(1), Some(1), "same"), line(Some(2), None, "old"), line(None, Some(2), "new")],
        };
        let file = |path: &str, status| FileDiff {
            path: path.into(),
            old_path: None,
            status,
            added: 1,
            removed: 1,
            hunks: Vec::new(),
            binary: false,
            cut: false,
        };
        let moved = FileDiff { old_path: Some("a.rs".into()), hunks: vec![hunk], ..file("b.rs", FileStatus::Renamed) };
        let large = FileDiff { cut: true, added: 9_000, ..file("data.json", FileStatus::Added) };
        let image = FileDiff { binary: true, ..file("logo.png", FileStatus::Modified) };
        let text = patch(&[moved, large, image]);
        assert_has(
            &text,
            &[
                "diff --git a/a.rs b/b.rs\nrename from a.rs\nrename to b.rs\n",
                "@@ -1,2 +1,2 @@ fn main()\n same\n-old\n+new\n",
                "b/data.json\nnew file\nToo large: its 9000 new lines and 1 old lines are not here\n",
                "b/logo.png\nBinary file\n",
            ],
        );
    }

    #[test]
    fn a_submodule_shows_only_when_the_current_folder_has_the_files() {
        let pull = fixtures::pull("pr_1");
        let lines = ["- `lib` at the commit abc. Its files are not on this computer.".to_string()];
        let at = |place| text(&prompts::PULL, &about(&Known { place, submodules: &lines, ..known(&pull) }));
        assert_has(&at(Place::Here), &["These folders are submodules", &lines[0]]);
        assert!(!at(Place::Nowhere).contains("submodules"));
    }

    #[test]
    fn a_correction_knows_whether_its_folder_has_the_pull_request() {
        let pull = fixtures::pull("pr_1");
        let at = |folder| text(&prompts::PLACE, &place(&pull, folder));
        let folder = |on: &str, has| Folder { path: "/work/repo".into(), on: on.into(), has, ..Folder::default() };
        let good = at(Some(folder("the branch `feature`", true)));
        assert_has(&good, &["`/work/repo` has the last commit", "team/repo#7", "the branch `feature`"]);
        let old = at(Some(folder("the branch `main`", false)));
        assert_has(&old, &["CAUTION", "does not have the last commit", "git merge --ff-only", "`ask_decision`"]);
        assert!(!good.contains("CAUTION") && !old.contains("No folder"), "{good}{old}");
        assert_has(&at(None), &["CAUTION: No folder of this conversation"]);
        let same_name = at(Some(Folder { shares_name: true, ..folder("the branch `main`", false) }));
        assert_has(&same_name, &["Do not move the branch of this folder", "git diff"]);
        assert!(!same_name.contains("git merge"), "{same_name}");
        let why = "The computer is not on the network.".to_string();
        let silent = at(Some(Folder { why, ..folder("the branch `main`", false) }));
        assert_has(&silent, &["could not get this commit: The computer is not on the network.", "`ask_decision`"]);
        assert!(!silent.contains("git merge") && !silent.contains("git diff"), "{silent}");
        let other = "The app sends the change of this conversation on another branch";
        let apart = at(Some(Folder { apart: true, ..folder("the branch `work/total`", true) }));
        assert_has(&apart, &["`/work/repo` has the last commit", "The branch of the pull request is `feature`", other]);
        assert!(!good.contains(other), "{good}");
    }
}
