//! One queue for each thread, for each pull request, for each ticket and for the rest. The effects of a lane run in order. An urgent
//! effect passes, so a long checkpoint never delays a stop.

use crate::{Shared, brain::Job, effects};
use core_logic::Effect;
use protocol::{PullId, ThreadId, TicketId};
use std::collections::HashMap;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Lane {
    Thread(ThreadId),
    Pull(PullId),
    Ticket(TicketId),
    Engine,
}

impl Lane {
    fn of(effect: &Effect) -> Self {
        match effect {
            Effect::Prompt { thread, .. }
            | Effect::Interrupt { thread }
            | Effect::StopAgents { thread, .. }
            | Effect::AnswerPermission { thread, .. }
            | Effect::SetMode { thread, .. }
            | Effect::SetModel { thread, .. }
            | Effect::Remote { thread, .. }
            | Effect::NameRemote { thread }
            | Effect::Reconfigure { thread }
            | Effect::CloseSession { thread }
            | Effect::BringBack { thread }
            | Effect::Worktree { thread, .. }
            | Effect::Checkpoint { thread, .. }
            | Effect::Measure { thread, .. }
            | Effect::Restore { thread, .. }
            | Effect::RevertBlock { thread, .. }
            | Effect::Summarize { thread }
            | Effect::Rewind { thread, .. }
            | Effect::Ship { thread, .. }
            | Effect::Show { thread, .. } => Self::Thread(thread.clone()),
            Effect::Deliver { plan, .. } => Self::Thread(plan.thread.clone()),
            Effect::FetchPull { pull, .. }
            | Effect::DropCopy { pull }
            | Effect::Hold { pull, .. }
            | Effect::HoldEnd { pull, .. }
            | Effect::EndPull { pull, .. }
            | Effect::AskReviewer { pull, .. }
            | Effect::SendReview { pull, .. }
            | Effect::TakeBack { pull, .. }
            | Effect::AnswerTalk { pull, .. } => Self::Pull(pull.clone()),
            Effect::EditTicket { ticket, .. } | Effect::SendComment { ticket, .. } => Self::Ticket(ticket.clone()),
            _ => Self::Engine,
        }
    }
}

/// A slow effect whose place in the order has no importance. In a lane, it would stop the ones that follow it.
fn is_alone(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Hold { .. }
            | Effect::HoldEnd { .. }
            | Effect::HoldAnswer { .. }
            | Effect::Shorten { .. }
            | Effect::OpenRepo { .. }
            | Effect::MoveRepo { .. }
            | Effect::KeepImage { .. }
            | Effect::SweepImages
            | Effect::FindPull { .. }
            | Effect::PollPulls
            | Effect::HoldComment { .. }
            | Effect::FindTicket { .. }
            | Effect::PollTickets
    )
}

/// Distributes the jobs until the brain is gone.
pub async fn run(engine: Shared, mut jobs: UnboundedReceiver<Job>) {
    let mut lanes: HashMap<Lane, UnboundedSender<Job>> = HashMap::new();
    while let Some(job) = jobs.recv().await {
        if job.effect.is_urgent() || is_alone(&job.effect) {
            tokio::spawn(effects::run(engine.clone(), job));
            continue;
        }
        let lane = Lane::of(&job.effect);
        let sender = lanes.entry(lane).or_insert_with(|| {
            let (sender, mut queue) = unbounded_channel::<Job>();
            let engine = engine.clone();
            tokio::spawn(async move {
                while let Some(job) = queue.recv().await {
                    effects::run(engine.clone(), job).await;
                }
            });
            sender
        });
        let _ = sender.send(job);
    }
}
