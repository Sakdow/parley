//! The statuses of the server and the moves between them.

pub struct Status {
    pub id: &'static str,
    pub name: &'static str,
    /// `new`, `indeterminate` or `done`.
    pub category: &'static str,
}

pub const STATUSES: [Status; 4] = [
    Status { id: "10000", name: "To Do", category: "new" },
    Status { id: "10001", name: "In Progress", category: "indeterminate" },
    Status { id: "10002", name: "In Review", category: "indeterminate" },
    Status { id: "10003", name: "Done", category: "done" },
];

// The places of the statuses in the list.
const TODO: usize = 0;
const DOING: usize = 1;
const REVIEW: usize = 2;
const DONE: usize = 3;

pub const RESOLUTIONS: [&str; 3] = ["Fixed", "Won't fix", "Duplicate"];

pub struct Move {
    pub id: String,
    pub name: &'static str,
    pub to: &'static Status,
    /// The screen of the move asks for one of [`RESOLUTIONS`].
    pub asks: bool,
}

/// The status with this name. The first one for a name that does not exist.
pub fn status(name: &str) -> &'static Status {
    STATUSES.iter().find(|s| s.name.eq_ignore_ascii_case(name)).unwrap_or(&STATUSES[TODO])
}

/// A bug has two moves from each status, and the end of a bug asks for a resolution. The other types go everywhere.
pub fn moves(kind: &str, from: &Status) -> Vec<Move> {
    let make = |id: usize, name, to: usize, asks| Move { id: id.to_string(), name, to: &STATUSES[to], asks };
    if kind != "Bug" {
        let others = STATUSES.iter().enumerate().filter(|(_, to)| to.id != from.id);
        return others.map(|(place, to)| make(11 + place * 10, to.name, place, false)).collect();
    }
    match STATUSES.iter().position(|s| s.id == from.id).unwrap_or(TODO) {
        TODO => vec![make(51, "Start", DOING, false), make(52, "Reject", DONE, true)],
        DOING => vec![make(53, "Stop", TODO, false), make(54, "Fix", DONE, true)],
        REVIEW => vec![make(55, "Send back", DOING, false), make(56, "Accept", DONE, true)],
        _ => vec![make(57, "Reopen", TODO, false), make(58, "Check again", REVIEW, false)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bug_has_two_moves_and_a_task_has_all_of_them() {
        for from in &STATUSES {
            assert_eq!(moves("Bug", from).len(), 2, "{}", from.name);
            assert_eq!(moves("Task", from).len(), 3, "{}", from.name);
            assert!(moves("Task", from).iter().all(|m| m.to.id != from.id && !m.asks));
        }
        let asks: Vec<_> = moves("Bug", status("In Progress")).iter().map(|m| (m.to.name, m.asks)).collect();
        assert_eq!(asks, [("To Do", false), ("Done", true)]);
    }
}
