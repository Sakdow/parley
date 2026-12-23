//! A window that opens the next window of the app stays until the next one is on the screen. With no window of the app
//! in between, the dock of the desktop can lose the icon of the app until another app opens or closes.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{self, Command},
};

/// The process of the window that waits for this one.
pub(crate) const OPENER_VARIABLE: &str = "APP_OPENER";

/// The mark of a window that waits for the next one. The next window removes it when it draws its first image. The mark
/// goes with this value in any case.
pub struct Opening {
    id: u32,
    path: PathBuf,
}

impl Opening {
    pub fn new(state: &Path) -> io::Result<Self> {
        let id = process::id();
        let path = mark(state, id);
        fs::write(&path, "")?;
        Ok(Self { id, path })
    }

    /// The window that `command` starts removes the mark.
    pub fn tell(&self, command: &mut Command) {
        command.env(OPENER_VARIABLE, self.id.to_string());
    }

    /// The next window drew its first image.
    pub fn done(&self) -> bool {
        !self.path.exists()
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// This window drew its first image, so the window that opened it can go.
pub fn tell_opener(state: &Path) {
    if let Some(opener) = env::var(OPENER_VARIABLE).ok().and_then(|id| id.parse().ok()) {
        shown(state, opener);
    }
}

fn shown(state: &Path, opener: u32) {
    if let Err(error) = fs::remove_file(mark(state, opener))
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "the window that opened this one stays until its wait ends");
    }
}

fn mark(state: &Path, id: u32) -> PathBuf {
    state.join(format!("opening-{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_image_of_the_next_window_ends_the_wait() {
        let state = tempfile::tempdir().unwrap();
        let opening = Opening::new(state.path()).unwrap();
        let mut command = Command::new("window");
        opening.tell(&mut command);
        let told = command.get_envs().find(|(name, _)| *name == OPENER_VARIABLE).and_then(|(_, id)| id);
        assert_eq!(told.and_then(|id| id.to_str()), Some(process::id().to_string().as_str()));
        assert!(!opening.done());
        shown(state.path(), process::id() + 1);
        assert!(!opening.done(), "only the mark of the opener goes");
        shown(state.path(), process::id());
        assert!(opening.done());
    }

    #[test]
    fn the_mark_goes_with_the_window_that_waits() {
        let state = tempfile::tempdir().unwrap();
        drop(Opening::new(state.path()).unwrap());
        assert_eq!(fs::read_dir(state.path()).unwrap().count(), 0);
        shown(state.path(), process::id());
    }
}
