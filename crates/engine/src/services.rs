//! The commands that change files or programs and not the state.

use crate::{
    Shared, code, config, copies, entries, files,
    forge::{self, Asked},
    login, prompt, releases, sessions, setup,
};
use protocol::{CheckState, Command, Outgoing, PullId, Refusal, RefusalCode, SendWhen, ThreadId, TurnId, WorkspaceId};

pub fn takes(command: &Command) -> bool {
    matches!(
        command,
        Command::WriteFile { .. }
            | Command::EditFile { .. }
            | Command::ApplyEdits { .. }
            | Command::CreateFolder { .. }
            | Command::MoveEntry { .. }
            | Command::RemoveEntry { .. }
            | Command::RestoreEntry { .. }
            | Command::SavePrompt { .. }
            | Command::ResetPrompt { .. }
            | Command::CheckClaude
            | Command::SignIn
            | Command::CancelSignIn
            | Command::CheckSetup
            | Command::CheckUpdate
            | Command::InstallUpdate
            | Command::SetIdentity { .. }
            | Command::RunTest { .. }
            | Command::Debug { .. }
            | Command::InstallLanguage { .. }
            | Command::FixChecks { .. }
            | Command::AddressPull { .. }
            | Command::AddCopy { .. }
            | Command::RemoveCopy { .. }
            | Command::UpdateCopy { .. }
    )
}

#[tracing::instrument(name = "service", skip_all)]
pub async fn run(engine: &Shared, command: Command) -> Result<(), Refusal> {
    match command {
        Command::WriteFile { repo, path, text, base } => files::write(engine, &repo, path, text, base).await,
        Command::EditFile { repo, path, text } => code::edit(engine, &repo, path, text).await,
        Command::ApplyEdits { repo, edits } => files::apply(engine, &repo, edits).await,
        Command::CreateFolder { repo, path } => entries::create_folder(engine, &repo, path).await,
        Command::MoveEntry { repo, from, to } => entries::rename(engine, &repo, from, to).await,
        Command::RemoveEntry { repo, path } => entries::remove(engine, &repo, path).await,
        Command::RestoreEntry { repo, path } => entries::restore(engine, &repo, path).await,
        Command::SavePrompt { key, repo, text } => config::save_prompt(engine, &key, repo.as_deref(), &text),
        Command::ResetPrompt { key, repo } => config::reset_prompt(engine, &key, repo.as_deref()),
        Command::CheckClaude => {
            sessions::check(engine).await;
            setup::check(engine).await;
            Ok(())
        }
        Command::SignIn => login::sign_in(engine),
        Command::CancelSignIn => {
            login::cancel(engine);
            Ok(())
        }
        Command::CheckSetup => {
            setup::check(engine).await;
            Ok(())
        }
        Command::CheckUpdate => releases::look_now(engine, false).await,
        Command::InstallUpdate => releases::look_now(engine, true).await,
        Command::SetIdentity { name, email } => setup::set_identity(engine, name, email).await,
        Command::RunTest { repo, test } => code::run_test(engine, &repo, test),
        Command::Debug { repo, action } => code::debug(engine, &repo, action).await,
        Command::InstallLanguage { repo, language } => {
            let installed = code::install(engine, &repo, &language).await;
            setup::check(engine).await;
            installed
        }
        Command::AddCopy { repo, branch } => copies::add(engine, &repo, branch).await,
        Command::RemoveCopy { copy, lose } => copies::remove(engine, &copy, lose).await,
        Command::UpdateCopy { copy } => copies::update(engine, &copy).await,
        Command::FixChecks { thread, turn, pull } => {
            let what = (pull.clone(), Asked::Checks);
            let send = async {
                let text = prompt::checks_text(engine, &thread, &pull).await?;
                let known = engine.pull(&pull)?;
                let checks = known.checks.into_iter().flat_map(|checks| checks.all);
                let failed = checks.filter(|check| check.state == CheckState::Failure).map(|check| check.name);
                let work = format!("{} {:?}", known.head.sha, failed.collect::<Vec<_>>());
                send_once(engine, &what, work, new_text(&thread, turn, text)).await
            };
            engine.forge.once(&what, send).await
        }
        Command::AddressPull { pull, workspace, turn } => {
            let what = (pull, Asked::Remarks);
            engine.forge.once(&what, address(engine, &what, workspace, turn)).await
        }
        _ => Err(Refusal::new(RefusalCode::Invalid, "no service takes this command")),
    }
}

async fn address(engine: &Shared, what: &(PullId, Asked), workspace: WorkspaceId, turn: TurnId) -> Result<(), Refusal> {
    let pull = &what.0;
    forge::refresh(engine, pull).await?;
    let known = engine.pull(pull)?;
    let discussion = forge::discussion(engine, &known).await?;
    // A text of the user with an error opens no thread.
    let work = forge::treat(engine, None, &known, &discussion, true).await?;
    // A conversation that takes the pull request now reads its place with the note about it.
    let place = match &known.review.joined {
        Some(thread) => prompt::settled_place(engine, thread, &known).await?,
        None => String::new(),
    };
    engine.brain.commanded(Command::TreatPull { pull: pull.clone(), workspace }).await?;
    let thread = engine.pull(pull)?.review.joined;
    let thread = thread.ok_or_else(|| Refusal::new(RefusalCode::NotFound, "the work thread did not open"))?;
    let text = forge::treat(engine, Some(&thread), &known, &discussion, true).await?;
    send_once(engine, what, work, new_text(&thread, turn, format!("{place}\n\n{text}").trim().into())).await
}

fn new_text(thread: &ThreadId, turn: TurnId, text: String) -> Outgoing {
    Outgoing { thread: thread.clone(), turn, text, attachments: Vec::new(), when: SendWhen::default() }
}

/// Does nothing while Claude is on the same work. `work` has no word about the folder, which Claude changes.
async fn send_once(engine: &Shared, what: &(PullId, Asked), work: String, message: Outgoing) -> Result<(), Refusal> {
    let turn = engine.forge.given(what, &work);
    if turn.is_some_and(|turn| engine.state().turns.get(&turn).is_some_and(|turn| turn.state.is_open())) {
        return Ok(());
    }
    let turn = message.turn.clone();
    engine.brain.commanded(Command::Send(message)).await?;
    engine.forge.give(what.clone(), turn, work);
    Ok(())
}
