//! The front matter and the start of a Markdown file, without the rest of its content.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};
use yaml_rust2::{Yaml, YamlLoader};

/// A front matter that does not end before this size is read as content.
const HEAD_BYTES: u64 = 32 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Front {
    pub name: Option<String>,
    pub description: Option<String>,
    /// `None` if the file has no `paths` field, so it has no condition.
    pub paths: Option<Vec<String>>,
    /// Claude does not see the skill before the user calls it.
    pub manual: bool,
    /// The first heading of the content.
    pub heading: Option<String>,
    /// The first line of the content that is not empty.
    pub first_line: Option<String>,
}

/// The front matter of a file and the size of the file.
pub(crate) fn read(path: &Path) -> io::Result<(Front, u32)> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    let mut head = Vec::with_capacity(meta.len().min(HEAD_BYTES) as usize);
    file.take(HEAD_BYTES).read_to_end(&mut head)?;
    Ok((parse(&String::from_utf8_lossy(&head)), u32::try_from(meta.len()).unwrap_or(u32::MAX)))
}

/// The YAML between the two `---` lines, then the content.
pub(crate) fn split(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let is_mark = |line: &str| line.trim_end() == "---";
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|line| is_mark(line)) else { return (None, text) };
    let mut at = first.len();
    for line in lines {
        if is_mark(line) {
            return (Some(&text[first.len()..at]), &text[at + line.len()..]);
        }
        at += line.len();
    }
    (None, text)
}

pub(crate) fn parse(text: &str) -> Front {
    let (yaml, body) = split(text);
    let fields = yaml.and_then(load).unwrap_or(Yaml::Null);
    let text_of = |key: &str| scalar(&fields[key]).filter(|value| !value.is_empty());
    let description = match (text_of("description"), text_of("when_to_use")) {
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.or(b),
    };
    let mut lines = body.lines().map(str::trim).filter(|line| !line.is_empty());
    let heading = body
        .lines()
        .find_map(|line| line.trim_start().strip_prefix('#'))
        .map(|rest| rest.trim_start_matches('#').trim().to_string())
        .filter(|rest| !rest.is_empty());
    Front {
        name: text_of("name"),
        description,
        paths: (!fields["paths"].is_badvalue() && !fields["paths"].is_null()).then(|| list(&fields["paths"])),
        manual: matches!(
            text_of("disable-model-invocation").as_deref().map(str::to_ascii_lowercase).as_deref(),
            Some("true" | "yes" | "on" | "1")
        ),
        heading,
        first_line: lines.next().map(|line| line.trim_start_matches(['#', ' ']).to_string()),
    }
}

/// Claude Code tries a second time with quotes around each value, so `paths: [src/**` is a text and not an error.
pub(crate) fn load(yaml: &str) -> Option<Yaml> {
    let first = |text: &str| YamlLoader::load_from_str(text).ok().and_then(|docs| docs.into_iter().next());
    first(yaml).or_else(|| first(&quote_values(yaml))).filter(|doc| doc.as_hash().is_some())
}

fn quote_values(yaml: &str) -> String {
    let mut out = String::with_capacity(yaml.len() + 16);
    for line in yaml.lines() {
        let field = line.split_once(": ").filter(|(key, value)| {
            let value = value.trim();
            !key.is_empty()
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                && !value.is_empty()
                && !value.starts_with(['"', '\'', '|', '>'])
        });
        match field {
            Some((key, value)) => {
                let value = value.trim().replace('\\', "\\\\").replace('"', "\\\"");
                out.push_str(&format!("{key}: \"{value}\""));
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

pub(crate) fn scalar(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(text) | Yaml::Real(text) => Some(text.split_whitespace().collect::<Vec<_>>().join(" ")),
        Yaml::Integer(number) => Some(number.to_string()),
        Yaml::Boolean(flag) => Some(flag.to_string()),
        _ => None,
    }
}

pub(crate) fn list(value: &Yaml) -> Vec<String> {
    match value {
        Yaml::Array(items) => items.iter().filter_map(|item| item.as_str().map(String::from)).collect(),
        other => other.as_str().map(String::from).into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_fields_of_a_skill() {
        let front = parse(
            "---\nname: deploy\ndescription: >\n  Deploys the app.\n  Safely.\nwhen_to_use: On a release.\n\
             disable-model-invocation: Yes\n---\n\n# Deploy\nbody",
        );
        assert_eq!(front.name.as_deref(), Some("deploy"));
        assert_eq!(front.description.as_deref(), Some("Deploys the app. Safely. On a release."));
        assert_eq!(front.heading.as_deref(), Some("Deploy"));
        assert!(front.manual);
        assert_eq!(front.paths, None);
    }

    #[test]
    fn paths_as_a_list_or_as_a_text() {
        let paths = |text: &str| parse(&format!("---\n{text}\n---\nx")).paths;
        assert_eq!(paths("paths:\n  - \"a/**\"\n  - b.ts"), Some(vec!["a/**".into(), "b.ts".into()]));
        assert_eq!(paths("paths: src/**/*.ts, docs/*.md"), Some(vec!["src/**/*.ts, docs/*.md".into()]));
        assert_eq!(paths("paths: []"), Some(vec![]));
        assert_eq!(paths("paths:"), None);
        assert_eq!(paths("title: x"), None);
    }

    #[test]
    fn broken_yaml_is_read_again_with_quotes() {
        let paths = |text: &str| parse(&format!("---\n{text}\n---\nx")).paths;
        assert_eq!(paths("paths: [src/**"), Some(vec!["[src/**".into()]));
        assert_eq!(paths("paths: *.ts"), Some(vec!["*.ts".into()]));
        assert_eq!(parse("---\ndescription: Use it: now\n---\n").description.as_deref(), Some("Use it: now"));
        assert_eq!(paths("paths:\n  - *.ts"), None);
    }

    #[test]
    fn a_file_without_front_matter_is_all_content() {
        assert_eq!(split("# T\n---\na: b\n---\n"), (None, "# T\n---\na: b\n---\n"));
        assert_eq!(split("---\na: b\n"), (None, "---\na: b\n"));
        assert_eq!(split("\u{feff}---\r\na: b\r\n---\r\nx"), (Some("a: b\r\n"), "x"));
        let front = parse("\n\n## Rules of the team\ntext");
        assert_eq!(front.heading.as_deref(), Some("Rules of the team"));
        assert_eq!(front.first_line.as_deref(), Some("Rules of the team"));
        assert_eq!(parse(""), Front::default());
    }

    #[test]
    fn a_long_file_gives_its_size_and_not_its_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        std::fs::write(&path, format!("---\nname: a\n---\n{}", "x".repeat(200_000))).unwrap();
        let (front, size) = read(&path).unwrap();
        assert_eq!((front.name.as_deref(), size), (Some("a"), 200_016));
        assert!(read(dir.path()).is_err());
    }
}
