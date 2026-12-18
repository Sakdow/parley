//! The words for what changes between the modules.

use crate::words;
use protocol::{ArchMap, MessageState, Point, PointKind, ReviewMessage};

/// From this risk, something can break outside the files of the pull request.
pub const HIGH: u8 = 75;

pub fn title(point: &Point) -> String {
    match &point.kind {
        PointKind::NewLink { .. } => point.subject.clone(),
        PointKind::StillRead { name, .. } => format!("{name} est supprimé et encore lu"),
        PointKind::NewDependency { name } => format!("Nouvelle dépendance : {name}"),
        PointKind::Schema => format!("Schéma : {}", point.subject),
    }
}

/// What the user still has to do, or the fact itself.
pub fn state(map: &ArchMap, point: &Point, message: Option<&ReviewMessage>) -> String {
    match message.map(|message| &message.state) {
        Some(MessageState::Draft | MessageState::Failed { .. }) => return "Un message à relire".into(),
        Some(MessageState::Held { .. } | MessageState::Sending) => return "Le message part".into(),
        Some(MessageState::Sent { .. }) => return "Message envoyé".into(),
        Some(MessageState::Discarded | MessageState::Lost) | None => {}
    }
    match &point.kind {
        PointKind::NewLink { against: true, .. } => "À contre-sens des liens d’avant".into(),
        PointKind::NewLink { .. } => "Nouveau lien".into(),
        PointKind::StillRead { name, readers } => {
            let found = map.removed.iter().find(|one| one.name == *name);
            let mut repos: Vec<_> = found.iter().flat_map(|one| &one.readers).map(|one| one.repo.as_str()).collect();
            repos.dedup();
            let repos = match repos.as_slice() {
                [] => String::new(),
                [repo] => format!(" dans {repo}"),
                repos => format!(" dans {}", words::count(repos.len(), "repo")),
            };
            let common = if found.is_some_and(|one| one.common) { ", mot courant" } else { "" };
            format!("{}{repos}{common}", words::count(*readers as usize, "lecture"))
        }
        PointKind::NewDependency { .. } => "Absente des manifestes d’avant".into(),
        PointKind::Schema => "À vérifier avec les données en place".into(),
    }
}

pub fn unread(languages: &[String]) -> Option<String> {
    (!languages.is_empty()).then(|| format!("La carte ne lit pas encore {}.", languages.join(", ")))
}

pub fn ignored(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 nom ignoré.".into()),
        count => Some(format!("{count} noms ignorés.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Anchor, Reader, RemovedName};
    use std::prelude::v1::test;

    #[test]
    fn a_name_still_read_says_where() {
        let reader = |repo: &str| Reader { repo: repo.into(), path: "a".into(), line: 1, text: String::new() };
        let removed = |readers: Vec<Reader>, common| RemovedName {
            name: "full_text".into(),
            anchor: Anchor { path: "a".into(), side: protocol::DiffSide::Old, line: 1, text: String::new() },
            readers,
            common,
            ignored: false,
        };
        let point = |readers| Point {
            kind: PointKind::StillRead { name: "full_text".into(), readers },
            subject: "full_text".into(),
            anchor: None,
            risk: 80,
            message: None,
        };
        let map = |one| ArchMap { removed: vec![one], ..Default::default() };
        assert_eq!(state(&map(removed(vec![reader("nodes")], false)), &point(1), None), "1 lecture dans nodes");
        let two = map(removed(vec![reader("nodes"), reader("nodes"), reader("web")], true));
        assert_eq!(state(&two, &point(3), None), "3 lectures dans 2 repos, mot courant");
        assert_eq!(state(&ArchMap::default(), &point(2), None), "2 lectures");
    }
}
