//! The agents that a repository shares in `.claude/agents`, as profiles.

use crate::{front, sources::markdown_files};
use protocol::{Effort, Profile, Repo, Rights, kebab};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};
use yaml_rust2::Yaml;

/// The model of the conversation, in the words of Claude Code.
const INHERIT: &str = "inherit";

/// One profile for each file with a name, in the order of the paths. Its id has the name of the repository, so the
/// same file always gives the same one.
#[tracing::instrument(name = "context.profiles", skip_all)]
pub fn profiles(repo: &Repo) -> Vec<Profile> {
    markdown_files(&repo.path.join(".claude/agents")).iter().filter_map(|file| read(&repo.name, file)).collect()
}

/// The names of the agents that Claude Code finds in the `.claude` of these folders.
pub fn agent_names<'a>(folders: impl IntoIterator<Item = &'a Path>) -> HashSet<String> {
    let files = folders.into_iter().flat_map(|folder| markdown_files(&folder.join(".claude/agents")));
    let name = |file: PathBuf| {
        let text = fs::read_to_string(file).ok()?;
        front::scalar(&front::split(&text).0.and_then(front::load)?["name"])
    };
    files.filter_map(name).collect()
}

fn read(repo: &str, file: &Path) -> Option<Profile> {
    let text = fs::read_to_string(file).ok()?;
    let (yaml, body) = front::split(&text);
    let fields = yaml.and_then(front::load)?;
    let text_of = |key: &str| front::scalar(&fields[key]).filter(|value| !value.is_empty());
    let name = text_of("name")?;
    let effort = text_of("effort").and_then(|name| Effort::ALL.into_iter().find(|effort| effort.flag() == name));
    Some(Profile {
        id: kebab(&format!("{repo} {name}")),
        name: title(&name),
        does: text_of("description").map(|text| first_sentence(&text)).unwrap_or_default(),
        prompt: body.trim().into(),
        model: text_of("model").filter(|model| model != INHERIT),
        effort,
        rights: rights(&fields),
        ..Profile::default()
    })
}

/// "Code reviewer" from `code-reviewer`.
fn title(name: &str) -> String {
    let name = name.replace(['-', '_'], " ");
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn first_sentence(text: &str) -> String {
    let end = text.find(". ").map_or(text.len(), |at| at + 1);
    text[..end].trim_end_matches('.').into()
}

/// A file without `tools` gives all of them.
fn rights(fields: &Yaml) -> Rights {
    let words = |key: &str| {
        let words: Vec<String> = front::list(&fields[key]);
        words.iter().flat_map(|text| text.split(',')).map(|word| word.trim().to_string()).collect::<Vec<_>>()
    };
    let (given, refused) = (words("tools"), words("disallowedTools"));
    // `Bash(git diff:*)` is a part of `Bash`.
    let is = |word: &String, tool: &str| word.split('(').next() == Some(tool);
    let has = |tools: &[&str]| {
        tools.iter().any(|tool| {
            (given.is_empty() || given.iter().any(|word| word == "*" || is(word, tool)))
                && !refused.iter().any(|word| word == tool)
        })
    };
    let edit = has(&["Edit", "Write", "MultiEdit", "NotebookEdit"]);
    Rights {
        edit,
        own_copy: edit,
        run: has(&["Bash"]),
        web: has(&["WebFetch", "WebSearch"]),
        tools: given.is_empty() || given.iter().any(|word| word == "*" || word.starts_with("mcp__")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;
    use protocol::fixtures::repo;

    fn found(files: &[(&str, &str)]) -> Vec<Profile> {
        let dir = Files::new(files);
        profiles(&repo("nodes", dir.path()))
    }

    #[test]
    fn a_file_of_the_repository_is_a_profile() {
        let found = found(&[
            (
                ".claude/agents/code-reviewer.md",
                "---\nname: code-reviewer\ndescription: Reads the change. Use it after a commit.\ntools: Read, Grep, \
                 Bash(git diff:*)\nmodel: sonnet\neffort: high\n---\n\nRead the change.\n",
            ),
            (".claude/agents/web/writer.md", "---\nname: writer\nmodel: inherit\n---\nWrite.\n"),
            (".claude/agents/README.md", "# How to add an agent\n"),
        ]);
        let [reviewer, writer] = found.as_slice() else { panic!("{found:?}") };
        assert_eq!((reviewer.id.as_str(), reviewer.name.as_str()), ("nodes-code-reviewer", "Code reviewer"));
        assert_eq!((reviewer.does.as_str(), reviewer.prompt.as_str()), ("Reads the change", "Read the change."));
        assert_eq!((reviewer.model.as_deref(), reviewer.effort), (Some("sonnet"), Some(Effort::High)));
        assert_eq!(reviewer.rights, Rights { edit: false, own_copy: false, run: true, web: false, tools: false });
        assert_eq!((writer.id.as_str(), writer.model.as_deref()), ("nodes-writer", None));
        assert_eq!(writer.rights, Rights { edit: true, own_copy: true, run: true, web: true, tools: true });
    }

    #[test]
    fn a_refused_tool_leaves_the_rights() {
        let found =
            found(&[(".claude/agents/a.md", "---\nname: a\ndisallowedTools: [Bash, WebFetch, WebSearch]\n---\n")]);
        assert_eq!(found[0].rights, Rights { edit: true, own_copy: true, run: false, web: false, tools: true });
    }

    #[test]
    fn the_names_of_the_agents_come_from_all_the_folders() {
        let one = Files::new(&[(".claude/agents/a.md", "---\nname: writer\n---\n")]);
        let two = Files::new(&[(".claude/agents/b.md", "---\nname: Judge\n---\n"), (".claude/agents/c.md", "No name")]);
        assert_eq!(agent_names([one.path(), two.path()]), ["writer", "Judge"].map(String::from).into());
    }

    #[test]
    fn a_repository_without_agents_has_no_profile() {
        assert!(found(&[("README.md", "x")]).is_empty());
    }
}
