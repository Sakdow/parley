//! The commands that change files or programs and not the state.

use crate::{Shared, code, config, entries, files, sessions};
use protocol::{Command, Refusal, RefusalCode};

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
            | Command::RunTest { .. }
            | Command::Debug { .. }
            | Command::InstallLanguage { .. }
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
            Ok(())
        }
        Command::RunTest { repo, test } => code::run_test(engine, &repo, test),
        Command::Debug { repo, action } => code::debug(engine, &repo, action).await,
        Command::InstallLanguage { repo, language } => code::install(engine, &repo, &language).await,
        _ => Err(Refusal::new(RefusalCode::Invalid, "no service takes this command")),
    }
}
