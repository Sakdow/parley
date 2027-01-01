//! Runs the effects of the decisions. An effect that fails tells the state or the windows, and never both in silence.

use crate::{
    Shared, brain::Job, checkpoints, delivery, files, forge, images, notify, repos, rewind, rules, sessions, tracker,
    works,
};
use core_logic::{AgentFact, Effect, Fact};
use protocol::*;
use std::time::Duration;

pub async fn run(engine: Shared, job: Job) {
    let Job { effect, stored, again } = job;
    let thread = thread_of(&effect);
    let part = kind(&effect);
    if let Err(refusal) = execute(&engine, effect, again).await {
        if from_outside(&engine, thread.as_ref(), &refusal) {
            tracing::warn!(code = "effect.failed", part, error = %refusal, "An effect failed");
        } else {
            tracing::error!(code = "effect.failed", part, error = %refusal, "An effect failed");
        }
        engine.trouble(thread, refusal);
    }
    if let Some(stored) = stored {
        engine.brain.effect_done(stored);
    }
}

#[expect(clippy::too_many_lines, reason = "one arm for each effect")]
#[tracing::instrument(name = "effect", skip_all, fields(kind = kind(&effect), again))]
async fn execute(engine: &Shared, effect: Effect, again: bool) -> Result<(), Refusal> {
    match effect {
        Effect::Prompt { thread, turn } => {
            let sent = match engine.thread(&thread).and_then(|thread| engine.repos.has_folders(&thread)) {
                Ok(()) => engine.sessions.prompt(engine, &thread, &turn).await,
                refused => refused,
            };
            if let Err(refusal) = sent {
                prompt_failed(engine, &thread, &turn, &refusal).await;
            }
            Ok(())
        }
        Effect::Interrupt { thread } => engine.sessions.interrupt(engine, &thread).await,
        Effect::StopAgents { thread, agent } => engine.sessions.stop_agents(&thread, agent.as_deref()).await,
        Effect::AnswerPermission { thread, call, allow, rule, message } => {
            engine.sessions.answer(engine, &thread, &call, allow, rule, message)
        }
        Effect::AnswerTool { call, reply } => {
            engine.calls.answer(engine, call, reply);
            Ok(())
        }
        Effect::SetMode { thread, mode } => engine.sessions.set_mode(&thread, mode).await,
        Effect::SetModel { thread, model } => engine.sessions.set_model(&thread, model.as_deref()).await,
        Effect::Remote { thread, on } => engine.sessions.remote(engine, &thread, on).await,
        Effect::NameRemote { thread } => {
            engine.sessions.name_remote(engine, &thread).await;
            Ok(())
        }
        Effect::Reconfigure { thread } => {
            engine.sessions.reconfigure(&thread);
            Ok(())
        }
        Effect::CloseSession { thread } => {
            engine.sessions.forget(engine, &thread).await;
            if let Ok(thread) = engine.thread(&thread) {
                repos::leave_worktrees(engine, &thread).await;
            }
            Ok(())
        }
        Effect::Worktree { thread, repo } => {
            repos::give_folder(engine, &thread, &repo).await;
            Ok(())
        }
        Effect::BringBack { thread } => repos::bring_back(engine, &thread).await,
        // The folder can be gone since an archive or since the user removed it, and the message needs it.
        Effect::Checkpoint { thread, turn } => {
            repos::bring_back(engine, &thread).await?;
            checkpoints::save(engine, &thread, &turn).await
        }
        Effect::Measure { turn, .. } => checkpoints::measure(engine, &turn).await,
        Effect::Restore { checkpoint, .. } => checkpoints::restore(engine, &checkpoint).await,
        Effect::RevertBlock { checkpoint, paths, block, .. } => {
            checkpoints::revert_block(engine, &checkpoint, paths, block).await
        }
        Effect::Rewind { thread, turn, end, files, text } => {
            rewind::rewind(engine, thread, (turn, end), files, text).await
        }
        Effect::Branch { id, thread, turn } => rewind::branch(engine, id, thread, turn).await,
        Effect::Summarize { thread } => {
            let summary = engine.sessions.summarize(engine, &thread).await?;
            engine.brain.told(Fact::Summarized { thread, summary }).await
        }
        Effect::OpenRepo { workspace, path } => repos::open(engine, workspace, path).await,
        Effect::MoveRepo { repo, path } => repos::move_to(engine, &repo, path).await,
        Effect::KeepImage { workspace, slot, source } => images::keep(engine, workspace, slot, source).await,
        Effect::SweepImages => images::sweep(engine).await,
        Effect::PollPulls => {
            engine.forge.wake();
            Ok(())
        }
        Effect::FindPull { url } => {
            let found = forge::find(engine, &url).await;
            if let Err(refusal) = &found {
                tracing::info!(%refusal, "a pasted link gave no pull request");
            }
            engine.live(Live::LinkRead { url, found });
            Ok(())
        }
        Effect::FetchPull { pull } => forge::fetch(engine, &pull).await,
        Effect::DropCopy { pull } => forge::drop_copy(engine, &pull).await,
        Effect::Hold { pull, at } => {
            let wait = u64::try_from(at.0 - Timestamp::now().0).unwrap_or(0);
            tokio::time::sleep(Duration::from_millis(wait)).await;
            engine.brain.told(Fact::HoldElapsed { pull }).await
        }
        Effect::HoldEnd { pull, at } => {
            let wait = u64::try_from(at.0 - Timestamp::now().0).unwrap_or(0);
            tokio::time::sleep(Duration::from_millis(wait)).await;
            engine.brain.told(Fact::EndElapsed { pull }).await
        }
        Effect::EndPull { pull, how } => forge::end(engine, &pull, how).await,
        Effect::AskReviewer { pull, login } => forge::ask_reviewer(engine, &pull, &login).await,
        Effect::HoldAnswer { decision, at } => {
            let wait = u64::try_from(at.0 - Timestamp::now().0).unwrap_or(0);
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let held = engine.state().decisions.get(&decision).cloned();
            let Some(text) = held.map(|held| crate::prompt::answer_changed(engine, &held)).transpose()?.flatten()
            else {
                return Ok(());
            };
            engine.brain.told(Fact::AnswerHeld { decision, text }).await
        }
        Effect::SendReview { pull, messages } => {
            if let Err(refusal) = forge::send(engine, &pull, &messages, again).await {
                let reason = refusal.detail;
                engine.brain.told(Fact::SendFailed { pull, messages, reason }).await?;
            }
            Ok(())
        }
        Effect::TakeBack { pull, remote } => forge::take_back(engine, &pull, remote).await,
        Effect::AnswerTalk { pull, place, text } => {
            let result = forge::answer(engine, &pull, place.as_ref(), &text).await;
            engine.live(Live::Answered { pull, place, result });
            Ok(())
        }
        Effect::Shorten { message } => {
            let written = engine.state().messages.get(&message).cloned();
            let written = written.ok_or_else(|| crate::not_found("this message does not exist"))?;
            let slug = engine.pull(&written.pull)?.slug;
            let request = engine.write(&prompts::SHORTEN, Some(&slug), &review::prompt::shorten(&written))?;
            let text = sessions::ask(engine, &request).await?;
            engine.brain.told(Fact::Shortened { message, text }).await
        }
        Effect::StoreToken { token } => forge::store_token(engine, &token).await,
        Effect::PollTickets => {
            engine.tracker.wake();
            Ok(())
        }
        Effect::FindTicket { text } => {
            let found = tracker::find(engine, &text).await;
            if let Err(refusal) = &found {
                tracing::info!(%refusal, "a pasted text gave no ticket");
            }
            engine.live(Live::TicketFound { text, found });
            Ok(())
        }
        Effect::EditTicket { ticket, edit, before } => tracker::edit(engine, ticket, edit, before).await,
        Effect::HoldComment { ticket, at } => {
            let wait = u64::try_from(at.0 - Timestamp::now().0).unwrap_or(0);
            tokio::time::sleep(Duration::from_millis(wait)).await;
            engine.brain.told(Fact::CommentDue { ticket }).await
        }
        Effect::SendComment { ticket, text } => tracker::comment(engine, ticket, &text).await,
        Effect::StoreTrackerToken { token } => tracker::store_token(engine, &token).await,
        Effect::WriteRule { rule, text } => rules::write(engine, rule, text).await,
        Effect::FixStale { line, text } => rules::fix(engine, line, text).await,
        Effect::Resolve { repo, path, side } => files::resolve(engine, &repo, path, side).await,
        Effect::Deliver { delivery, plan } => {
            delivery::run(engine, delivery, plan).await;
            Ok(())
        }
        Effect::Ship { work, .. } => works::ship(engine, &work).await,
        Effect::Show { thread, target } => {
            engine.live(Live::Show { thread, target });
            Ok(())
        }
        Effect::Notify { decision } => {
            notify::decision(engine, &decision).await;
            Ok(())
        }
        Effect::NotifyEnd { turn } => {
            notify::turn_ended(engine, &turn);
            Ok(())
        }
        Effect::NotifyTodos { todos } => {
            notify::todos(engine, &todos);
            Ok(())
        }
    }
}

/// A turn whose message did not leave ends, so the thread does not stay at work.
pub async fn prompt_failed(engine: &Shared, thread: &ThreadId, turn: &TurnId, refusal: &Refusal) {
    let part = refusal.code.name();
    if from_outside(engine, Some(thread), refusal) {
        tracing::warn!(code = "session.not_sent", part, error = %refusal, "A message did not leave");
    } else {
        tracing::error!(code = "session.not_sent", part, error = %refusal, "A message did not leave");
    }
    // The user stopped the message or took it back while the app prepared it.
    if !engine.state().turns.get(turn).is_some_and(|turn| turn.state.is_open()) {
        return;
    }
    let running = engine.running_turn(thread).is_some_and(|running| &running.id == turn);
    let fact = AgentFact::NotSent { turn: turn.clone(), refusal: refusal.clone() };
    let _ = engine.brain.told(Fact::Agent { thread: thread.clone(), fact }).await;
    if !running {
        engine.trouble(Some(thread.clone()), refusal.clone());
    }
}

/// The computer of the user is the cause, not the app: a folder that moved, no Claude Code, no network or a setting to
/// fill. The app shows what to do, so the failure is a warning and not an error of the app.
fn from_outside(engine: &Shared, thread: Option<&ThreadId>, refusal: &Refusal) -> bool {
    match refusal.code {
        RefusalCode::Offline | RefusalCode::ClaudeMissing | RefusalCode::NotConfigured => true,
        RefusalCode::NotFound => thread.and_then(|thread| engine.thread(thread).ok()).is_some_and(|thread| {
            let folders = engine.folders(&thread);
            thread.cwd.iter().chain(folders.iter().map(|(_, folder)| folder)).any(|folder| !folder.is_dir())
        }),
        _ => false,
    }
}

fn thread_of(effect: &Effect) -> Option<ThreadId> {
    match effect {
        Effect::Interrupt { thread }
        | Effect::StopAgents { thread, .. }
        | Effect::AnswerPermission { thread, .. }
        | Effect::SetMode { thread, .. }
        | Effect::SetModel { thread, .. }
        | Effect::Remote { thread, .. }
        | Effect::NameRemote { thread }
        | Effect::BringBack { thread }
        | Effect::Worktree { thread, .. }
        | Effect::Checkpoint { thread, .. }
        | Effect::RevertBlock { thread, .. }
        | Effect::Rewind { thread, .. }
        | Effect::Branch { thread, .. }
        | Effect::Ship { thread, .. }
        | Effect::Summarize { thread } => Some(thread.clone()),
        _ => None,
    }
}

fn kind(effect: &Effect) -> &'static str {
    match effect {
        Effect::Prompt { .. } => "prompt",
        Effect::Interrupt { .. } => "interrupt",
        Effect::StopAgents { .. } => "stop_agents",
        Effect::AnswerPermission { .. } => "answer_permission",
        Effect::AnswerTool { .. } => "answer_tool",
        Effect::SetMode { .. } => "set_mode",
        Effect::SetModel { .. } => "set_model",
        Effect::Remote { .. } => "remote",
        Effect::NameRemote { .. } => "name_remote",
        Effect::Reconfigure { .. } => "reconfigure",
        Effect::CloseSession { .. } => "close_session",
        Effect::BringBack { .. } => "bring_back",
        Effect::Worktree { .. } => "worktree",
        Effect::Checkpoint { .. } => "checkpoint",
        Effect::Measure { .. } => "measure",
        Effect::Restore { .. } => "restore",
        Effect::RevertBlock { .. } => "revert_block",
        Effect::Rewind { .. } => "rewind",
        Effect::Branch { .. } => "branch",
        Effect::Summarize { .. } => "summarize",
        Effect::OpenRepo { .. } => "open_repo",
        Effect::MoveRepo { .. } => "move_repo",
        Effect::KeepImage { .. } => "keep_image",
        Effect::SweepImages => "sweep_images",
        Effect::PollPulls => "poll_pulls",
        Effect::FindPull { .. } => "find_pull",
        Effect::FetchPull { .. } => "fetch_pull",
        Effect::DropCopy { .. } => "drop_copy",
        Effect::Hold { .. } => "hold",
        Effect::HoldEnd { .. } => "hold_end",
        Effect::EndPull { .. } => "end_pull",
        Effect::AskReviewer { .. } => "ask_reviewer",
        Effect::HoldAnswer { .. } => "hold_answer",
        Effect::SendReview { .. } => "send_review",
        Effect::TakeBack { .. } => "take_back",
        Effect::AnswerTalk { .. } => "answer_talk",
        Effect::Shorten { .. } => "shorten",
        Effect::StoreToken { .. } => "store_token",
        Effect::PollTickets => "poll_tickets",
        Effect::FindTicket { .. } => "find_ticket",
        Effect::EditTicket { .. } => "edit_ticket",
        Effect::HoldComment { .. } => "hold_comment",
        Effect::SendComment { .. } => "send_comment",
        Effect::StoreTrackerToken { .. } => "store_tracker_token",
        Effect::WriteRule { .. } => "write_rule",
        Effect::FixStale { .. } => "fix_stale",
        Effect::Resolve { .. } => "resolve",
        Effect::Deliver { .. } => "deliver",
        Effect::Ship { .. } => "ship",
        Effect::Show { .. } => "show",
        Effect::Notify { .. } => "notify",
        Effect::NotifyEnd { .. } => "notify_end",
        Effect::NotifyTodos { .. } => "notify_todos",
    }
}
