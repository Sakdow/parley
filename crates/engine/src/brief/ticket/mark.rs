//! What a conversation knows of its ticket, and what is new since.

use super::Copy;
use ::tracker::FullTicket;
use protocol::{Person, Ticket, TicketComment};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{DefaultHasher, Hash, Hasher},
};

/// `None` is a part that Claude never had. A part that the app cannot read stays as Claude knows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Mark {
    title: String,
    body: String,
    /// The fields that say what the ticket asks for, by name. The estimate and the sprint say nothing about it.
    fields: BTreeMap<String, String>,
    more: Option<BTreeMap<String, String>>,
    links: BTreeSet<String>,
    pages: Option<BTreeSet<String>>,
    under: Option<BTreeSet<String>>,
    comments: Option<BTreeMap<String, String>>,
    /// The address of each file, and `true` if Claude can read it.
    files: BTreeMap<String, bool>,
    /// The status, the priority and the people, as Claude read them.
    facts: BTreeMap<String, String>,
    /// The user is the assignee.
    mine: bool,
    /// The names of the parts that the app could not read.
    unread: BTreeSet<String>,
}

/// A status, a priority or a person that is not the same any more. Empty for none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Moved {
    pub name: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct News {
    /// What someone changed, in words.
    pub changed: Vec<String>,
    /// Something else than the comments changed.
    pub whole: bool,
    /// What the app can read for the first time, in words.
    pub came: Vec<String>,
    /// What Claude has and what the app cannot read now, in words.
    pub old: Vec<String>,
    /// The ids of the comments that are new or different.
    pub comments: BTreeSet<String>,
    pub moved: Vec<Moved>,
    /// The ticket is not the one of the user any more.
    pub left: bool,
    /// Other parts are missing than the ones that Claude knows about.
    pub unread: bool,
}

fn hash(value: impl Hash) -> String {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

fn of_comment(comment: &TicketComment) -> (String, String) {
    (comment.id.clone(), hash((&comment.body, &comment.only_for)))
}

fn facts(ticket: &Ticket) -> BTreeMap<String, String> {
    let name = |person: &Option<Person>| person.as_ref().map(|person| person.name.clone()).unwrap_or_default();
    let all = [
        ("Status", ticket.status.name.clone()),
        ("Priority", ticket.priority.clone().unwrap_or_default()),
        ("Assignee", name(&ticket.assignee)),
        ("Owner", name(&ticket.owner)),
    ];
    all.into_iter().map(|(name, value)| (name.to_string(), value)).collect()
}

impl Mark {
    pub fn of(full: &FullTicket, copies: &[Copy]) -> Self {
        let ticket = &full.ticket;
        let fields = [
            ("Type", ticket.kind.clone()),
            ("Labels", ticket.labels.join(", ")),
            ("Versions", ticket.versions.join(", ")),
            ("Due", ticket.due.clone().unwrap_or_default()),
        ];
        let others = ticket.parent.iter().chain(&ticket.children).chain(ticket.links.iter().map(|link| &link.ticket));
        let is_here = |url: &String| copies.iter().any(|copy| copy.url == *url && copy.here);
        Self {
            title: ticket.title.clone(),
            body: hash(&ticket.body),
            fields: fields.into_iter().map(|(name, value)| (name.to_string(), value)).collect(),
            more: full.fields.as_ref().map(|all| all.iter().map(|(name, text)| (name.clone(), hash(text))).collect()),
            links: others.map(|other| other.key.clone()).collect(),
            pages: full.pages.as_ref().map(|pages| pages.iter().map(|page| page.url.clone()).collect()),
            under: full.under.as_ref().map(|under| under.iter().map(|other| other.key.clone()).collect()),
            comments: full.comments.as_ref().map(|comments| comments.iter().map(of_comment).collect()),
            files: ticket.files.iter().map(|file| (file.url.clone(), is_here(&file.url))).collect(),
            facts: facts(ticket),
            mine: ticket.mine,
            unread: full.missing.iter().map(|(part, _)| part.clone()).collect(),
        }
    }

    /// `None` for a text of another format.
    pub fn read(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }

    pub fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// What Claude knows after it read `next`.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        Self {
            more: next.more.or(self.more),
            pages: next.pages.or(self.pages),
            under: next.under.or(self.under),
            comments: next.comments.or(self.comments),
            ..next
        }
    }

    pub fn news(&self, next: &Self) -> News {
        let mut news = News { left: self.mine && !next.mine, unread: self.unread != next.unread, ..News::default() };
        let mut changed = |is: bool, what: &str| {
            if is {
                news.changed.push(what.into());
            }
        };
        changed(self.title != next.title, "the title");
        changed(self.body != next.body, "the description");
        let mut names = different(&self.fields, &next.fields);
        if let (Some(before), Some(now)) = (&self.more, &next.more) {
            names.extend(different(before, now));
        }
        let names: Vec<String> = names.into_iter().map(|name| prompts::name(&name)).collect();
        match &names[..] {
            [] => {}
            [one] => changed(true, &format!("the field \"{one}\"")),
            all => changed(true, &format!("the fields \"{}\"", all.join("\", \""))),
        }
        changed(self.links != next.links, "the linked tickets");
        changed(self.files.keys().ne(next.files.keys()), "the files");

        // Only a page, a ticket or a field that exists is worth a word. "Nobody wrote a comment" is news too.
        let has = |set: &Option<BTreeSet<String>>| set.as_ref().is_some_and(|set| !set.is_empty());
        let has_more = next.more.as_ref().is_some_and(|more| !more.is_empty());
        let parts = [
            ("the other fields", self.more.is_some(), next.more.is_some(), has_more, false),
            (
                "the linked pages",
                self.pages.is_some(),
                next.pages.is_some(),
                has(&next.pages),
                self.pages != next.pages,
            ),
            (
                "the tickets of the epic",
                self.under.is_some(),
                next.under.is_some(),
                has(&next.under),
                self.under != next.under,
            ),
            ("the comments", self.comments.is_some(), next.comments.is_some(), true, false),
        ];
        for (what, before, now, is_worth, is_different) in parts {
            match (before, now) {
                (true, true) if is_different => news.changed.push(what.into()),
                (false, true) if is_worth => news.came.push(what.into()),
                (true, false) => news.old.push(what.into()),
                _ => {}
            }
        }
        if next.files.iter().any(|(url, here)| *here && self.files.get(url) == Some(&false)) {
            news.came.push("the files".into());
        }
        news.whole = !news.changed.is_empty();
        if let (Some(before), Some(now)) = (&self.comments, &next.comments) {
            let count = |all: usize, what: &str| match all {
                0 => None,
                1 => Some(format!("1 {what} comment")),
                all => Some(format!("{all} {what} comments")),
            };
            let (edited, new): (Vec<_>, Vec<_>) = now
                .iter()
                .filter(|(id, text)| before.get(*id) != Some(text))
                .partition(|(id, _)| before.contains_key(*id));
            let gone = before.keys().filter(|id| !now.contains_key(*id)).count();
            let words = [count(new.len(), "new"), count(edited.len(), "edited"), count(gone, "deleted")];
            news.changed.extend(words.into_iter().flatten());
            news.comments = new.into_iter().chain(edited).map(|(id, _)| id.clone()).collect();
        }
        for (name, to) in &next.facts {
            let from = self.facts.get(name).cloned().unwrap_or_default();
            if from != *to {
                news.moved.push(Moved { name: name.clone(), from, to: to.clone() });
            }
        }
        news
    }
}

/// The names whose value is new, gone or not the same.
fn different(before: &BTreeMap<String, String>, now: &BTreeMap<String, String>) -> BTreeSet<String> {
    before.keys().chain(now.keys()).filter(|name| before.get(*name) != now.get(*name)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::tracker::LinkedPage;
    use protocol::{TicketFile, Timestamp, fixtures};

    fn comment(id: &str, body: &str) -> TicketComment {
        TicketComment {
            id: id.into(),
            author: Person { id: "juniper".into(), name: "Juniper".into() },
            at: Timestamp(0),
            body: body.into(),
            mine: false,
            only_for: None,
        }
    }

    fn full() -> FullTicket {
        FullTicket {
            me: Some("wren".into()),
            fields: Some(vec![("Criteria".into(), "The total is right".into())]),
            pages: Some(Vec::new()),
            under: Some(Vec::new()),
            comments: Some(vec![comment("1", "One"), comment("2", "Two")]),
            ..FullTicket::known(fixtures::ticket("t"))
        }
    }

    fn news(before: &FullTicket, now: &FullTicket) -> News {
        Mark::of(before, &[]).news(&Mark::of(now, &[]))
    }

    fn changed(edit: impl FnOnce(&mut FullTicket)) -> Vec<String> {
        let mut now = full();
        edit(&mut now);
        news(&full(), &now).changed
    }

    #[test]
    fn each_change_of_what_the_ticket_asks_has_its_name() {
        assert_eq!(news(&full(), &full()), News::default());
        assert_eq!(changed(|now| now.ticket.title = "Another".into()), ["the title"]);
        assert_eq!(changed(|now| now.ticket.body = "Another".into()), ["the description"]);
        assert_eq!(changed(|now| now.ticket.due = Some("2027-01-01".into())), ["the field \"Due\""]);
        let two = changed(|now| {
            now.ticket.versions = vec!["2.4".into()];
            now.fields = Some(vec![("Criteria".into(), "The total is right in each country".into())]);
        });
        assert_eq!(two, ["the fields \"Criteria\", \"Versions\""]);
        assert_eq!(changed(|now| now.fields = Some(Vec::new())), ["the field \"Criteria\""]);
        let page = LinkedPage {
            how: String::new(),
            title: "Rules".into(),
            url: "https://wiki.test/1".into(),
            about: String::new(),
        };
        assert_eq!(changed(|now| now.pages = Some(vec![page])), ["the linked pages"]);
        let file = TicketFile { name: "a.png".into(), bytes: 1, url: "https://tracker.test/1".into() };
        assert_eq!(changed(|now| now.ticket.files = vec![file]), ["the files"]);
        assert!(changed(|now| now.ticket.points = Some("8".into())).is_empty(), "the estimate asks nothing");
    }

    #[test]
    fn only_the_comments_that_are_new_or_different_are_news() {
        let mut now = full();
        now.comments = Some(vec![comment("2", "Two, again"), comment("3", "Three"), comment("4", "Four")]);
        let news = news(&full(), &now);
        assert_eq!(news.changed, ["2 new comments", "1 edited comment", "1 deleted comment"]);
        assert_eq!(news.comments.into_iter().collect::<Vec<_>>(), ["2", "3", "4"]);
    }

    #[test]
    fn a_status_and_a_person_are_not_a_change_of_the_text() {
        let mut before = full();
        before.ticket.assignee = Some(Person { id: "wren".into(), name: "Wren".into() });
        before.ticket.mine = true;
        let mut now = full();
        now.ticket.status.name = "Done".into();
        let news = news(&before, &now);
        assert!(news.changed.is_empty() && news.left);
        let moved: Vec<_> = news.moved.iter().map(|one| [&one.name, &one.from, &one.to].map(String::as_str)).collect();
        assert_eq!(moved, [["Assignee", "Wren", ""], ["Status", "To do", "Done"]]);
    }

    #[test]
    fn a_part_that_the_app_cannot_read_changes_nothing_and_is_said_once() {
        let silent = FullTicket {
            comments: None,
            missing: vec![("The comments".into(), "The tracker does not answer.".into())],
            ..full()
        };
        let first = Mark::of(&full(), &[]);
        let news = first.news(&Mark::of(&silent, &[]));
        assert_eq!(
            (news.changed.len(), news.old.as_slice(), news.unread),
            (0, ["the comments".to_string()].as_slice(), true)
        );
        let second = first.then(Mark::of(&silent, &[]));
        assert!(!second.news(&Mark::of(&silent, &[])).unread, "Claude knows it");
        let news = second.news(&Mark::of(&full(), &[]));
        assert!(news.changed.is_empty() && news.came.is_empty(), "the comments did not change: {news:?}");

        let news = Mark::of(&silent, &[]).news(&Mark::of(&full(), &[]));
        assert!(news.changed.is_empty(), "nobody changed the ticket: {news:?}");
        assert_eq!(news.came, ["the comments"]);
        let news = Mark::of(&FullTicket::known(full().ticket), &[]).news(&Mark::of(&full(), &[]));
        assert_eq!(
            (news.changed.len(), news.came),
            (0, vec!["the other fields".to_string(), "the comments".to_string()])
        );
    }

    #[test]
    fn a_file_that_comes_later_is_said() {
        let mut ticket = full();
        let url = "https://tracker.test/1".to_string();
        ticket.ticket.files = vec![TicketFile { name: "a.png".into(), bytes: 1, url: url.clone() }];
        let copy = |here: bool| [Copy { line: String::new(), url: url.clone(), here }];
        let news = Mark::of(&ticket, &copy(false)).news(&Mark::of(&ticket, &copy(true)));
        assert_eq!((news.changed.len(), news.came), (0, vec!["the files".to_string()]));
    }

    #[test]
    fn a_mark_comes_back_from_its_text_and_another_text_is_not_a_mark() {
        let mark = Mark::of(&full(), &[]);
        assert_eq!(Mark::read(&mark.text()), Some(mark));
        assert_eq!(Mark::read("a1b2c3d4e5f60718"), None);
    }
}
