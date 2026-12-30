use std::{path::Path, process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

/// The user can need another device or a password.
const SIGN_IN_WAIT: Duration = Duration::from_mins(10);
/// Claude Code also takes a code from its input, and can write its reason after this text. The app gives no code: the
/// browser answers alone.
const PROMPT: &str = "Paste code here if prompted >";
/// What it always writes at its start.
const START: [&str; 3] = ["Opening browser", "If the browser", "https://"];

/// Claude Code opens the browser, waits for the user and keeps the login. If the caller drops this call, the program
/// stops. The error is a sentence.
#[tracing::instrument(skip_all)]
pub async fn sign_in(program: &Path, env: &[(String, String)]) -> Result<(), String> {
    let mut command = Command::new(program);
    command.args(["auth", "login"]).stdin(Stdio::null()).kill_on_drop(true);
    command.envs(env.iter().map(|(name, value)| (name, value)));
    let ended = timeout(SIGN_IN_WAIT, command.output()).await.map_err(|_| "Nobody signed in")?;
    let output = ended.map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let said = [output.stderr, output.stdout].map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    Err(last_words(&said).unwrap_or_else(|| "Claude Code ended without a login".into()))
}

/// The last line that says why.
fn last_words(said: &[String]) -> Option<String> {
    let lines = said.iter().flat_map(|text| text.lines().rev());
    let mut words = lines.map(|line| line.trim().trim_start_matches(PROMPT).trim());
    let is_why = |line: &&str| !line.is_empty() && !START.iter().any(|start| line.starts_with(start));
    words.find(is_why).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_not_what_the_program_says_at_its_start() {
        let out = "Opening browser to sign in\nIf the browser didn't open, visit:\nhttps://a.test/x\nPaste code here if prompted > ";
        let why = |out: &str, err: &str| last_words(&[err.to_owned(), out.to_owned()]);
        assert_eq!(why(out, ""), None);
        assert_eq!(why(out, "Login failed: denied\n\n").as_deref(), Some("Login failed: denied"));
        assert_eq!(why(&format!("{out}Login failed: denied\n"), "").as_deref(), Some("Login failed: denied"));
    }
}
