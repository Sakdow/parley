//! The names that the files of the false disk declare, and the profiles that its repositories share.

use crate::disk::Disk;
use protocol::*;

const WORDS: [(&str, SymbolKind); 7] = [
    ("export async function ", SymbolKind::Function),
    ("export function ", SymbolKind::Function),
    ("async function ", SymbolKind::Function),
    ("function ", SymbolKind::Function),
    ("export interface ", SymbolKind::Type),
    ("export type ", SymbolKind::Type),
    ("export const ", SymbolKind::Value),
];

/// The name that a line of code or a title declares.
fn declared(path: &str, at: u32, text: &str) -> Option<Symbol> {
    let symbol = |name: &str, kind, depth| Symbol { path: path.into(), name: name.into(), kind, line: at, depth };
    if path.ends_with(".md") {
        let title = text.trim_start_matches('#');
        let depth = text.len() - title.len();
        return (depth > 0).then(|| symbol(title.trim(), SymbolKind::Title, depth as u8 - 1));
    }
    let (kind, rest) = WORDS.iter().find_map(|(word, kind)| Some((*kind, text.strip_prefix(word)?)))?;
    let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
    (end > 0).then(|| symbol(&rest[..end], kind, 0))
}

fn read(path: &str, text: &str) -> Vec<Symbol> {
    (1..).zip(text.lines()).filter_map(|(at, text)| declared(path, at, text)).collect()
}

impl Disk {
    pub fn symbols(&self, path: &str, text: Option<&str>) -> Vec<Symbol> {
        text.or_else(|| self.text(path)).map(|text| read(path, text)).unwrap_or_default()
    }

    pub fn names(&self, text: &str, limit: usize) -> Vec<Symbol> {
        let wanted = text.to_lowercase();
        let code = self.texts().filter(|(path, _)| path.ends_with(".ts") && !path.starts_with("fixtures/"));
        let names = code.flat_map(|(path, text)| read(path, text));
        names.filter(|name| name.name.to_lowercase().contains(&wanted)).take(limit).collect()
    }
}

/// The repository `nodes` shares one profile.
pub fn shared_profiles(workspace: &WorkspaceId) -> Vec<SharedProfile> {
    let repo: RepoId = "repo_nodes".into();
    let profile = Profile {
        name: "Migrations".into(),
        id: "nodes-migrations".into(),
        does: "Writes a migration and its way back".into(),
        prompt: "Write the migration first, then its way back. Run both on the fixtures.".into(),
        workspace: Some(workspace.clone()),
        ..Profile::default()
    };
    vec![SharedProfile { repo, profile }]
}
