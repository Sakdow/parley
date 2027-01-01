//! The agents that start and the ones that give their result while the page shows them: a letter goes between each one
//! and Claude.

use super::Who;
use crate::{client::Ask as _, team};
use protocol::ThreadId;
use std::collections::HashSet;
use ui::{
    pixel::{letter, spot_of},
    prelude::*,
};

/// What the page knew at its last look. A conversation that the page did not know sends no letter.
#[derive(Default)]
pub struct Ends {
    threads: HashSet<ThreadId>,
    works: HashSet<Who>,
}

/// The agents that changed since the last look.
#[derive(Default)]
pub struct Moves {
    started: Vec<Who>,
    /// One that the user stopped gives no result.
    ended: Vec<Who>,
}

impl Ends {
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    pub fn look<'a>(&mut self, threads: impl Iterator<Item = &'a ThreadId>, cx: &App) -> Moves {
        let mut moves = Moves::default();
        let mut now = Self::default();
        for thread in threads {
            let Some(open) = cx.replica().open.get(thread) else { continue };
            let is_known = self.threads.contains(thread);
            for agent in team::of(open) {
                let who = Who { thread: thread.clone(), call: Some(agent.call().into()) };
                let worked = self.works.contains(&who);
                match agent.state() {
                    AgentState::Working => {
                        if is_known && !worked {
                            moves.started.push(who.clone());
                        }
                        now.works.insert(who);
                    }
                    AgentState::Done if worked => moves.ended.push(who),
                    _ => {}
                }
            }
            now.threads.insert(thread.clone());
        }
        *self = now;
        moves
    }
}

impl Moves {
    /// Sends the letters of the agents that show in `place`.
    pub fn send(self, place: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if motion::is_still(cx) || self.started.is_empty() && self.ended.is_empty() {
            return;
        }
        // The line of a new agent has its place once the page is drawn.
        window.defer(cx, move |window, cx| {
            self.ended.iter().for_each(|who| post(who, false, place, window, cx));
            self.started.iter().for_each(|who| post(who, true, place, window, cx));
        });
    }
}

/// The name of the place of Claude for the letters of its agents.
pub fn lead_face(thread: &ThreadId) -> SharedString {
    face_of(&format!("lead-{thread}"))
}

/// A task for the agent, or its result.
fn post(who: &Who, starts: bool, place: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let Some(call) = &who.call else { return };
    let agent = spot_of(face_of(&format!("agent-{call}")), window, cx).filter(|face| place.contains(&face.center()));
    let (Some(agent), Some(lead)) = (agent, spot_of(lead_face(&who.thread), window, cx)) else { return };
    let c = *cx.colors();
    let (from, to, color) = if starts { (lead, agent, c.text_soft) } else { (agent, lead, c.claude) };
    letter(from, to, color, window, cx);
}
