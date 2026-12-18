//! Keeps the token of the forge in the keyring of the system, or in a private file if no keyring answers.
//!
//! The calls block, and the keyring can ask the user to unlock it. Run them on a thread that can wait.

use anyhow::{Context, Result, bail};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

/// A secret that does not show in a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn new(text: &str) -> Self {
        Self(text.trim().to_string())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(hidden)")
    }
}

/// Where the token is. The settings tell the user when it is in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Keyring,
    File,
}

#[derive(Debug, Clone)]
pub struct TokenStore {
    /// `None` uses the file only.
    service: Option<String>,
    /// Another name of the service in the keyring. A read moves its token to `service`.
    other: Option<String>,
    folder: PathBuf,
}

impl TokenStore {
    /// `service` is the name that the user sees in the keyring. `folder` holds the file if no keyring answers.
    pub fn new(service: impl Into<String>, folder: impl Into<PathBuf>) -> Self {
        Self { service: Some(service.into()), other: None, folder: folder.into() }
    }

    /// The keyring can keep a token under this other name of the service. The first read moves it.
    pub fn with_other(mut self, other: impl Into<String>) -> Self {
        self.other = Some(other.into());
        self
    }

    /// Never asks the keyring. For the tests and the demonstrations.
    pub fn file_only(folder: impl Into<PathBuf>) -> Self {
        Self { service: None, other: None, folder: folder.into() }
    }

    /// `account` is the address of the forge.
    #[tracing::instrument(skip_all)]
    pub fn read(&self, account: &str) -> Result<Option<(Token, Place)>> {
        match self.entry(account)?.map(|e| e.get_password()) {
            Some(Ok(text)) => return Ok(Some((Token::new(&text), Place::Keyring))),
            Some(Err(error)) if !is_absent(&error) => return Err(explained(error)),
            _ => {}
        }
        if let Some(token) = self.take_other(account) {
            return Ok(Some((token, Place::Keyring)));
        }
        let path = self.path(account);
        match fs::read_to_string(&path) {
            Ok(text) => {
                let token = Token::new(&text);
                Ok((!token.is_empty()).then_some((token, Place::File)))
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context("The file of the token is not readable. Enter the token again."),
        }
    }

    #[tracing::instrument(skip_all)]
    pub fn write(&self, account: &str, token: &Token) -> Result<Place> {
        if token.is_empty() {
            bail!("The token is empty. Copy it from the forge.");
        }
        match self.entry(account)?.map(|e| e.set_password(token.expose())) {
            Some(Ok(())) => {
                remove(&self.path(account))?;
                return Ok(Place::Keyring);
            }
            Some(Err(error)) if !is_absent(&error) => return Err(explained(error)),
            _ => {}
        }
        self.write_file(&self.path(account), token).context("The token is not saved. Check the folder of the app.")?;
        Ok(Place::File)
    }

    /// Removes the token from both places.
    #[tracing::instrument(skip_all)]
    pub fn delete(&self, account: &str) -> Result<()> {
        remove(&self.path(account))?;
        match self.entry(account)?.map(|e| e.delete_credential()) {
            Some(Err(error)) if !is_absent(&error) => Err(explained(error)),
            _ => Ok(()),
        }
    }

    /// Moves the token from the other name of the service to `service`, and gives it. A failure leaves it where it is.
    fn take_other(&self, account: &str) -> Option<Token> {
        let (Some(service), Some(other)) = (&self.service, &self.other) else { return None };
        let old = keyring::Entry::new(other, &key(account)).ok()?;
        let text = old.get_password().ok()?;
        let moved = keyring::Entry::new(service, &key(account)).and_then(|entry| entry.set_password(&text));
        match moved.and_then(|()| old.delete_credential()) {
            Ok(()) => tracing::info!("the token moved to the new name of the service"),
            Err(error) => tracing::warn!(%error, "the token stays under the other name of the service"),
        }
        Some(Token::new(&text))
    }

    /// `None` if the file is the only place, because no keyring runs on this computer.
    fn entry(&self, account: &str) -> Result<Option<keyring::Entry>> {
        let Some(service) = &self.service else { return Ok(None) };
        match keyring::Entry::new(service, &key(account)) {
            Ok(entry) => Ok(Some(entry)),
            Err(error) if is_absent(&error) => {
                tracing::warn!("no keyring answers, the token is in a file");
                Ok(None)
            }
            Err(error) => Err(explained(error)),
        }
    }

    fn path(&self, account: &str) -> PathBuf {
        let name: String = key(account).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        self.folder.join(format!("token-{name}"))
    }

    /// The file has its final rights before it has the secret, and it replaces the old one in one step.
    fn write_file(&self, path: &Path, token: &Token) -> Result<()> {
        fs::create_dir_all(&self.folder)?;
        let draft = path.with_extension("new");
        remove(&draft)?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&draft)?;
        file.write_all(token.expose().as_bytes())?;
        file.sync_all()?;
        fs::rename(&draft, path)?;
        Ok(())
    }
}

/// The same forge has one token, with or without a slash at the end of its address.
fn key(account: &str) -> String {
    account.trim().trim_end_matches('/').to_lowercase()
}

/// No keyring runs, or it has no such token. A locked keyring is a different case: the token must not go to a file then.
fn is_absent(error: &keyring::Error) -> bool {
    matches!(error, keyring::Error::NoEntry | keyring::Error::NoDefaultStore | keyring::Error::PlatformFailure(_))
}

fn explained(error: keyring::Error) -> anyhow::Error {
    match error {
        keyring::Error::NoStorageAccess(_) => anyhow::anyhow!("The keyring is locked. Unlock it, then try again."),
        error => anyhow::Error::msg(format!("The keyring refused the request: {error}")),
    }
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).context("The old file of the token is not deleted. Check the folder of the app.")
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORGE: &str = "https://forge.test";

    #[test]
    fn a_token_is_written_read_and_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let store = TokenStore::file_only(folder.path().join("state"));
        assert_eq!(store.read(FORGE).unwrap(), None);
        for text in ["first", " second\n"] {
            assert_eq!(store.write(FORGE, &Token::new(text)).unwrap(), Place::File);
        }
        assert_eq!(store.read("https://FORGE.test/").unwrap(), Some((Token::new("second"), Place::File)));
        assert_eq!(store.read("https://other.test").unwrap(), None);
        store.delete(FORGE).unwrap();
        store.delete(FORGE).unwrap();
        assert_eq!(store.read(FORGE).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let store = TokenStore::file_only(folder.path());
        store.write(FORGE, &Token::new("secret")).unwrap();
        let files: Vec<_> = fs::read_dir(folder.path()).unwrap().map(|f| f.unwrap()).collect();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn an_empty_token_is_refused_and_a_secret_stays_hidden() {
        let folder = tempfile::tempdir().unwrap();
        assert!(TokenStore::file_only(folder.path()).write(FORGE, &Token::new(" \n")).is_err());
        assert_eq!(format!("{:?}", Token::new("secret")), "Token(hidden)");
    }
}
