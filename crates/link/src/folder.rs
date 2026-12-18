use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

// rules: allow(product) a folder of the user changes its name only with `take_folders`, which moves the data
/// The name of the app in the folders of the user, in the keyring and in the id of its launcher.
pub const FOLDER: &str = "parley";
/// The id of the app for the desktop. The desktop finds the launcher and the icon by this id. A build for
/// development has its own id, so the two builds install side by side.
pub fn app_id(dev: bool) -> String {
    if dev { format!("{FOLDER}-dev") } else { FOLDER.to_string() }
}

/// Other names of the folders of the app. `take_folders` gives them the name `FOLDER`.
const OTHER_NAMES: &[&str] = &["ide"];
/// Another state folder, for the tests and for a second engine.
pub const FOLDER_VARIABLE: &str = "APP_STATE";
/// A longer path does not fit in the address of a socket.
const MAX_SOCKET_PATH: usize = 100;

fn home() -> PathBuf {
    env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
}

/// The folder of the system that holds the state of the apps.
fn state_base() -> PathBuf {
    if cfg!(target_os = "macos") {
        return home().join("Library/Application Support");
    }
    if cfg!(windows) {
        return env::var_os("LOCALAPPDATA").map_or_else(home, PathBuf::from);
    }
    env::var_os("XDG_STATE_HOME").map_or_else(|| home().join(".local/state"), PathBuf::from)
}

/// The folder of the system that holds the settings of the apps.
fn config_base() -> PathBuf {
    if cfg!(target_os = "macos") {
        return state_base();
    }
    if cfg!(windows) {
        return env::var_os("APPDATA").map_or_else(home, PathBuf::from);
    }
    env::var_os("XDG_CONFIG_HOME").map_or_else(|| home().join(".config"), PathBuf::from)
}

/// Where the database, the logs and the traces are.
pub fn state_folder() -> PathBuf {
    match env::var_os(FOLDER_VARIABLE) {
        Some(folder) => folder.into(),
        None => state_base().join(FOLDER),
    }
}

/// Where the settings and the texts of the user are. The user and Claude can change them by hand.
pub fn config_folder() -> PathBuf {
    if let Some(folder) = env::var_os(FOLDER_VARIABLE) {
        return PathBuf::from(folder).join("config");
    }
    match cfg!(target_os = "macos") {
        true => state_base().join(FOLDER).join("config"),
        false => config_base().join(FOLDER),
    }
}

/// Gives the name `FOLDER` to the folders of the app that have another name, so the threads, the settings and the
/// texts stay. A folder named `FOLDER` already wins. `APP_STATE` chooses its own folder, so nothing moves.
pub fn take_folders() -> io::Result<Vec<PathBuf>> {
    if env::var_os(FOLDER_VARIABLE).is_some() {
        return Ok(Vec::new());
    }
    let mut bases = vec![state_base()];
    if !bases.contains(&config_base()) {
        bases.push(config_base());
    }
    let mut moved = take(&bases)?;
    if !cfg!(target_os = "macos") {
        moved.extend(take_settings(&state_base().join(FOLDER).join("config"), &config_folder())?);
    }
    Ok(moved)
}

/// Writes in the traces what `take_folders` did.
pub fn log_taken(taken: io::Result<Vec<PathBuf>>) {
    match taken {
        Ok(moved) => {
            for folder in moved {
                tracing::info!(folder = %folder.display(), "A folder of the app takes its name");
            }
        }
        Err(error) => tracing::error!(code = "folder.move", %error, "A folder of the app keeps another name"),
    }
}

/// The folders that moved.
fn take(bases: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let mut moved = Vec::new();
    for base in bases {
        let to = base.join(FOLDER);
        let Some(from) = OTHER_NAMES.iter().map(|name| base.join(name)).find(|from| from.is_dir()) else { continue };
        if to.exists() {
            continue;
        }
        fs::rename(&from, &to)?;
        moved.push(to);
    }
    Ok(moved)
}

/// An engine with `APP_STATE` keeps its settings in the state folder. Without it, they go to the folder of the settings
/// if this folder has nothing yet.
fn take_settings(from: &Path, to: &Path) -> io::Result<Option<PathBuf>> {
    if !from.is_dir() || fs::read_dir(to).is_ok_and(|mut entries| entries.next().is_some()) {
        return Ok(None);
    }
    if to.exists() {
        fs::remove_dir(to)?;
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(from, to)?;
    Ok(Some(to.to_path_buf()))
}

pub fn socket_path(folder: &Path) -> PathBuf {
    let path = folder.join("engine.sock");
    if path.as_os_str().len() <= MAX_SOCKET_PATH {
        return path;
    }
    let mut hash = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(folder, &mut hash);
    let short = std::hash::Hasher::finish(&hash);
    let base = env::var_os("XDG_RUNTIME_DIR").map_or_else(env::temp_dir, PathBuf::from);
    base.join(format!("{FOLDER}-{short:016x}")).join("engine.sock")
}

/// Only the user can open the folder, so only the user can speak to the engine.
pub fn private(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_of_another_name_move_once() {
        let (state, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir_all(state.path().join("ide/threads")).unwrap();
        fs::create_dir_all(config.path().join("ide")).unwrap();
        fs::write(config.path().join("ide/settings.json"), "{}").unwrap();
        let bases = [state.path().to_path_buf(), config.path().to_path_buf()];
        assert_eq!(take(&bases).unwrap(), [state.path().join(FOLDER), config.path().join(FOLDER)]);
        assert!(state.path().join(FOLDER).join("threads").is_dir() && !state.path().join("ide").exists());
        assert_eq!(fs::read_to_string(config.path().join(FOLDER).join("settings.json")).unwrap(), "{}");
        fs::create_dir_all(state.path().join("ide")).unwrap();
        assert!(take(&bases).unwrap().is_empty(), "a folder named FOLDER wins");
        assert!(state.path().join("ide").is_dir(), "the other folder stays as it is");
    }

    #[test]
    fn the_settings_leave_the_state_folder_for_an_empty_settings_folder() {
        let (state, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (from, to) = (state.path().join("config"), config.path().join(FOLDER));
        fs::create_dir_all(from.join("prompts")).unwrap();
        fs::write(from.join("settings.json"), "{}").unwrap();
        fs::create_dir_all(&to).unwrap();
        assert_eq!(take_settings(&from, &to).unwrap(), Some(to.clone()));
        assert_eq!(fs::read_to_string(to.join("settings.json")).unwrap(), "{}");
        assert!(to.join("prompts").is_dir() && !from.exists());

        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("settings.json"), "{\"trace\":true}").unwrap();
        assert_eq!(take_settings(&from, &to).unwrap(), None, "the settings folder wins");
        assert_eq!(fs::read_to_string(to.join("settings.json")).unwrap(), "{}");
    }

    #[test]
    fn a_long_folder_has_a_short_socket() {
        let long = PathBuf::from("/").join("a".repeat(200));
        let other = PathBuf::from("/").join("b".repeat(200));
        assert!(socket_path(&long).as_os_str().len() < 108);
        assert_ne!(socket_path(&long), socket_path(&other));
        assert_eq!(socket_path(Path::new("/s")), Path::new("/s/engine.sock"));
    }
}
