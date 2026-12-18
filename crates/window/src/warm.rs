//! Prepares the colors of the code before the user opens a file. The files at the root of a repository say what it has.

use crate::client::{Ask as _, News};
use gpui_kit::App;
use protocol::{Query, Reply, RepoId, TreeEntry, replica::Touch};
use std::{collections::HashSet, time::Duration};

/// The first screen and the first answers come before.
const CALM: Duration = Duration::from_secs(2);

/// Follows the repositories of all the workspaces. An app that opens no file pays nothing on its first frames.
pub fn follow(cx: &mut App) {
    let client = cx.client();
    let mut known: HashSet<RepoId> = HashSet::new();
    cx.subscribe(&client, move |client, news, cx| {
        if !matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
            return;
        }
        let repos = client.read(cx).replica.repos.keys();
        let new: Vec<RepoId> = repos.filter(|repo| !known.contains(repo)).cloned().collect();
        if new.is_empty() {
            return;
        }
        known.extend(new.iter().cloned());
        cx.spawn(async move |cx| {
            cx.background_executor().timer(CALM).await;
            for repo in new {
                let root = cx.update(|cx| cx.ask(Query::Tree { repo, folder: String::new() }));
                if let Ok(Reply::Tree(entries)) = root.await {
                    cx.update(|cx| ui::code::warm(languages(&entries), cx));
                }
            }
        })
        .detach();
    })
    .detach();
}

fn languages(root: &[TreeEntry]) -> impl Iterator<Item = &'static str> {
    let names = root.iter().filter(|entry| !entry.dir).flat_map(|entry| match entry.name.as_str() {
        "package.json" | "tsconfig.json" | "deno.json" => &["typescript", "javascript", "tsx"][..],
        "Cargo.toml" => &["rust"],
        "go.mod" | "go.work" => &["go"],
        "pyproject.toml" | "requirements.txt" | "setup.py" | "setup.cfg" | "Pipfile" => &["python"],
        _ => &[],
    });
    names.copied().collect::<HashSet<_>>().into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_of_a_repository_names_its_languages() {
        let entry = |name: &str, dir| TreeEntry {
            name: name.into(),
            path: name.into(),
            dir,
            ignored: false,
            rule: None,
            changed: false,
        };
        let root =
            [entry("go.mod", false), entry("setup.py", false), entry("Pipfile", false), entry("Cargo.toml", true)];
        let mut found: Vec<_> = languages(&root).collect();
        found.sort_unstable();
        assert_eq!(found, ["go", "python"]);
    }
}
