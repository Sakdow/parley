//! The words of the map.

use crate::words;
use protocol::{
    ArchMap, AsideWhy, MapDepth, MapPart, MessageState, PartKind, Point, PointKind, ReviewMessage, StepWay,
};

pub fn title(point: &Point) -> String {
    match &point.kind {
        PointKind::NewLink { .. } => point.subject.clone(),
        PointKind::StillRead { name, .. } => format!("{name} removed but still read"),
        PointKind::NewDependency { name } => format!("New dependency: {name}"),
        PointKind::Schema => format!("Schema: {}", point.subject),
    }
}

/// Why the pull request has no map.
pub fn off(is_one: bool) -> &'static str {
    match is_one {
        true => "Only one file changed. There is nothing to link.",
        false => "No code changed. There is nothing to link.",
    }
}

/// What the user still has to do, or the fact itself.
pub fn state(map: &ArchMap, point: &Point, message: Option<&ReviewMessage>) -> String {
    match message.map(|message| &message.state) {
        Some(MessageState::Draft | MessageState::Failed { .. }) => return "Message to review".into(),
        Some(MessageState::Held { .. } | MessageState::Sending) => return "Sending message…".into(),
        Some(MessageState::Sent { .. }) => return "Message sent".into(),
        Some(MessageState::Discarded | MessageState::Lost) | None => {}
    }
    match &point.kind {
        PointKind::NewLink { against: true, .. } => "Against the existing direction".into(),
        PointKind::NewLink { .. } => "New link".into(),
        PointKind::StillRead { name, readers } => {
            let found = map.removed.iter().find(|one| one.name == *name);
            let mut repos: Vec<_> = found.iter().flat_map(|one| &one.readers).map(|one| one.repo.as_str()).collect();
            repos.dedup();
            let repos = match repos.as_slice() {
                [] => String::new(),
                [repo] => format!(" in {repo}"),
                repos => format!(" in {}", words::count(repos.len(), "repo")),
            };
            let common = if found.is_some_and(|one| one.common) { ", common word" } else { "" };
            format!("{}{repos}{common}", words::count(*readers as usize, "reader"))
        }
        PointKind::NewDependency { .. } => "Not in previous manifests".into(),
        PointKind::Schema => "Check against existing data".into(),
    }
}

/// What a step of the way does, after its name.
pub fn step(way: &StepWay) -> String {
    match way {
        StepWay::Calls(name) => format!("calls {name}"),
        StepWay::Comment => "has the comment".into(),
        StepWay::CalledBy(name) => format!("is called by {name}"),
    }
}

/// The second line of a part, without the number of its line.
pub fn under(part: &MapPart, depth: MapDepth) -> String {
    let folder = || part.path.rsplit_once('/').map_or("", |(folder, _)| folder).to_string();
    match (part.kind, depth) {
        (PartKind::Repo, _) => "Another repo".into(),
        (_, MapDepth::Functions) => words::file_name(&part.path).into(),
        (PartKind::Test, MapDepth::Modules) => words::count(part.files as usize, "file"),
        (_, MapDepth::Modules) if part.files > 1 => words::count(part.files as usize, "file"),
        (_, MapDepth::Modules | MapDepth::Files) => folder(),
    }
}

pub fn aside(why: AsideWhy) -> &'static str {
    match why {
        AsideWhy::Doc => "Documentation",
        AsideWhy::Settings => "Settings of a tool",
        AsideWhy::Generated => "Generated",
        AsideWhy::Room => "The map is full",
    }
}

/// Why a level has nothing to draw.
pub fn nothing(depth: MapDepth, languages: &[String]) -> String {
    unread(languages).unwrap_or_else(|| match depth {
        MapDepth::Modules => "No module changes.".into(),
        MapDepth::Files => "No file has a place here.".into(),
        MapDepth::Functions => "No function changes.".into(),
    })
}

/// The changed parts that have no place.
pub fn more(count: u32, depth: MapDepth) -> Option<String> {
    let one = match depth {
        MapDepth::Modules => "module",
        MapDepth::Files => "file",
        MapDepth::Functions => "function",
    };
    (count > 0).then(|| format!("{} not shown", words::count(count as usize, one)))
}

pub fn unread(languages: &[String]) -> Option<String> {
    (!languages.is_empty()).then(|| format!("The map can’t read {} yet.", languages.join(", ")))
}

pub fn ignored(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 name ignored.".into()),
        count => Some(format!("{count} names ignored.")),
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
        assert_eq!(state(&map(removed(vec![reader("nodes")], false)), &point(1), None), "1 reader in nodes");
        let two = map(removed(vec![reader("nodes"), reader("nodes"), reader("web")], true));
        assert_eq!(state(&two, &point(3), None), "3 readers in 2 repos, common word");
        assert_eq!(state(&ArchMap::default(), &point(2), None), "2 readers");
    }
}
