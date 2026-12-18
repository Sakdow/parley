//! The place of an installed app. The installer and the updates of the engine keep this layout:
//!
//! ```text
//! <data>/<app>/versions/<version>/   the programs and the files of one version
//! <data>/<app>/current               a link to the version that the launcher opens
//! ```

use std::{
    fs, io,
    path::{Path, PathBuf},
};

const VERSIONS: &str = "versions";
const CURRENT: &str = "current";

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
}
