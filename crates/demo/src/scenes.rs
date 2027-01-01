//! The states of the app that a screen or a test opens. Each one is the scene of `Demo::new` with a change.

use crate::{Demo, scene};
use protocol::Change;
use scene::Moment;

impl Demo {
    /// A new computer: Git has no identity, the forge has no token and the languages have no program.
    pub fn unset() -> Self {
        let mut demo = Self::new();
        demo.setup = scene::unset();
        demo
    }

    /// The scene where a thread has almost no context left.
    pub fn full_context() -> Self {
        let mut demo = Self::new();
        scene::full_context(&mut demo);
        demo
    }

    /// Two questions of Claude wait for the user.
    pub fn asking() -> Self {
        let mut demo = Self::new();
        scene::asks(&mut demo);
        demo
    }

    /// The user has nothing to do.
    pub fn no_todos() -> Self {
        let mut demo = Self::new();
        demo.state.todos.clear();
        demo
    }

    /// More todos than a screen shows.
    pub fn many_todos() -> Self {
        let mut demo = Self::no_todos();
        scene::many_todos().into_iter().for_each(|todo| demo.put(Change::Todo(todo)));
        demo
    }

    /// The same kind of conversation, with a question that waits in the message box.
    pub fn trip() -> Self {
        let mut demo = Self::new();
        scene::trip(&mut demo);
        demo
    }

    /// The agents of a work, with a profile, a step and a list of the user.
    pub fn at_work() -> Self {
        let mut demo = Self::new();
        scene::at_work(&mut demo);
        demo
    }

    /// The agents worked for two hours. `more` of them help on the same task.
    pub fn active(more: usize) -> Self {
        let mut demo = Self::at_work();
        scene::activity(&mut demo, more);
        demo
    }

    /// Claude works on a ticket.
    pub fn on_ticket(moment: Moment) -> Self {
        let mut demo = Self::new();
        scene::on_ticket(&mut demo, moment);
        demo
    }

    /// Claude asks the user in the middle of its plan of a ticket.
    pub fn held_on_ticket() -> Self {
        let mut demo = Self::new();
        scene::held(&mut demo);
        demo
    }

    /// Claude works on many tickets, each one at another step.
    pub fn on_tickets() -> Self {
        let mut demo = Self::on_ticket(Moment::Review);
        scene::others(&mut demo);
        demo
    }

    /// The folder of a repository is gone, and a message of its thread did not leave.
    pub fn moved() -> Self {
        let mut demo = Self::new();
        scene::moved(&mut demo);
        demo
    }

    /// A plan waits for the user.
    pub fn proposed_plan() -> Self {
        let mut demo = Self::new();
        scene::proposed_plan(&mut demo);
        demo
    }

    /// A command fails in the middle of a turn.
    pub fn failed_command() -> Self {
        let mut demo = Self::new();
        scene::failed_command(&mut demo);
        demo
    }

    /// A command goes on after the end of the turn.
    pub fn waits() -> Self {
        let mut demo = Self::new();
        scene::waits(&mut demo);
        demo
    }

    /// Claude reads files outside the repositories.
    pub fn read_files() -> Self {
        let mut demo = Self::new();
        scene::read_files(&mut demo);
        demo
    }

    /// A thread follows a plan and runs a command.
    pub fn live() -> Self {
        let mut demo = Self::new();
        scene::live(&mut demo);
        demo
    }

    /// Four subagents share a task. Two of them still work.
    pub fn team() -> Self {
        let mut demo = Self::new();
        scene::team(&mut demo);
        demo
    }

    /// The thread is open in the Claude app, and a message comes from there.
    pub fn remote() -> Self {
        let mut demo = Self::new();
        scene::remote(&mut demo);
        demo
    }

    /// Two messages wait for the end of the turn of `live`.
    pub fn queued() -> Self {
        let mut demo = Self::new();
        scene::queued(&mut demo);
        demo
    }

    /// A message waits in the message box of a thread that is not open.
    pub fn drafted() -> Self {
        let mut demo = Self::new();
        scene::drafted(&mut demo);
        demo
    }

    /// A thread of 1,000 turns and 10,000 steps, beside the scene.
    pub fn long() -> Self {
        let mut demo = Self::new();
        scene::long(&mut demo, 1_000);
        demo
    }
}
