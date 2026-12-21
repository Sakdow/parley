//! The place of an installed app. The installer and the updates of the engine keep this layout:
//!
//! ```text
//! <data>/<app>/versions/<version>/   the programs and the files of one version
//! <data>/<app>/current               a link to the version that the launcher opens
//! <data>/<app>/trial                 the new version and the version before it, until the new engine starts
//! <data>/<app>/trial-starts          the starts of its window that did not reach a first image
//! <data>/<app>/refused               a version that did not start, which the updates skip
//! <data>/<app>/went-back             the same version, until the user closes its message
//! ```

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const VERSIONS: &str = "versions";
const CURRENT: &str = "current";
const TRIAL: &str = "trial";
const STARTS: &str = "trial-starts";
const REFUSED: &str = "refused";
const WENT_BACK: &str = "went-back";
/// The programs of a version.
pub const PROGRAMS: [&str; 2] = ["window", "engine"];

/// A version that the launcher opens before its engine started one time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trial {
    pub version: String,
    /// The launcher opens it again if `version` does not start.
    pub previous: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    root: PathBuf,
}

impl Install {
    /// The installation of this program. `None` for a program out of an installation, such as a build for development.
    pub fn here() -> Option<Self> {
        Self::of(&std::env::current_exe().ok()?)
    }

    /// The installation that holds `program`.
    pub fn of(program: &Path) -> Option<Self> {
        let versions = program.parent()?.parent()?;
        let root = versions.parent()?;
        (versions.file_name()? == VERSIONS).then(|| Self::at(root.to_path_buf()))
    }

    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn versions(&self) -> PathBuf {
        self.root.join(VERSIONS)
    }

    pub fn version(&self, version: &str) -> PathBuf {
        self.versions().join(version)
    }

    /// The version that the next launch opens.
    pub fn current(&self) -> Option<String> {
        let target = fs::read_link(self.root.join(CURRENT)).ok()?;
        Some(target.file_name()?.to_string_lossy().into_owned())
    }

    /// The next launch opens `version`. The link changes in one step, so a launch never finds it missing.
    pub fn choose(&self, version: &str) -> io::Result<()> {
        let next = self.root.join(format!("{CURRENT}.next"));
        if let Err(error) = fs::remove_file(&next)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        link_to(&Path::new(VERSIONS).join(version), &next)?;
        fs::rename(&next, self.root.join(CURRENT))
    }

    /// The next launch opens `version`, on trial until its engine starts. If it does not start, `previous` opens again.
    pub fn try_out(&self, version: &str, previous: &str) -> io::Result<()> {
        remove(&self.root.join(STARTS))?;
        write(&self.root.join(TRIAL), &format!("{version}\n{previous}\n"))?;
        self.choose(version)
    }

    pub fn trial(&self) -> Option<Trial> {
        let text = fs::read_to_string(self.root.join(TRIAL)).ok()?;
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let (version, previous) = (lines.next()?, lines.next()?);
        Some(Trial { version: version.to_owned(), previous: previous.to_owned() })
    }

    /// The engine of `version` started, so the next launches keep this version.
    pub fn end_trial(&self, version: &str) -> io::Result<()> {
        match self.trial() {
            Some(trial) if trial.version == version => {
                remove(&self.root.join(TRIAL))?;
                remove(&self.root.join(STARTS))
            }
            _ => Ok(()),
        }
    }

    /// A window of `version` starts. If `version` is on trial, the result counts the starts of its window that did
    /// not reach a first image, this one too.
    pub fn count_start(&self, version: &str) -> io::Result<Option<u32>> {
        if self.trial().is_none_or(|trial| trial.version != version) {
            return Ok(None);
        }
        let starts = first_line(&self.root.join(STARTS)).and_then(|starts| starts.parse::<u32>().ok()).unwrap_or(0) + 1;
        write(&self.root.join(STARTS), &format!("{starts}\n"))?;
        Ok(Some(starts))
    }

    /// A window drew its first image. The file goes and never comes back, so a trial that ended at the same time
    /// stays ended.
    pub fn window_drew(&self) -> io::Result<()> {
        remove(&self.root.join(STARTS))
    }

    /// The version on trial did not start. The next launch opens the version before it, and the updates skip this one.
    pub fn go_back(&self, trial: &Trial) -> io::Result<()> {
        if !PROGRAMS.iter().all(|program| self.version(&trial.previous).join(program).is_file()) {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("the version {} is gone", trial.previous)));
        }
        write(&self.root.join(REFUSED), &format!("{}\n", trial.version))?;
        write(&self.root.join(WENT_BACK), &format!("{}\n", trial.version))?;
        self.choose(&trial.previous)?;
        remove(&self.root.join(TRIAL))?;
        remove(&self.root.join(STARTS))
    }

    /// A version that did not start on this computer.
    pub fn refused(&self) -> Option<String> {
        first_line(&self.root.join(REFUSED))
    }

    /// The version that did not start, if the user does not know it yet.
    pub fn went_back(&self) -> Option<String> {
        first_line(&self.root.join(WENT_BACK))
    }

    /// The user knows that the version did not start.
    pub fn told(&self) -> io::Result<()> {
        remove(&self.root.join(WENT_BACK))
    }

    /// The version that did not start, while it is newer than this program. The updates skip it.
    pub fn skipped(&self) -> Option<String> {
        self.refused().filter(|version| after_this(version))
    }

    /// The version that did not start, while it is newer than this program and the user did not close its message.
    pub fn undone(&self) -> Option<String> {
        self.went_back().filter(|version| after_this(version))
    }

    /// The updates take the version that did not start again. Its folder goes, so the next look downloads it again
    /// in case a file of it was damaged.
    pub fn try_again(&self) -> io::Result<()> {
        if let Some(version) = self.refused()
            && release_number(&version).is_some()
            && version != crate::BUILD
            && self.current().as_deref() != Some(version.as_str())
        {
            match fs::remove_dir_all(self.version(&version)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        remove(&self.root.join(REFUSED))
    }
}

fn after_this(version: &str) -> bool {
    release_number(version) > release_number(crate::BUILD)
}

/// The file changes in one step, so a reader never finds half of it.
fn write(path: &Path, text: &str) -> io::Result<()> {
    let next = path.with_extension("next");
    fs::write(&next, text)?;
    fs::rename(&next, path)
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

fn first_line(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    text.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_owned)
}

/// The numbers of a release, such as `2026.12.18.42`. A build for development has none, so it never updates itself.
pub fn release_number(build: &str) -> Option<Vec<u64>> {
    build.split('.').map(|part| part.parse().ok()).collect()
}

/// Only the CI gives a release number. Any other build is for development, with its own name, mark and desktop id.
pub fn dev_build() -> bool {
    release_number(crate::BUILD).is_none()
}

#[cfg(unix)]
fn link_to(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn link_to(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_program_in_a_version_folder_is_installed() {
        let root = Path::new("/home/you/.local/share/app");
        assert_eq!(Install::of(&root.join("versions/2026.12.18.4/engine")), Some(Install::at(root.into())));
        assert_eq!(Install::of(Path::new("/home/you/dev/app/target/release/engine")), None);
        assert_eq!(Install::of(Path::new("/engine")), None);
    }

    #[test]
    fn a_release_has_only_numbers() {
        assert_eq!(release_number("2026.12.18.42"), Some(vec![2026, 12, 18, 42]));
        assert_eq!(release_number("0.1.0-dev"), None);
        assert_eq!(release_number("0.1.0-8c1f0a2b3d"), None);
    }

    #[test]
    fn the_link_moves_to_the_chosen_version() {
        let root = tempfile::tempdir().unwrap();
        let install = Install::at(root.path().into());
        assert_eq!(install.current(), None);
        for version in ["2026.12.18.4", "2026.12.19.5"] {
            fs::create_dir_all(install.version(version)).unwrap();
            fs::write(install.version(version).join("engine"), version).unwrap();
            install.choose(version).unwrap();
            assert_eq!(install.current().as_deref(), Some(version));
            assert_eq!(fs::read_to_string(root.path().join("current/engine")).unwrap(), version);
        }
    }

    fn with_versions(versions: &[&str]) -> (tempfile::TempDir, Install) {
        let root = tempfile::tempdir().unwrap();
        let install = Install::at(root.path().into());
        for version in versions {
            fs::create_dir_all(install.version(version)).unwrap();
            for program in PROGRAMS {
                fs::write(install.version(version).join(program), version).unwrap();
            }
        }
        (root, install)
    }

    #[test]
    fn a_new_version_that_starts_stays() {
        let (_root, install) = with_versions(&["1.1", "1.2"]);
        install.choose("1.1").unwrap();
        install.try_out("1.2", "1.1").unwrap();
        assert_eq!(install.current().as_deref(), Some("1.2"));
        assert_eq!(install.trial(), Some(Trial { version: "1.2".into(), previous: "1.1".into() }));
        install.end_trial("1.1").unwrap();
        assert!(install.trial().is_some(), "only the engine of the version on trial ends it");
        install.end_trial("1.2").unwrap();
        assert_eq!((install.trial(), install.refused()), (None, None));
    }

    #[test]
    fn a_new_version_that_does_not_start_gives_its_place_back() {
        let (_root, install) = with_versions(&["1.1", "1.2"]);
        install.choose("1.1").unwrap();
        install.try_out("1.2", "1.1").unwrap();
        install.go_back(&install.trial().unwrap()).unwrap();
        assert_eq!(install.current().as_deref(), Some("1.1"));
        assert_eq!((install.trial(), install.refused().as_deref()), (None, Some("1.2")));
        assert_eq!(install.went_back().as_deref(), Some("1.2"));
        install.told().unwrap();
        assert_eq!((install.went_back(), install.refused().as_deref()), (None, Some("1.2")));
    }

    #[test]
    fn only_the_window_starts_without_an_image_count() {
        let (_root, install) = with_versions(&["1.1", "1.2"]);
        assert_eq!(install.count_start("1.2").unwrap(), None);
        install.try_out("1.2", "1.1").unwrap();
        assert_eq!(install.count_start("1.1").unwrap(), None, "only a window of the version on trial counts");
        assert_eq!(install.count_start("1.2").unwrap(), Some(1));
        assert_eq!(install.count_start("1.2").unwrap(), Some(2));
        install.window_drew().unwrap();
        assert_eq!(install.count_start("1.2").unwrap(), Some(1));
        install.end_trial("1.2").unwrap();
        assert_eq!(install.count_start("1.2").unwrap(), None);
        install.try_out("1.2", "1.1").unwrap();
        assert_eq!(install.count_start("1.2").unwrap(), Some(1), "a new trial counts from zero");
    }

    #[test]
    fn try_again_gives_the_refused_version_a_new_download() {
        let (_root, install) = with_versions(&["1.1", "1.2"]);
        install.choose("1.1").unwrap();
        install.try_out("1.2", "1.1").unwrap();
        install.go_back(&install.trial().unwrap()).unwrap();
        assert_eq!((install.skipped().as_deref(), install.undone().as_deref()), (Some("1.2"), Some("1.2")));
        install.try_again().unwrap();
        assert_eq!(install.skipped(), None);
        assert!(!install.version("1.2").exists(), "the next look downloads it again");
        assert!(install.version("1.1").exists(), "the version that runs stays");
    }

    #[test]
    fn the_app_does_not_go_back_to_a_version_that_is_gone() {
        let (_root, install) = with_versions(&["1.2"]);
        install.try_out("1.2", "1.1").unwrap();
        assert!(install.go_back(&install.trial().unwrap()).is_err());
        assert_eq!(install.current().as_deref(), Some("1.2"));
        assert_eq!(install.refused(), None);
    }
}
