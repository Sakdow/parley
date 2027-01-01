//! What the user writes on a ticket, and what the tracker says about it.

use crate::*;
use std::time::Duration;

/// The user can cancel a comment during this time.
const COMMENT_HOLD: Duration = Duration::from_secs(5);

/// The plans that start alone after one read. The other new tickets wait for a click.
const PLANS_AT_ONCE: usize = 3;

const CUT: &str =
    "The app stopped while the comment left. Look at the ticket in the tracker, then send it again if it is not there.";

/// A moment of the work that can change the status of its ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    Start,
    Open,
    Merged,
}

impl State {
    /// The move that the settings ask for. A ticket never goes back.
    fn move_at(&self, moment: Moment, ticket: &Ticket) -> Option<TicketEdit> {
        let tracker = Some(&self.settings.tracker).filter(|tracker| tracker.is_connected())?;
        let (name, stage) = match moment {
            Moment::Start => (&tracker.moves.start, TicketStage::Doing),
            Moment::Open => (&tracker.moves.open, TicketStage::Doing),
            Moment::Merged => (&tracker.moves.merged, TicketStage::Done),
        };
        let name = name.as_ref().filter(|name| **name != ticket.status.name)?;
        let is_late = match moment {
            Moment::Start => ticket.status.stage != TicketStage::Todo,
            Moment::Open | Moment::Merged => ticket.status.stage == TicketStage::Done,
        };
        let known = self.tickets.values().map(|ticket| &ticket.status).find(|status| status.name == *name).cloned();
        let to = known.unwrap_or_else(|| TicketStatus { id: String::new(), name: name.clone(), stage });
        let to = TicketMove { id: String::new(), to, resolutions: Vec::new() };
        (!is_late).then_some(TicketEdit::Move { to, resolution: None })
    }

    /// The user keeps this ticket here, so it stays when the tracker does not give it any more.
    pub fn keeps_ticket(&self, ticket: &Ticket) -> bool {
        ticket.pinned
            || ticket.later
            || ticket.outbox.is_some()
            || self.works.values().any(|work| work.ticket == ticket.id)
    }

    /// The identifier of the user in the tracker, from a ticket that the user has.
    fn my_account(&self) -> Option<&str> {
        let mine = self.tickets.values().find(|ticket| ticket.mine);
        mine.and_then(|ticket| ticket.assignee.as_ref()).map(|me| me.id.as_str())
    }

    /// The work that starts without a click on a ticket that arrives for the user. The first step stops, so nothing
    /// changes before the user reads it.
    fn first_plan(&self, ticket: &Ticket, id: WorkId) -> Option<WorkStart> {
        if !ticket.mine || self.settings.tracker.is_final(&ticket.status) {
            return None;
        }
        let Self { workspaces, repos, tickets, works, threads, .. } = self;
        let (workspace, repos) = Places { workspaces, repos, tickets, works, threads }.sure(ticket)?;
        let crew = &self.settings.crew;
        let mut steps = crew.planned(&crew.first_list());
        steps.first_mut()?.model.stop = true;
        Some(WorkStart { id, ticket: ticket.id.clone(), workspace, repos, note: String::new(), steps })
    }
}

/// The value of the edit, as the ticket shows it.
fn written(edit: &TicketEdit, ticket: Ticket, me: Option<&str>) -> Ticket {
    match edit {
        TicketEdit::Move { to, resolution } => {
            let resolution = resolution.clone().or(ticket.resolution).filter(|_| to.to.stage == TicketStage::Done);
            Ticket { status: to.to.clone(), resolution, ..ticket }
        }
        TicketEdit::Owner(owner) => Ticket { owner: owner.clone(), ..ticket },
        TicketEdit::Assignee(assignee) => {
            let mine = assignee.as_ref().is_some_and(|person| me == Some(person.id.as_str()));
            Ticket { assignee: assignee.clone(), mine, ..ticket }
        }
    }
}

impl Draft<'_> {
    fn put_ticket(&mut self, ticket: Ticket) {
        self.put(Change::Ticket(Box::new(ticket)));
    }

    pub fn ticket_command(&mut self, command: Command) -> Result<(), Refusal> {
        match command {
            Command::LaterTicket { ticket, on } => {
                let ticket = self.ticket(&ticket)?;
                self.put_ticket(Ticket { later: on, ..ticket });
                return Ok(());
            }
            Command::CancelComment { ticket } => return self.cancel_comment(&ticket),
            Command::SetTrackerToken { token } => {
                self.run(Effect::StoreTrackerToken { token });
                return Ok(());
            }
            _ => {}
        }
        if !self.state.settings.tracker.is_connected() {
            return Err(Refusal::new(RefusalCode::NotConfigured, "connect the tracker in the settings"));
        }
        match command {
            Command::CheckTickets => self.run(Effect::PollTickets),
            Command::WatchTicket { text } => self.run(Effect::FindTicket { text }),
            Command::EditTicket { ticket, edit } => self.edit_ticket(&ticket, edit)?,
            Command::CommentTicket { ticket, text } => self.hold_comment(&ticket, &text)?,
            _ => return Err(wrong_state("this command is not about a ticket")),
        }
        Ok(())
    }

    pub(crate) fn follow_work(&mut self, id: &TicketId, moment: Moment) -> Result<(), Refusal> {
        let Ok(ticket) = self.ticket(id) else { return Ok(()) };
        match self.state.move_at(moment, &ticket) {
            Some(edit) => self.edit_ticket(id, edit),
            None => Ok(()),
        }
    }

    /// The last open pull request of a work takes its ticket with it.
    pub(crate) fn pull_merged(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let is_open = |id: &PullId| self.pull(id).is_ok_and(|pull| pull.state == PullState::Open);
        let is_over = |work: &&Work| {
            let made = work.steps.iter().filter_map(WorkStep::shown).flat_map(|result| &result.pulls);
            let sent = self.state.threads.get(&work.thread).and_then(|thread| thread.delivered.as_ref());
            let pulls: Vec<&PullId> = made.chain(sent).collect();
            pulls.contains(&pull) && !pulls.into_iter().any(is_open)
        };
        let over: Vec<TicketId> = self.state.works.values().filter(is_over).map(|work| work.ticket.clone()).collect();
        over.iter().try_for_each(|ticket| self.follow_work(ticket, Moment::Merged))?;
        self.work_merged(pull)
    }

    /// The new value shows at once. The ticket takes its old value back if the tracker refuses.
    fn edit_ticket(&mut self, id: &TicketId, edit: TicketEdit) -> Result<(), Refusal> {
        let before = self.ticket(id)?;
        let after = written(&edit, before.clone(), self.state.my_account());
        if after == before {
            return Ok(());
        }
        self.put_ticket(after);
        self.run(Effect::EditTicket { ticket: id.clone(), edit, before: Box::new(before) });
        Ok(())
    }

    /// Only the field of the edit goes back, and only if nothing changed it after.
    pub fn edit_failed(&mut self, id: &TicketId, edit: &TicketEdit, before: Ticket) -> Result<(), Refusal> {
        let now = self.ticket(id)?;
        let old = match edit {
            TicketEdit::Move { to, .. } if now.status == to.to => {
                Ticket { status: before.status, resolution: before.resolution, ..now }
            }
            TicketEdit::Owner(owner) if now.owner == *owner => Ticket { owner: before.owner, ..now },
            TicketEdit::Assignee(assignee) if now.assignee == *assignee => {
                Ticket { assignee: before.assignee, mine: before.mine, ..now }
            }
            _ => return Ok(()),
        };
        self.put_ticket(old);
        Ok(())
    }

    fn hold_comment(&mut self, id: &TicketId, text: &str) -> Result<(), Refusal> {
        let ticket = self.ticket(id)?;
        let text = text.trim();
        if text.is_empty() {
            return Err(Refusal::new(RefusalCode::Invalid, "write the comment"));
        }
        let leaves = |held: &HeldComment| matches!(held.send, SendState::Held { .. } | SendState::Sending);
        if ticket.outbox.as_ref().is_some_and(leaves) {
            return Err(wrong_state("another comment is leaving"));
        }
        if ticket.outbox.as_ref().is_some_and(|held| held.text.trim() != text) {
            return Err(wrong_state("the comment before did not leave. Send it again or take it back first"));
        }
        let at = self.now + COMMENT_HOLD;
        self.run(Effect::HoldComment { ticket: id.clone(), at });
        self.put_ticket(Ticket {
            outbox: Some(HeldComment { text: text.into(), send: SendState::Held { at } }),
            ..ticket
        });
        Ok(())
    }

    fn cancel_comment(&mut self, id: &TicketId) -> Result<(), Refusal> {
        let ticket = self.ticket(id)?;
        match &ticket.outbox {
            Some(held) if held.send == SendState::Sending => {
                Err(Refusal::new(RefusalCode::Expired, "the comment left already"))
            }
            Some(_) => {
                self.put_ticket(Ticket { outbox: None, ..ticket });
                Ok(())
            }
            None => Err(Refusal::new(RefusalCode::Expired, "the comment left already")),
        }
    }

    pub fn comment_due(&mut self, id: &TicketId) -> Result<(), Refusal> {
        let ticket = self.ticket(id)?;
        let Some(HeldComment { text, send: SendState::Held { at } }) = ticket.outbox.clone() else { return Ok(()) };
        if at > self.now {
            return Ok(());
        }
        self.run(Effect::SendComment { ticket: id.clone(), text: text.clone() });
        self.put_ticket(Ticket { outbox: Some(HeldComment { text, send: SendState::Sending }), ..ticket });
        Ok(())
    }

    /// `failure` says why the comment is not in the tracker. The text stays, so the user can send it again.
    pub fn comment_left(&mut self, id: &TicketId, failure: Option<String>) -> Result<(), Refusal> {
        let ticket = self.ticket(id)?;
        let Some(held) = ticket.outbox.clone().filter(|held| held.send == SendState::Sending) else { return Ok(()) };
        self.put_ticket(match failure {
            Some(reason) => {
                Ticket { outbox: Some(HeldComment { send: SendState::Failed { reason }, ..held }), ..ticket }
            }
            None => Ticket { outbox: None, comments: ticket.comments + 1, ..ticket },
        });
        Ok(())
    }

    /// The tracker gives everything except what the user keeps in the app, which can change during the read.
    pub fn ticket_seen(&mut self, read: Ticket) {
        let known = self.ticket(&read.id).ok();
        let ticket = match &known {
            Some(old) => Ticket { later: old.later, pinned: old.pinned, outbox: old.outbox.clone(), ..read },
            None => read,
        };
        if known.as_ref() != Some(&ticket) {
            self.put_ticket(ticket);
        }
    }

    pub fn tickets_read(&mut self, changed: Vec<Ticket>, gone: Vec<TicketId>, follows: bool) -> Result<(), Refusal> {
        let plans = follows && self.state.settings.tracker.plan_new;
        let is_new = |ticket: &&Ticket| plans && !self.state.tickets.contains_key(&ticket.id);
        let new: Vec<Ticket> = changed.iter().filter(is_new).cloned().collect();
        for ticket in changed {
            self.ticket_seen(ticket);
        }
        self.drop_tickets(gone);
        let mut plans = Vec::new();
        for ticket in new {
            let id = self.id();
            plans.extend(self.state.first_plan(&ticket, id));
        }
        let starts = plans.into_iter().take(PLANS_AT_ONCE);
        starts.into_iter().try_for_each(|start| self.start_work(start))
    }

    fn drop_tickets(&mut self, gone: Vec<TicketId>) {
        for id in gone {
            if self.state.tickets.get(&id).is_some_and(|ticket| !self.state.keeps_ticket(ticket)) {
                self.put(Change::TicketGone(id));
            }
        }
    }

    pub fn tracker_token_stored(&mut self, present: bool) {
        let mut settings = self.settings();
        settings.tracker.has_token = present;
        self.put(Change::Settings(settings.into()));
        match present {
            true => self.run(Effect::PollTickets),
            false => self.drop_tickets(self.state.tickets.keys().cloned().collect()),
        }
    }

    /// After a new start, a held comment is a draft again: nobody was there to cancel it. The app does not know if a
    /// comment that was leaving arrived, so it never sends it again alone.
    pub fn release_comments(&mut self) {
        for ticket in self.state.tickets.values() {
            let send = match ticket.outbox.as_ref().map(|held| &held.send) {
                Some(SendState::Held { .. }) => SendState::Idle,
                Some(SendState::Sending) => SendState::Failed { reason: CUT.into() },
                _ => continue,
            };
            let outbox = ticket.outbox.clone().map(|held| HeldComment { send, ..held });
            self.out.changes.push(Change::Ticket(Box::new(Ticket { outbox, ..ticket.clone() })));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

    use super::*;
    use protocol::fixtures;
    use serde_json::json;

    const ID: &str = "tk_1";

    struct Desk {
        state: State,
        ids: IdGen,
        now: Timestamp,
    }

    impl Desk {
        fn new() -> Self {
            let mut state = State::default();
            state.settings.tracker = TrackerSettings {
                url: Some("https://tracker.test".into()),
                has_token: true,
                ..TrackerSettings::default()
            };
            state.apply(&Change::Ticket(Box::new(fixtures::ticket(ID))));
            Self { state, ids: IdGen::sequence(), now: Timestamp(1_000) }
        }

        fn has_a_workspace(&mut self) {
            self.state.apply(&Change::Repo(fixtures::repo("shop", "/code/shop")));
            self.state.apply(&Change::Workspace(Workspace {
                id: "ws".into(),
                name: "Work".into(),
                repos: vec!["shop".into()],
                opened_at: Timestamp(0),
                look: WorkspaceLook::default(),
            }));
        }

        fn play(&mut self, input: Input) -> Result<Vec<Effect>, Refusal> {
            let outcome = decide(&self.state, input, &mut Context { now: self.now, ids: &mut self.ids })?;
            outcome.changes.iter().for_each(|change| self.state.apply(change));
            Ok(outcome.effects)
        }

        fn ask(&mut self, command: Command) -> Result<Vec<Effect>, Refusal> {
            self.play(Input::Command(command))
        }

        fn tell(&mut self, fact: Fact) -> Vec<Effect> {
            self.play(Input::Fact(fact)).unwrap()
        }

        fn ticket(&self) -> &Ticket {
            &self.state.tickets[&ID.into()]
        }

        fn put(&mut self, edit: impl FnOnce(&mut Ticket)) {
            let mut ticket = self.ticket().clone();
            edit(&mut ticket);
            self.state.apply(&Change::Ticket(Box::new(ticket)));
        }

        fn edit(&mut self, edit: TicketEdit) -> Vec<Effect> {
            self.ask(Command::EditTicket { ticket: ID.into(), edit }).unwrap()
        }

        fn comment(&mut self, text: &str) -> Result<Vec<Effect>, Refusal> {
            self.ask(Command::CommentTicket { ticket: ID.into(), text: text.into() })
        }

        fn send(&self) -> Option<SendState> {
            self.ticket().outbox.as_ref().map(|held| held.send.clone())
        }

        fn wait(&mut self, millis: i64) {
            self.now = Timestamp(self.now.0 + millis);
        }
    }

    fn person(name: &str) -> Person {
        Person { id: name.to_lowercase(), name: name.into() }
    }

    fn to_done() -> TicketEdit {
        let to = TicketStatus { id: "3".into(), name: "Done".into(), stage: TicketStage::Done };
        TicketEdit::Move {
            to: TicketMove { id: "31".into(), to, resolutions: vec!["Fixed".into()] },
            resolution: Some("Fixed".into()),
        }
    }

    #[test]
    fn an_edit_shows_at_once_and_goes_back_when_the_tracker_refuses() {
        let mut desk = Desk::new();
        let before = desk.ticket().clone();
        let effects = desk.edit(to_done());
        assert_eq!((desk.ticket().status.name.as_str(), desk.ticket().resolution.as_deref()), ("Done", Some("Fixed")));
        assert_eq!(
            effects,
            [Effect::EditTicket { ticket: ID.into(), edit: to_done(), before: Box::new(before.clone()) }]
        );
        desk.put(|ticket| ticket.title = "Another title".into());
        desk.tell(Fact::EditFailed { ticket: ID.into(), edit: to_done(), before: Box::new(before) });
        let ticket = desk.ticket();
        assert_eq!((ticket.status.name.as_str(), &ticket.resolution), ("To do", &None));
        assert_eq!(ticket.title, "Another title", "the other fields stay");
    }

    #[test]
    fn a_refused_edit_does_not_remove_the_next_one() {
        let mut desk = Desk::new();
        let before = desk.ticket().clone();
        let (first, second) = (TicketEdit::Owner(Some(person("Heron"))), TicketEdit::Owner(Some(person("Wren"))));
        desk.edit(first.clone());
        desk.edit(second);
        desk.tell(Fact::EditFailed { ticket: ID.into(), edit: first, before: Box::new(before) });
        assert_eq!(desk.ticket().owner, Some(person("Wren")));
    }

    #[test]
    fn a_ticket_that_the_user_takes_is_theirs() {
        let mut desk = Desk::new();
        let mine = Ticket { mine: true, assignee: Some(person("Wren")), ..fixtures::ticket("tk_2") };
        desk.state.apply(&Change::Ticket(Box::new(mine)));
        desk.edit(TicketEdit::Assignee(Some(person("Wren"))));
        assert!(desk.ticket().mine);
        assert_eq!(desk.edit(TicketEdit::Assignee(Some(person("Wren")))), [], "the same value writes nothing");
        desk.edit(TicketEdit::Assignee(None));
        assert!(!desk.ticket().mine);
    }

    #[test]
    fn a_comment_waits_then_leaves() {
        let mut desk = Desk::new();
        let at = Timestamp(6_000);
        assert_eq!(desk.comment("  Hello  ").unwrap(), [Effect::HoldComment { ticket: ID.into(), at }]);
        assert_eq!(desk.comment("Another").unwrap_err().code, RefusalCode::WrongState);
        assert_eq!(desk.tell(Fact::CommentDue { ticket: ID.into() }), [], "the time is not over");
        desk.wait(5_000);
        let sent = desk.tell(Fact::CommentDue { ticket: ID.into() });
        assert_eq!(sent, [Effect::SendComment { ticket: ID.into(), text: "Hello".into() }]);
        assert_eq!(desk.tell(Fact::CommentDue { ticket: ID.into() }), [], "it leaves one time");
        let late = desk.ask(Command::CancelComment { ticket: ID.into() }).unwrap_err();
        assert_eq!(late.code, RefusalCode::Expired);
        desk.tell(Fact::CommentLeft { ticket: ID.into(), failure: None });
        assert_eq!((desk.send(), desk.ticket().comments), (None, 1));
    }

    #[test]
    fn a_comment_that_the_user_cancels_never_leaves() {
        let mut desk = Desk::new();
        desk.comment("Hello").unwrap();
        desk.ask(Command::CancelComment { ticket: ID.into() }).unwrap();
        desk.wait(5_000);
        assert_eq!(desk.tell(Fact::CommentDue { ticket: ID.into() }), []);
        assert_eq!(desk.comment(" \n ").unwrap_err().code, RefusalCode::Invalid);
    }

    #[test]
    fn a_comment_that_failed_keeps_its_text() {
        let mut desk = Desk::new();
        desk.comment("Hello").unwrap();
        desk.wait(5_000);
        desk.tell(Fact::CommentDue { ticket: ID.into() });
        desk.tell(Fact::CommentLeft { ticket: ID.into(), failure: Some("No network.".into()) });
        assert_eq!(desk.ticket().outbox.as_ref().unwrap().text, "Hello");
        assert_eq!(desk.send(), Some(SendState::Failed { reason: "No network.".into() }));
        let refusal = desk.comment("Another one").unwrap_err();
        assert!(refusal.detail.contains("the comment before did not leave"), "{refusal:?}");
        assert_eq!(desk.ticket().outbox.as_ref().unwrap().text, "Hello", "the app does not lose the first text");
        desk.comment("Hello").unwrap();
        assert!(matches!(desk.send(), Some(SendState::Held { .. })));
    }

    #[test]
    fn after_a_new_start_no_comment_leaves_alone() {
        let mut desk = Desk::new();
        desk.comment("Hello").unwrap();
        assert_eq!(desk.tell(Fact::EngineStarted), []);
        assert_eq!(desk.send(), Some(SendState::Idle));
        desk.comment("Hello").unwrap();
        desk.wait(5_000);
        desk.tell(Fact::CommentDue { ticket: ID.into() });
        desk.tell(Fact::EngineStarted);
        assert!(matches!(desk.send(), Some(SendState::Failed { .. })));
    }

    #[test]
    fn a_read_keeps_what_only_the_app_knows() {
        let mut desk = Desk::new();
        desk.put(|ticket| ticket.later = true);
        let read = Ticket { title: "New".into(), ..fixtures::ticket(ID) };
        desk.tell(Fact::TicketsRead { changed: vec![read], gone: Vec::new(), follows: true });
        assert_eq!((desk.ticket().title.as_str(), desk.ticket().later), ("New", true));
    }

    /// Reads one ticket of the user, then gives the tickets that Claude works on.
    fn planned(desk: &mut Desk, id: &str, follows: bool, edit: fn(&mut Ticket)) -> Vec<String> {
        let mut ticket = Ticket { mine: true, ..fixtures::ticket(id) };
        edit(&mut ticket);
        desk.tell(Fact::TicketsRead { changed: vec![ticket], gone: Vec::new(), follows });
        desk.state.works.values().map(|work| work.ticket.to_string()).collect()
    }

    #[test]
    fn a_new_ticket_of_the_user_gets_its_plan() {
        let mut desk = Desk::new();
        desk.state.apply(&Change::Repo(fixtures::repo("shop", "/code/shop")));
        assert!(planned(&mut desk, "off", true, |_| {}).is_empty(), "the switch is off");
        desk.state.settings.tracker.plan_new = true;
        assert!(planned(&mut desk, "nowhere", true, |_| {}).is_empty(), "no workspace has its repository");
        desk.has_a_workspace();
        assert!(planned(&mut desk, "first", false, |_| {}).is_empty(), "the first read gives what was there before");
        assert!(planned(&mut desk, "first", true, |ticket| ticket.title = "Another".into()).is_empty());
        assert!(planned(&mut desk, ID, true, |_| {}).is_empty(), "a known ticket that the user takes is not new");
        assert!(planned(&mut desk, "free", true, |ticket| ticket.mine = false).is_empty());
        assert!(planned(&mut desk, "over", true, |ticket| ticket.status.stage = TicketStage::Done).is_empty());
        assert!(planned(&mut desk, "check", true, |ticket| ticket.status.name = "In Qualif".into()).is_empty());

        desk.state.settings.crew.first = "claude-decides".into();
        assert_eq!(planned(&mut desk, "new", true, |_| {}), ["new"]);
        let work = desk.state.works.values().next().unwrap();
        assert!(work.steps[0].model.stop, "the user reads the first step before the next one");
        assert_eq!(work.steps[0].state, StepState::Running);
        assert_eq!(desk.state.threads[&work.thread].repos().collect::<Vec<_>>(), [&RepoId::from("shop")]);
        assert_eq!(planned(&mut desk, "new", true, |ticket| ticket.title = "Another".into()).len(), 1);
    }

    #[test]
    fn a_plan_that_starts_alone_moves_its_ticket_when_the_user_goes_on() {
        let mut desk = Desk::new();
        desk.has_a_workspace();
        desk.state.settings.tracker.plan_new = true;
        desk.state.settings.tracker.moves.start = Some("In progress".into());
        let new = Ticket { mine: true, ..fixtures::ticket("new") };
        let effects = desk.tell(Fact::TicketsRead { changed: vec![new], gone: Vec::new(), follows: true });
        assert!(moves(&effects).is_empty(), "the user decided nothing");
        let work = desk.state.works.values().next().unwrap().clone();
        let tool = tools::AppTool::parse("finish_step", json!({ "step": work.steps[0].key, "summary": "A plan" }));
        desk.tell(Fact::Tool { thread: work.thread.clone(), call: "call".into(), caller: None, tool: tool.unwrap() });
        let (usage, thread) = (Usage::default(), work.thread);
        let end = AgentFact::TurnEnd { usage, stopped: false, error: None, alone: false, reply: None };
        desk.tell(Fact::Agent { thread, fact: end });
        let effects = desk.ask(Command::GoOn { work: work.id, note: String::new() }).unwrap();
        assert_eq!(moves(&effects), ["In progress"]);
    }

    #[test]
    fn only_some_plans_start_alone_after_one_read() {
        let mut desk = Desk::new();
        desk.has_a_workspace();
        desk.state.settings.tracker.plan_new = true;
        let new = |index| Ticket { mine: true, ..fixtures::ticket(&format!("new-{index}")) };
        let changed: Vec<Ticket> = (0..9).map(new).collect();
        desk.tell(Fact::TicketsRead { changed, gone: Vec::new(), follows: true });
        assert_eq!((desk.state.tickets.len(), desk.state.works.len()), (10, PLANS_AT_ONCE));
    }

    /// The names of the statuses that the tracker is asked for.
    fn moves(effects: &[Effect]) -> Vec<&str> {
        let name = |effect| match effect {
            &Effect::EditTicket { edit: TicketEdit::Move { ref to, .. }, .. } => Some(to.to.name.as_str()),
            _ => None,
        };
        effects.iter().filter_map(name).collect()
    }

    #[test]
    fn the_ticket_follows_the_work() {
        let mut desk = Desk::new();
        desk.has_a_workspace();
        let start = |desk: &mut Desk| {
            let steps = desk.state.settings.crew.planned(&desk.state.settings.crew.first_list());
            let repos = vec!["shop".into()];
            let start = WorkStart {
                id: "work".into(),
                ticket: ID.into(),
                workspace: "ws".into(),
                repos,
                note: String::new(),
                steps,
            };
            let effects = desk.ask(Command::StartWork(Box::new(start))).unwrap();
            moves(&effects).join(" ")
        };
        assert_eq!(start(&mut desk), "", "the settings name no status");

        let mut desk = Desk::new();
        desk.has_a_workspace();
        let name = |name: &str| Some(name.to_string());
        desk.state.settings.tracker.moves =
            WorkMoves { start: name("In progress"), open: name("In review"), merged: name("Done") };
        assert_eq!(start(&mut desk), "In progress");
        assert_eq!(
            (desk.ticket().status.name.as_str(), desk.ticket().status.stage),
            ("In progress", TicketStage::Doing)
        );

        let mut work = desk.state.works.values().next().unwrap().clone();
        let result = StepResult { pulls: vec!["one".into(), "two".into()], ..StepResult::default() };
        work.steps[0].result = Some(result);
        desk.state.apply(&Change::Work(Box::new(work)));
        for id in ["one", "two"] {
            desk.state.apply(&Change::Pull(Box::new(fixtures::pull(id))));
        }
        let ended = |desk: &mut Desk, id: &str, how| {
            let effects = desk.tell(Fact::PullEnded { pull: id.into(), how });
            moves(&effects).join(" ")
        };
        assert_eq!(ended(&mut desk, "one", EndHow::Merge), "", "the second one is still open");
        assert_eq!(ended(&mut desk, "two", EndHow::Merge), "Done");
        assert_eq!(ended(&mut desk, "two", EndHow::Merge), "", "one time");
    }

    #[test]
    fn a_ticket_never_goes_back() {
        let mut state = Desk::new().state;
        let name = |name: &str| Some(name.to_string());
        state.settings.tracker.moves =
            WorkMoves { start: name("Ready"), open: name("In review"), merged: name("Done") };
        let at = |stage, status: &str| {
            let status = TicketStatus { id: "7".into(), name: status.into(), stage };
            Ticket { status, ..fixtures::ticket(ID) }
        };
        let moves = |ticket: &Ticket| {
            [Moment::Start, Moment::Open, Moment::Merged].map(|moment| state.move_at(moment, ticket).is_some())
        };
        assert_eq!(moves(&at(TicketStage::Todo, "New")), [true, true, true]);
        assert_eq!(moves(&at(TicketStage::Todo, "Ready")), [false, true, true]);
        assert_eq!(moves(&at(TicketStage::Doing, "In review")), [false, false, true]);
        assert_eq!(moves(&at(TicketStage::Done, "Declined")), [false, false, false]);
        state.settings.tracker.has_token = false;
        assert!(state.move_at(Moment::Start, &at(TicketStage::Todo, "New")).is_none());
    }

    #[test]
    fn a_ticket_that_the_user_keeps_does_not_go() {
        let gone = |desk: &mut Desk| {
            desk.tell(Fact::TicketsRead { changed: Vec::new(), gone: vec![ID.into()], follows: true });
            desk.state.tickets.is_empty()
        };
        assert!(gone(&mut Desk::new()));
        let keep: [fn(&mut Ticket); 3] = [
            |ticket| ticket.later = true,
            |ticket| ticket.pinned = true,
            |ticket| ticket.outbox = Some(HeldComment { text: "Hello".into(), send: SendState::Idle }),
        ];
        for edit in keep {
            let mut desk = Desk::new();
            desk.put(edit);
            assert!(!gone(&mut desk));
        }
    }

    #[test]
    fn the_token_starts_a_read_and_its_end_removes_the_tickets() {
        let mut desk = Desk::new();
        desk.state.settings.tracker.has_token = false;
        assert_eq!(desk.comment("Hello").unwrap_err().code, RefusalCode::NotConfigured);
        assert_eq!(desk.tell(Fact::TrackerTokenStored { present: true }), [Effect::PollTickets]);
        assert!(desk.state.settings.tracker.has_token);
        assert_eq!(desk.tell(Fact::TrackerTokenStored { present: false }), []);
        assert!(desk.state.tickets.is_empty());
    }

    #[test]
    fn new_settings_keep_the_token_and_read_again() {
        let mut desk = Desk::new();
        let mut settings = desk.state.settings.clone();
        settings.tracker.has_token = false;
        assert_eq!(desk.ask(Command::UpdateSettings(settings.clone().into())).unwrap(), []);
        assert!(desk.state.settings.tracker.has_token);
        settings.tracker.projects = vec!["SHOP".into()];
        assert_eq!(desk.ask(Command::UpdateSettings(settings.into())).unwrap(), [Effect::PollTickets]);
    }

    #[test]
    fn a_new_address_forgets_the_teams_of_the_old_tracker() {
        let mut desk = Desk::new();
        let teams = |id| vec![TrackerTeam { id, name: "Shop".into() }];
        let mut settings = desk.state.settings.clone();
        settings.tracker.teams = teams(1);
        assert_eq!(desk.ask(Command::UpdateSettings(settings.clone().into())).unwrap(), [Effect::PollTickets]);
        settings.tracker.url = Some("https://other.test".into());
        desk.ask(Command::UpdateSettings(settings.clone().into())).unwrap();
        assert!(desk.state.settings.tracker.teams.is_empty(), "another board has the same id there");
        (settings.tracker.url, settings.tracker.teams) = (Some("https://third.test".into()), teams(2));
        desk.ask(Command::UpdateSettings(settings.into())).unwrap();
        assert_eq!(desk.state.settings.tracker.teams, teams(2));
    }
}
