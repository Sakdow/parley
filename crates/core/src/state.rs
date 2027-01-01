use protocol::*;
use std::collections::BTreeMap;

/// All that a decision can read. The engine loads it one time at the start, then applies each change.
/// It holds no finished step. Of the finished turns, it holds the last one of each thread and the messages that a stop
/// held after it.
#[derive(Debug, Default, Clone)]
pub struct State {
    pub workspaces: BTreeMap<WorkspaceId, Workspace>,
    pub repos: BTreeMap<RepoId, Repo>,
    pub settings: Settings,
    pub threads: BTreeMap<ThreadId, Thread>,
    pub turns: BTreeMap<TurnId, Turn>,
    pub next_turn: BTreeMap<ThreadId, u32>,
    /// Tool steps that did not end.
    pub calls: BTreeMap<StepId, Step>,
    pub next_step: BTreeMap<TurnId, u32>,
    pub decisions: BTreeMap<DecisionId, Decision>,
    pub checkpoints: BTreeMap<CheckpointId, Checkpoint>,
    pub pulls: BTreeMap<PullId, Pull>,
    pub tickets: BTreeMap<TicketId, Ticket>,
    pub works: BTreeMap<WorkId, Work>,
    pub todos: BTreeMap<TodoId, Todo>,
    pub messages: BTreeMap<MessageId, ReviewMessage>,
    pub deliveries: BTreeMap<DeliveryId, Delivery>,
    pub posts: BTreeMap<PostId, Post>,
    pub faults: BTreeMap<FaultId, Fault>,
}

impl State {
    pub fn apply(&mut self, change: &Change) {
        match change.clone() {
            Change::Workspace(w) => drop(self.workspaces.insert(w.id.clone(), w)),
            Change::WorkspaceGone(id) => drop(self.workspaces.remove(&id)),
            Change::Repo(r) => drop(self.repos.insert(r.id.clone(), r)),
            Change::RepoGone(id) => drop(self.repos.remove(&id)),
            Change::Settings(s) => self.settings = *s,
            Change::Thread(t) => drop(self.threads.insert(t.id.clone(), t)),
            Change::ThreadGone(id) => self.forget_thread(&id),
            Change::Turn(turn) => self.keep_turn(turn),
            Change::TurnGone(_, id) => {
                self.turns.remove(&id);
                self.next_step.remove(&id);
            }
            Change::Step(step) => {
                let next = self.next_step.entry(step.turn.clone()).or_default();
                *next = (*next).max(step.index + 1);
                match &step.body {
                    StepBody::Tool(tool) if tool.state == ToolState::Running => {
                        self.calls.insert(step.id.clone(), step);
                    }
                    _ => drop(self.calls.remove(&step.id)),
                }
            }
            Change::Decision(d) if d.is_live() => drop(self.decisions.insert(d.id.clone(), d)),
            Change::Decision(d) => drop(self.decisions.remove(&d.id)),
            Change::Checkpoint(c) => drop(self.checkpoints.insert(c.id.clone(), c)),
            Change::CheckpointGone(id) => drop(self.checkpoints.remove(&id)),
            Change::Pull(p) => drop(self.pulls.insert(p.id.clone(), *p)),
            Change::PullGone(id) => {
                self.messages.retain(|_, m| m.pull != id);
                self.pulls.remove(&id);
            }
            Change::Ticket(t) => drop(self.tickets.insert(t.id.clone(), *t)),
            Change::TicketGone(id) => drop(self.tickets.remove(&id)),
            Change::Work(work) => drop(self.works.insert(work.id.clone(), *work)),
            Change::WorkGone(id) => drop(self.works.remove(&id)),
            Change::Todo(todo) => drop(self.todos.insert(todo.id.clone(), todo)),
            Change::TodoGone(id) => drop(self.todos.remove(&id)),
            Change::Message(m) => drop(self.messages.insert(m.id.clone(), m)),
            Change::MessageGone(_, id) => drop(self.messages.remove(&id)),
            Change::Delivery(d) => drop(self.deliveries.insert(d.id.clone(), d)),
            Change::Post(p) => drop(self.posts.insert(p.id.clone(), p)),
            Change::Fault(f) => drop(self.faults.insert(f.id.clone(), f)),
            Change::FaultGone(id) => drop(self.faults.remove(&id)),
        }
    }

    fn keep_turn(&mut self, turn: Turn) {
        let next = self.next_turn.entry(turn.thread.clone()).or_default();
        *next = (*next).max(turn.index + 1);
        let last = *next - 1;
        let thread = turn.thread.clone();
        self.turns.insert(turn.id.clone(), turn);
        // The next message leaves after the one that did not.
        let ended = self.turns.values().filter(|t| t.thread == thread && !t.state.is_open());
        let not_sent = ended.max_by_key(|t| t.index).filter(|t| t.is_not_sent()).map(|t| t.index);
        // The messages that a stop held leave together when the thread goes on.
        let last_sent = self.turns.values().filter(|t| t.thread == thread && t.sent).map(|t| t.index).max();
        let is_held = |t: &Turn| t.is_held() && last_sent.is_none_or(|sent| t.index > sent);
        let forgotten: Vec<TurnId> = self
            .turns
            .values()
            .filter(|t| t.thread == thread && !t.state.is_open() && t.index < last)
            .filter(|t| Some(t.index) != not_sent && !is_held(t) && !self.calls.values().any(|step| step.turn == t.id))
            .map(|t| t.id.clone())
            .collect();
        for id in forgotten {
            self.turns.remove(&id);
            self.next_step.remove(&id);
        }
    }

    fn forget_thread(&mut self, id: &ThreadId) {
        self.threads.remove(id);
        self.next_turn.remove(id);
        self.turns.retain(|_, t| &t.thread != id);
        self.calls.retain(|_, s| &s.thread != id);
        self.decisions.retain(|_, d| d.thread.as_ref() != Some(id));
        self.checkpoints.retain(|_, c| &c.thread != id);
        self.deliveries.retain(|_, d| &d.thread != id);
        self.posts.retain(|_, p| &p.thread != id);
    }

    /// The thread that holds the working folder of a repository: it writes in it now, or it has work
    /// there that the user did not ship.
    pub fn holder(&self, repo: &Repo, except: &ThreadId) -> Option<&Thread> {
        self.threads.values().find(|t| {
            &t.id != except
                && !t.archived
                && t.cwd.as_deref() == Some(repo.path.as_path())
                && (matches!(t.status, ThreadStatus::Working | ThreadStatus::Waiting)
                    || matches!(t.activity, Activity::ReadyToShip { .. }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures::*;

    #[test]
    fn a_finished_turn_leaves_when_a_new_one_arrives() {
        let thread = thread("a");
        let mut state = State::default();
        state.apply(&Change::Turn(turn("one", &thread, 0)));
        assert_eq!(state.turns.len(), 1, "the last turn stays");
        state.apply(&Change::Turn(Turn { state: TurnState::Running, ..turn("two", &thread, 1) }));
        assert_eq!(state.turns.keys().map(TurnId::as_str).collect::<Vec<_>>(), ["two"]);
        assert_eq!(state.next_turn[&thread.id], 2);
    }

    #[test]
    fn the_messages_that_a_stop_held_stay_until_the_next_one_leaves() {
        let thread = thread("a");
        let mut state = State::default();
        let held = |id: &str, index| Turn { state: TurnState::Stopped, sent: false, ..turn(id, &thread, index) };
        state.apply(&Change::Turn(Turn { sent: true, ..turn("one", &thread, 0) }));
        state.apply(&Change::Turn(held("three", 2)));
        state.apply(&Change::Turn(held("two", 1)));
        assert!(state.turns.contains_key(&"two".into()) && state.turns.contains_key(&"three".into()));
        state.apply(&Change::Turn(Turn { state: TurnState::Running, sent: true, ..turn("four", &thread, 3) }));
        assert_eq!(state.turns.keys().map(TurnId::as_str).collect::<Vec<_>>(), ["four"]);
    }

    #[test]
    fn a_closed_decision_does_not_stay_in_memory() {
        let thread = thread("a");
        let mut state = State::default();
        let open = decision("d", &thread);
        state.apply(&Change::Decision(open.clone()));
        state.apply(&Change::Decision(Decision { expired: true, ..open }));
        assert!(state.decisions.is_empty());
    }

    #[test]
    fn a_deleted_thread_takes_all_its_objects() {
        let thread = thread("a");
        let mut state = State::default();
        for change in [
            Change::Thread(thread.clone()),
            Change::Turn(turn("t", &thread, 0)),
            Change::Decision(decision("d", &thread)),
            Change::ThreadGone(thread.id.clone()),
        ] {
            state.apply(&change);
        }
        assert!(state.threads.is_empty() && state.turns.is_empty() && state.decisions.is_empty());
    }
}
