//! How the page Tickets sorts the tickets, and what the words of a ticket hold: its text, its checklist and the
//! questions that it leaves.

use crate::{replica::Replica, *};
use std::{cmp::Reverse, collections::BTreeMap};

/// More questions than this are not questions to the reader.
const MAX_QUESTIONS: usize = 12;
/// A shorter text before a question mark is a word that someone doubts, such as `Really?`.
const MIN_WORDS: usize = 3;

/// Where a ticket is on the page Tickets, in the order of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TicketPlace {
    Yours,
    ThisSprint,
    NextSprint,
    Backlog,
    Others,
    Done,
}

impl TicketPlace {
    pub fn of(ticket: &Ticket) -> Self {
        let sprint = ticket.sprint.as_ref().map(|sprint| sprint.state);
        match (ticket.status.stage, &ticket.assignee, sprint) {
            (TicketStage::Done, ..) => Self::Done,
            _ if ticket.mine => Self::Yours,
            (_, Some(_), _) => Self::Others,
            (_, None, Some(SprintState::Active)) => Self::ThisSprint,
            (_, None, Some(SprintState::Next)) => Self::NextSprint,
            (_, None, _) => Self::Backlog,
        }
    }
}

impl Ticket {
    /// The part of the key before the number, such as `SHOP`.
    pub fn project(&self) -> &str {
        self.key.rsplit_once('-').map_or(self.key.as_str(), |(project, _)| project)
    }

    /// The tracker puts it before the others.
    pub fn is_urgent(&self) -> bool {
        let words = ["high", "highest", "critical", "blocker", "urgent", "major", "haute", "critique", "bloquant"];
        self.priority.as_deref().is_some_and(|priority| {
            priority.split(|c: char| !c.is_alphanumeric()).any(|word| words.contains(&word.to_lowercase().as_str()))
        })
    }

    /// Each word of the search is in the key or in the title.
    pub fn has_words(&self, search: &str) -> bool {
        let text = format!("{} {}", self.key, self.title).to_lowercase();
        search.to_lowercase().split_whitespace().all(|word| text.contains(word))
    }

    pub fn words(&self) -> TicketWords {
        TicketWords::read(&self.body)
    }
}

impl Replica {
    /// The tickets of a page, the group first. In a group, the ones that started come first, then the last that moved.
    pub fn tickets_by_place(&self) -> Vec<(TicketPlace, &Ticket)> {
        let mut tickets: Vec<_> = self.tickets.values().map(|ticket| (TicketPlace::of(ticket), ticket)).collect();
        tickets.sort_by_key(|(place, ticket)| {
            (*place, ticket.status.stage != TicketStage::Doing, Reverse(ticket.updated_at), &ticket.key)
        });
        tickets
    }

    /// The account of the user in the tracker, from a ticket that the user has.
    pub fn tracker_account(&self) -> Option<&Person> {
        self.tickets.values().find(|ticket| ticket.mine)?.assignee.as_ref()
    }

    pub fn repos_of_ticket(&self, ticket: &Ticket, workspace: &WorkspaceId) -> Vec<RepoId> {
        let Self { workspaces, repos, tickets, works, threads, .. } = self;
        Places { workspaces, repos, tickets, works, threads }.repos(ticket, workspace)
    }
}

/// What says where Claude works on a ticket when the user does not say it.
#[derive(Debug, Clone, Copy)]
pub struct Places<'a> {
    pub workspaces: &'a BTreeMap<WorkspaceId, Workspace>,
    pub repos: &'a BTreeMap<RepoId, Repo>,
    pub tickets: &'a BTreeMap<TicketId, Ticket>,
    pub works: &'a BTreeMap<WorkId, Work>,
    pub threads: &'a BTreeMap<ThreadId, Thread>,
}

impl Places<'_> {
    /// The only repository of the workspace, one that the ticket names, or the ones of the last work of the same
    /// project. Empty when nothing decides.
    pub fn repos(&self, ticket: &Ticket, workspace: &WorkspaceId) -> Vec<RepoId> {
        let Some(workspace) = self.workspaces.get(workspace) else { return Vec::new() };
        if let [only] = &workspace.repos[..] {
            return vec![only.clone()];
        }
        let words = format!("{} {} {}", ticket.title, ticket.labels.join(" "), ticket.body).to_lowercase();
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
        let is_named = |repo: &&RepoId| {
            let name = self.repos.get(repo).map(|repo| repo.name.to_lowercase()).unwrap_or_default();
            !name.is_empty() && words.split(|c| !is_name(c)).any(|word| word.trim_matches('.') == name)
        };
        let named: Vec<RepoId> = workspace.repos.iter().filter(is_named).cloned().collect();
        if !named.is_empty() {
            return named;
        }
        let last = self.last_work(ticket, |work| work.workspace == workspace.id);
        let thread = last.and_then(|work| self.threads.get(&work.thread));
        thread
            .map(|thread| thread.repos().filter(|repo| workspace.repos.contains(repo)).cloned().collect())
            .unwrap_or_default()
    }

    /// The workspace and the repositories of a ticket that nobody opened. When several workspaces can take it, the last
    /// work of the same project decides. `None` when nothing does.
    pub fn sure(&self, ticket: &Ticket) -> Option<(WorkspaceId, Vec<RepoId>)> {
        let places = self.workspaces.keys().map(|id| (id.clone(), self.repos(ticket, id)));
        let mut places: Vec<_> = places.filter(|(_, repos)| !repos.is_empty()).collect();
        if places.len() > 1 {
            let last = self.last_work(ticket, |_| true)?.workspace.clone();
            places.retain(|(workspace, _)| *workspace == last);
        }
        places.pop()
    }

    /// The last work on a ticket of the same project.
    fn last_work(&self, ticket: &Ticket, is: impl Fn(&Work) -> bool) -> Option<&Work> {
        let same = |work: &&Work| {
            is(work) && self.tickets.get(&work.ticket).is_some_and(|other| other.project() == ticket.project())
        };
        self.works.values().filter(same).max_by_key(|work| work.started_at)
    }
}

/// The description of a ticket in parts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TicketWords {
    /// In Markdown, without the checklist.
    pub text: String,
    pub checks: Vec<CheckGroup>,
    /// What the ticket asks and does not answer, in its own words.
    pub questions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckGroup {
    /// The title above it. It can be empty.
    pub name: String,
    pub lines: Vec<CheckLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckLine {
    pub done: bool,
    pub text: String,
}

impl TicketWords {
    pub fn read(body: &str) -> Self {
        let mut words = Self::default();
        let mut kept: Vec<&str> = Vec::new();
        // The place in `kept` of a title that has no text of its own yet.
        let mut title: Option<(usize, String)> = None;
        let mut fence: Option<&str> = None;
        let mut group = false;
        for line in body.lines() {
            let trimmed = line.trim_start();
            if let Some(mark) = ["```", "~~~"].into_iter().find(|mark| trimmed.starts_with(mark)) {
                fence = match fence {
                    Some(open) if open == mark => None,
                    None => Some(mark),
                    open => open,
                };
            } else if fence.is_none() {
                if let Some(line) = check_of(trimmed) {
                    if !group {
                        let name = title.take().map(|(place, name)| {
                            kept.truncate(place);
                            name
                        });
                        words.checks.push(CheckGroup { name: name.unwrap_or_default(), lines: Vec::new() });
                        group = true;
                    }
                    if let Some(group) = words.checks.last_mut() {
                        group.lines.push(line);
                    }
                    continue;
                }
                if let Some(name) = title_of(trimmed) {
                    title = Some((kept.len(), name));
                    group = false;
                } else if !trimmed.is_empty() {
                    (title, group) = (None, false);
                    if !trimmed.starts_with(['>', '|']) {
                        words.questions.extend(questions_of(trimmed));
                    }
                }
            }
            // The empty lines around a checklist are one line without it.
            let is_double = group && trimmed.is_empty() && kept.last().is_none_or(|last| last.trim().is_empty());
            if !is_double {
                kept.push(line);
            }
        }
        words.text = kept.join("\n").trim().to_string();
        words.questions.truncate(MAX_QUESTIONS);
        words
    }

    /// The lines of the checklist that are done, and all of them.
    pub fn checked(&self) -> (usize, usize) {
        let lines = || self.checks.iter().flat_map(|group| &group.lines);
        (lines().filter(|line| line.done).count(), lines().count())
    }
}

fn check_of(line: &str) -> Option<CheckLine> {
    let line = line.strip_prefix(['-', '*', '+'])?.trim_start();
    let (done, text) = match line.strip_prefix("[ ]") {
        Some(text) => (false, text),
        None => (true, line.strip_prefix("[x]").or_else(|| line.strip_prefix("[X]"))?),
    };
    Some(CheckLine { done, text: plain(text) })
}

/// A Markdown title, or a line that is only bold.
fn title_of(line: &str) -> Option<String> {
    let level = line.bytes().take_while(|byte| *byte == b'#').count();
    if (1..=6).contains(&level) && line[level..].starts_with(' ') {
        return Some(plain(line[level..].trim_end_matches('#')));
    }
    let bold = line.trim_end().trim_end_matches(':').strip_prefix("**")?.trim_end_matches(':').strip_suffix("**")?;
    (!bold.is_empty() && !bold.contains("**")).then(|| plain(bold.trim_end_matches(':')))
}

/// The sentences of a line that end with a question mark.
fn questions_of(line: &str) -> Vec<String> {
    let line = plain(line.trim_start_matches(['-', '*', '+', ' ']));
    let mut questions = Vec::new();
    let mut start = 0;
    let mut letters = line.char_indices().peekable();
    while let Some((at, letter)) = letters.next() {
        let ends = letters.peek().is_none_or(|(_, next)| next.is_whitespace());
        if !matches!(letter, '?' | '.' | '!') || !ends {
            continue;
        }
        let sentence = line[start..=at].trim();
        start = at + letter.len_utf8();
        if letter == '?' && sentence.split_whitespace().count() >= MIN_WORDS {
            questions.push(sentence.to_string());
        }
    }
    questions
}

/// A line without the marks of Markdown around its words. A link keeps its text.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.trim();
    while let Some(open) = rest.find('[') {
        let link = rest[open..].find("](").and_then(|middle| {
            let end = rest[open + middle..].find(')')?;
            Some((open + middle, open + middle + end))
        });
        match link {
            Some((middle, end)) => {
                out.push_str(&rest[..open]);
                out.push_str(&rest[open + 1..middle]);
                rest = &rest[end + 1..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace('`', "").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    fn ticket(id: &str, edit: impl FnOnce(&mut Ticket)) -> Ticket {
        let mut ticket = Ticket { key: format!("SHOP-{id}"), ..fixtures::ticket(id) };
        edit(&mut ticket);
        ticket
    }

    fn person(name: &str) -> Option<Person> {
        Some(Person { id: name.into(), name: name.into() })
    }

    fn sprint(state: SprintState) -> Option<Sprint> {
        Some(Sprint { name: "Shop 14".into(), state })
    }

    #[test]
    fn a_ticket_goes_to_the_group_of_the_one_who_can_take_it() {
        let place = |edit: fn(&mut Ticket)| TicketPlace::of(&ticket("1", edit));
        assert_eq!(place(|t| (t.mine, t.assignee) = (true, person("Wren"))), TicketPlace::Yours);
        assert_eq!(place(|t| t.assignee = person("Heron")), TicketPlace::Others);
        assert_eq!(place(|t| t.sprint = sprint(SprintState::Active)), TicketPlace::ThisSprint);
        assert_eq!(place(|t| t.sprint = sprint(SprintState::Next)), TicketPlace::NextSprint);
        assert_eq!(place(|t| t.sprint = sprint(SprintState::Closed)), TicketPlace::Backlog);
        assert_eq!(place(|_| {}), TicketPlace::Backlog);
        let done = |t: &mut Ticket| (t.mine, t.status.stage) = (true, TicketStage::Done);
        assert_eq!(place(done), TicketPlace::Done);
    }

    #[test]
    fn the_tickets_that_started_come_first_in_their_group() {
        let mut replica = Replica::default();
        for ticket in [
            ticket("1", |t| t.updated_at = Timestamp(9)),
            ticket("2", |t| t.status.stage = TicketStage::Doing),
            ticket("3", |t| t.updated_at = Timestamp(12)),
            ticket("4", |t| t.mine = true),
        ] {
            replica.apply(Change::Ticket(Box::new(ticket)));
        }
        let keys: Vec<_> = replica.tickets_by_place().into_iter().map(|(_, ticket)| ticket.key.as_str()).collect();
        assert_eq!(keys, ["SHOP-4", "SHOP-2", "SHOP-3", "SHOP-1"]);
    }

    #[test]
    fn the_search_reads_the_key_and_the_title() {
        let ticket = ticket("12", |t| t.title = "The cart forgets the shipping cost".into());
        assert!(ticket.has_words("cart SHIPPING") && ticket.has_words("shop-12 cost") && ticket.has_words(" "));
        assert!(!ticket.has_words("cart payment"));
        assert_eq!(ticket.project(), "SHOP");
    }

    #[test]
    fn the_ticket_or_the_last_work_says_the_repository() {
        let mut replica = Replica::default();
        let workspace = Workspace {
            id: "ws".into(),
            name: "Shop".into(),
            repos: vec!["one".into(), "two".into()],
            opened_at: Timestamp(0),
            look: WorkspaceLook::default(),
        };
        for id in ["one", "two"] {
            let repo = Repo { name: format!("shop-{id}"), ..fixtures::repo(id, format!("/code/{id}")) };
            replica.apply(Change::Repo(repo));
        }
        replica.apply(Change::Workspace(workspace));
        let repos = |replica: &Replica, ticket: &Ticket| replica.repos_of_ticket(ticket, &"ws".into());
        let plain = ticket("1", |_| {});
        assert!(repos(&replica, &plain).is_empty());
        let named = ticket("2", |t| t.body = "The button of `shop-two` is grey. See shop-one-old.".into());
        assert_eq!(repos(&replica, &named), ["two".into()]);
    }

    #[test]
    fn two_workspaces_leave_a_doubt_until_a_work_decides() {
        let mut replica = Replica::default();
        for id in ["one", "two"] {
            replica.apply(Change::Repo(fixtures::repo(id, format!("/code/{id}"))));
            replica.apply(Change::Workspace(Workspace {
                id: format!("ws-{id}").into(),
                name: id.into(),
                repos: vec![id.into()],
                opened_at: Timestamp(0),
                look: WorkspaceLook::default(),
            }));
        }
        let sure = |replica: &Replica| {
            let Replica { workspaces, repos, tickets, works, threads, .. } = replica;
            Places { workspaces, repos, tickets, works, threads }.sure(&ticket("1", |_| {}))
        };
        assert_eq!(sure(&replica), None);
        let (other, thread) = (ticket("2", |_| {}), fixtures::thread("th"));
        let work = Work { workspace: "ws-two".into(), ..fixtures::work("work", &thread, &other) };
        replica.apply(Change::Ticket(Box::new(other)));
        replica.apply(Change::Work(Box::new(work)));
        assert_eq!(sure(&replica), Some(("ws-two".into(), vec!["two".into()])));
    }

    #[test]
    fn a_checklist_leaves_the_text_with_its_title() {
        let body = "Send the guide.\n\n### To check\n\n- [ ] The **button** is there\n- [x] The [page](https://a.test) opens\n\n## Notes\n\nOn a phone too.\n\n- [ ] Alone";
        let words = TicketWords::read(body);
        assert_eq!(words.text, "Send the guide.\n\n## Notes\n\nOn a phone too.");
        let check = |done, text: &str| CheckLine { done, text: text.into() };
        assert_eq!(
            words.checks,
            [
                CheckGroup {
                    name: "To check".into(),
                    lines: vec![check(false, "The button is there"), check(true, "The page opens")],
                },
                CheckGroup { name: String::new(), lines: vec![check(false, "Alone")] },
            ]
        );
        assert_eq!(words.checked(), (1, 3));
    }

    #[test]
    fn the_questions_of_the_text_come_out() {
        let body = "The page is slow. Is the limit of 20 parts still right? Really? See https://a.test/x?a=b now.\n\n- Who reads it first?\n\n> Quoted, is it a question?\n\n```\nis it code ?\n```";
        let words = TicketWords::read(body);
        assert_eq!(words.questions, ["Is the limit of 20 parts still right?", "Who reads it first?"]);
        assert_eq!(words.text, body, "a question stays in the text");
        assert!(TicketWords::read("").questions.is_empty());
    }
}
