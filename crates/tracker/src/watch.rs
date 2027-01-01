//! Which tickets the user follows, and what moved between two reads.

use crate::limits;
use protocol::{Ticket, TicketId};
use std::collections::{HashMap, HashSet};

/// A question to the tracker, from the settings of the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// The part of the projects. `None` when the settings name no project and no filter.
    scope: Option<String>,
    sprints: Vec<u64>,
}

impl Search {
    /// The tickets of `projects` that are not finished, the ones that ended a few days ago, and the tickets of the user.
    /// `extra` is a JQL that keeps a part of the projects, or a part of the whole tracker without a project. Without a
    /// project and without `extra`, only the tickets that the user has or watches.
    pub fn new(projects: &[String], extra: Option<&str>) -> Self {
        let names: Vec<String> = projects.iter().map(|p| p.trim()).filter(|p| !p.is_empty()).map(quoted).collect();
        let extra = extra.map(without_order).filter(|text| !text.is_empty());
        let mut scope = Vec::new();
        if !names.is_empty() {
            scope.push(format!("project in ({})", names.join(", ")));
        }
        if let Some(extra) = extra {
            scope.push(format!("({extra})"));
        }
        let scope = (!scope.is_empty()).then(|| scope.join(" AND "));
        Self { scope, sprints: Vec::new() }
    }

    /// Also asks for all the tickets of these sprints, in any project.
    pub fn sprints(mut self, ids: impl IntoIterator<Item = u64>) -> Self {
        self.sprints = ids.into_iter().collect();
        self.sprints.sort_unstable();
        self.sprints.dedup();
        self
    }

    /// The date of creation never moves, so no ticket goes from one page to another during the read.
    pub fn jql(&self) -> String {
        let projects = self.scope.as_ref().map(|scope| format!("({scope} AND {})", fresh(limits::DONE_DAYS)));
        ordered(projects.into_iter().chain(self.close()))
    }

    /// What the app asks alone when the tracker has more tickets than the app reads.
    pub fn first(&self) -> String {
        ordered(self.close())
    }

    /// The tickets of the user and of the sprints. The names of the final statuses are not here: Jira refuses a query
    /// with a status that it does not have.
    fn close(&self) -> impl Iterator<Item = String> + use<> {
        let who = match self.scope {
            Some(_) => "assignee = currentUser()",
            None => "(assignee = currentUser() OR watcher = currentUser())",
        };
        let ids: Vec<_> = self.sprints.iter().map(u64::to_string).collect();
        let sprints = (!ids.is_empty()).then(|| format!("sprint in ({})", ids.join(", ")));
        [format!("({who} AND {})", fresh(limits::MY_DONE_DAYS))].into_iter().chain(sprints)
    }
}

fn fresh(days: u32) -> String {
    format!("(statusCategory != Done OR updated >= -{days}d)")
}

fn ordered(parts: impl IntoIterator<Item = String>) -> String {
    format!("{} ORDER BY created DESC", parts.into_iter().collect::<Vec<_>>().join(" OR "))
}

fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The query before its `ORDER BY`, because the search has its own order and Jira accepts one only.
fn without_order(jql: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    let mut before = ' ';
    for (at, letter) in jql.char_indices() {
        match quote {
            _ if escaped => escaped = false,
            Some(_) if letter == '\\' => escaped = true,
            Some(open) if letter == open => quote = None,
            Some(_) => {}
            None if matches!(letter, '"' | '\'') => quote = Some(letter),
            None if !before.is_alphanumeric() && is_order(&jql[at..]) => return jql[..at].trim(),
            None => {}
        }
        before = letter;
    }
    jql.trim()
}

fn is_order(text: &str) -> bool {
    let mut words = text.split_whitespace();
    let mut is = |word: &str| words.next().is_some_and(|w| w.eq_ignore_ascii_case(word));
    is("order") && is("by")
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changes {
    /// The tickets that are new or different, with the local fields of the known version. Merge each one again with the
    /// version in the store, because the user can write during the read.
    pub changed: Vec<Ticket>,
    /// The known tickets that the search does not give any more. A ticket that the user keeps can be here too.
    pub gone: Vec<TicketId>,
}

/// Compares what the app knows with what the tracker gives.
#[tracing::instrument(skip_all, fields(known = known.len(), read = read.len()))]
pub fn changed(known: &[Ticket], read: Vec<Ticket>) -> Changes {
    let olds: HashMap<&TicketId, &Ticket> = known.iter().map(|ticket| (&ticket.id, ticket)).collect();
    let there: HashSet<TicketId> = read.iter().map(|ticket| ticket.id.clone()).collect();
    let gone = known.iter().map(|ticket| &ticket.id).filter(|id| !there.contains(*id)).cloned().collect();
    let moved = |new: Ticket| {
        let old = olds.get(&new.id).copied();
        let new = merge(old, new);
        (old != Some(&new)).then_some(new)
    };
    Changes { changed: read.into_iter().filter_map(moved).collect(), gone }
}

/// The new state of the tracker, with what only the app knows. The search of Jira is late by some seconds, so a state
/// that is older than the known one changes nothing.
pub fn merge(old: Option<&Ticket>, read: Ticket) -> Ticket {
    match old {
        Some(old) if read.updated_at < old.updated_at => old.clone(),
        Some(old) => Ticket { later: old.later, pinned: old.pinned, outbox: old.outbox.clone(), ..read },
        None => read,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{HeldComment, SendState, Timestamp, fixtures};

    fn search(projects: &[&str], extra: Option<&str>) -> Search {
        let projects: Vec<String> = projects.iter().map(|p| p.to_string()).collect();
        Search::new(&projects, extra)
    }

    fn jql(projects: &[&str], extra: Option<&str>) -> String {
        search(projects, extra).jql()
    }

    const FRESH: &str = "(statusCategory != Done OR updated >= -14d)";
    const MINE: &str = "(assignee = currentUser() AND (statusCategory != Done OR updated >= -60d))";
    const END: &str = "ORDER BY created DESC";

    #[test]
    fn the_projects_give_their_open_tickets_and_the_ones_of_the_user() {
        let shop = format!("(project in (\"SHOP\", \"OPS\") AND {FRESH}) OR {MINE} {END}");
        assert_eq!(jql(&["SHOP", " OPS ", ""], None), shop);
        assert_eq!(
            jql(&["SHOP"], Some(" labels = cart OR priority = High ")),
            format!("(project in (\"SHOP\") AND (labels = cart OR priority = High) AND {FRESH}) OR {MINE} {END}")
        );
    }

    #[test]
    fn without_a_project_only_the_tickets_of_the_user_come() {
        let who = "(assignee = currentUser() OR watcher = currentUser())";
        let mine = format!("({who} AND (statusCategory != Done OR updated >= -60d)) {END}");
        assert_eq!(jql(&[], None), mine);
        assert_eq!(jql(&["  "], Some("  ")), mine);
        assert_eq!(jql(&[], Some("labels = cart")), format!("((labels = cart) AND {FRESH}) OR {MINE} {END}"));
    }

    #[test]
    fn the_sprints_of_the_teams_come_whole_from_any_project() {
        let teams = search(&["SHOP"], None).sprints([14, 9, 14]);
        let close = format!("{MINE} OR sprint in (9, 14) {END}");
        assert_eq!(teams.first(), close);
        assert_eq!(teams.jql(), format!("(project in (\"SHOP\") AND {FRESH}) OR {close}"));
        assert_eq!(teams, search(&["SHOP"], None).sprints([9, 14]), "the order of the teams changes no question");
        assert_eq!(search(&[], None).sprints([]), search(&[], None));
    }

    #[test]
    fn a_name_cannot_leave_its_quotes() {
        assert!(jql(&["a\") OR (\"b\\"], None).contains(r#"project in ("a\") OR (\"b\\")"#));
    }

    #[test]
    fn the_order_of_the_user_goes_away() {
        for (text, kept) in [
            ("labels = cart ORDER BY rank", "labels = cart"),
            ("labels = cart order\n by created, key DESC", "labels = cart"),
            ("(labels = cart)ORDER BY rank", "(labels = cart)"),
            ("ORDER BY rank", ""),
            ("summary ~ \"order by \\\" order by\" AND a = 1", "summary ~ \"order by \\\" order by\" AND a = 1"),
            ("labels = 'order by'", "labels = 'order by'"),
            ("reorder by = 1", "reorder by = 1"),
            ("labels = é", "labels = é"),
        ] {
            assert_eq!(without_order(text), kept, "{text}");
        }
    }

    fn ticket(id: &str, title: &str, updated: i64) -> Ticket {
        Ticket { title: title.into(), updated_at: Timestamp(updated), ..fixtures::ticket(id) }
    }

    #[test]
    fn only_the_tickets_that_moved_come_with_what_the_user_wrote() {
        let mut kept = ticket("tk_1", "One", 1);
        (kept.later, kept.pinned) = (true, true);
        kept.outbox = Some(HeldComment { text: "Soon".into(), send: SendState::Sending });
        let known = [kept.clone(), ticket("tk_2", "Two", 1), ticket("tk_3", "Three", 1)];
        let read = vec![ticket("tk_1", "One, again", 2), ticket("tk_2", "Two", 1), ticket("tk_4", "Four", 1)];

        let changes = changed(&known, read);
        assert_eq!(changes.gone, ["tk_3".into()]);
        let [first, second] = &changes.changed[..] else { panic!("{:?}", changes.changed) };
        assert_eq!((first.title.as_str(), first.later, first.pinned), ("One, again", true, true));
        assert_eq!(first.outbox, kept.outbox);
        assert_eq!(second.id, "tk_4".into());
    }

    #[test]
    fn a_late_search_does_not_bring_the_past_back() {
        let known = [ticket("tk_1", "After the edit", 5)];
        assert_eq!(changed(&known, vec![ticket("tk_1", "Before the edit", 4)]), Changes::default());
        assert_eq!(changed(&known, vec![ticket("tk_1", "Same date", 5)]).changed.len(), 1);
    }

    #[test]
    fn the_first_read_gives_everything() {
        let read = vec![ticket("tk_1", "One", 1), ticket("tk_2", "Two", 1)];
        assert_eq!(changed(&[], read.clone()), Changes { changed: read, gone: Vec::new() });
    }
}
