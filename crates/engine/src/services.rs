//! The commands that change files or programs and not the state.

use crate::{Shared, code, config, entries, files, prompt, releases, sessions, setup};
use protocol::{Command, Outgoing, Refusal, RefusalCode, SendWhen};

pub fn takes(command: &Command) -> bool {
    matches!(
        command,
        Command::WriteFile { .. }
            | Command::EditFile { .. }
            | Command::ApplyEdits { .. }
            | Command::CreateFolder { .. }
            | Command::MoveEntry { .. }
            | Command::RemoveEntry { .. }
            | Command::SavePrompt { .. }
            | Command::ResetPrompt { .. }
            | Command::CheckClaude
            | Command::CheckSetup
            | Command::CheckUpdate
            | Command::SetIdentity { .. }
            | Command::RunTest { .. }
            | Command::Debug { .. }
            | Command::InstallLanguage { .. }
            | Command::FixChecks { .. }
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
        Command::SavePrompt { key, repo, text } => config::save_prompt(engine, &key, repo.as_deref(), &text),
        Command::ResetPrompt { key, repo } => config::reset_prompt(engine, &key, repo.as_deref()),
        Command::CheckClaude => {
            sessions::check(engine).await;
            setup::check(engine).await;
            Ok(())
        }
        Command::CheckSetup => {
            setup::check(engine).await;
            Ok(())
        }
        Command::CheckUpdate => releases::look_now(engine).await,
        Command::SetIdentity { name, email } => setup::set_identity(engine, name, email).await,
        Command::RunTest { repo, test } => code::run_test(engine, &repo, test),
        Command::Debug { repo, action } => code::debug(engine, &repo, action).await,
        Command::InstallLanguage { repo, language } => {
            let installed = code::install(engine, &repo, &language).await;
            setup::check(engine).await;
            installed
        }
        Command::FixChecks { thread, turn, pull } => {
            let text = prompt::checks_text(engine, &pull)?;
            let when = SendWhen::default();
            engine.brain.commanded(Command::Send(Outgoing { thread, turn, text, attachments: Vec::new(), when })).await
        }
        _ => Err(Refusal::new(RefusalCode::Invalid, "no service takes this command")),
    }
}
