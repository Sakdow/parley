//! Each test runs its own program again with another environment, so it never reaches the keyring of the user.
#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
#![cfg(target_os = "linux")]

use review::token::{Place, Token, TokenStore};
use std::{path::Path, process::Command};

const INSIDE: &str = "REVIEW_TEST_FOLDER";
const FORGE: &str = "https://forge.test";

fn isolated(program: &str, home: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().env("PATH", std::env::var_os("PATH").unwrap_or_default()).env("HOME", home).env(INSIDE, home);
    for name in ["XDG_RUNTIME_DIR", "XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"] {
        command.env(name, home);
    }
    command
}

fn run(mut command: Command) {
    let output = command.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && text.contains("1 passed"), "{text}");
}

fn folder() -> Option<TokenStore> {
    std::env::var_os(INSIDE).map(|home| TokenStore::new("review-test", Path::new(&home).join("state")))
}

#[test]
fn without_a_keyring_the_token_goes_to_a_file() {
    if let Some(store) = folder() {
        assert_eq!(store.read(FORGE).unwrap(), None);
        assert_eq!(store.write(FORGE, &Token::new("secret")).unwrap(), Place::File);
        assert_eq!(store.read(FORGE).unwrap(), Some((Token::new("secret"), Place::File)));
        store.delete(FORGE).unwrap();
        assert_eq!(store.read(FORGE).unwrap(), None);
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let test = std::env::current_exe().unwrap();
    let mut command = isolated(test.to_str().unwrap(), home.path());
    command.env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}/no-bus", home.path().display()));
    command.args(["--exact", "without_a_keyring_the_token_goes_to_a_file"]);
    run(command);
}

#[test]
fn the_keyring_keeps_the_token() {
    if let Some(store) = folder() {
        let file = |name: &str| TokenStore::file_only(Path::new(&std::env::var(INSIDE).unwrap()).join(name));
        file("state").write(FORGE, &Token::new("old")).unwrap();
        assert_eq!(store.read(FORGE).unwrap(), Some((Token::new("old"), Place::File)));
        assert_eq!(store.write(FORGE, &Token::new("secret")).unwrap(), Place::Keyring);
        assert_eq!(store.read(FORGE).unwrap(), Some((Token::new("secret"), Place::Keyring)));
        assert_eq!(file("state").read(FORGE).unwrap(), None, "the file goes away when the keyring has the token");
        store.delete(FORGE).unwrap();
        assert_eq!(store.read(FORGE).unwrap(), None);
        let other = TokenStore::new("review-other", Path::new(&std::env::var(INSIDE).unwrap()).join("state"));
        other.write(FORGE, &Token::new("kept")).unwrap();
        let store = store.with_other("review-other");
        assert_eq!(store.read(FORGE).unwrap(), Some((Token::new("kept"), Place::Keyring)));
        assert_eq!(other.read(FORGE).unwrap(), None, "the token leaves the other name of the service");
        assert_eq!(store.read(FORGE).unwrap(), Some((Token::new("kept"), Place::Keyring)));
        store.delete(FORGE).unwrap();
        return;
    }
    let exists = |name: &str| Command::new("which").arg(name).output().is_ok_and(|o| o.status.success());
    if !exists("dbus-run-session") || !exists("gnome-keyring-daemon") {
        eprintln!("skipped: this test needs dbus-run-session and gnome-keyring-daemon");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let script = "printf test | gnome-keyring-daemon --foreground --unlock --components=secrets >/dev/null 2>&1 &\n\
                  keyring=$!\n\
                  for i in 1 2 3 4 5 6 7 8 9 10; do [ -e \"$HOME/keyrings/login.keyring\" ] && break; sleep 0.1; done\n\
                  \"$1\" --exact the_keyring_keeps_the_token\n\
                  code=$?\n\
                  kill $keyring\n\
                  exit $code";
    let mut command = isolated("dbus-run-session", home.path());
    command.args(["--", "sh", "-c", script, "sh"]).arg(std::env::current_exe().unwrap());
    run(command);
}
