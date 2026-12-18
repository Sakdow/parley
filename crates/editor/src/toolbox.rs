use crate::{limits, process, project, root::folders_up};
use group::Group;
use protocol::Heavy;
use std::{
    collections::{BTreeMap, HashMap},
    env,
    ffi::{OsStr, OsString},
    fmt,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, RwLock},
    time::Instant,
};
use tokio::process::Command;

/// Finds the programs that the crate runs: in the repository, then in `PATH`, then in the private folder of the app.
#[derive(Clone)]
pub struct Toolbox(Arc<Inner>);

struct Inner {
    private: PathBuf,
    path: OsString,
    variables: Vec<(String, OsString)>,
    environments: Mutex<HashMap<PathBuf, (Instant, Option<PathBuf>)>>,
    groups: Option<Grouping>,
    /// What the user chose in place of the search, by the name of the program. An empty path is a program to leave out.
    chosen: RwLock<BTreeMap<String, String>>,
}

/// Makes the group of one start of a program. `None` starts it without a limit of memory.
pub type Grouping = Arc<dyn Fn(Heavy) -> Option<Group> + Send + Sync>;

impl Toolbox {
    /// Uses the `PATH` of this process and the usual folders of Go, Cargo and pip.
    pub fn new(private: impl Into<PathBuf>) -> Self {
        let mut folders: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
        let go = env::var_os("GOPATH").map(PathBuf::from);
        let home = env::home_dir().unwrap_or_default();
        let usual = [".cargo/bin", "go/bin", ".local/bin"].map(|folder| home.join(folder));
        let more = go.map(|go| go.join("bin")).into_iter().chain(usual).chain([PathBuf::from("/usr/local/go/bin")]);
        for folder in more {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        Self::with_path(private, env::join_paths(folders).unwrap_or_default())
    }

    /// Uses exactly `path`, for example the `PATH` of the login shell of the user.
    pub fn with_path(private: impl Into<PathBuf>, path: impl Into<OsString>) -> Self {
        Self::build(private.into(), path.into(), Vec::new(), None)
    }

    /// The language servers, the tests and the debuggers start in these groups. Use it before the clones.
    pub fn with_groups(self, groups: Grouping) -> Self {
        Self::build(self.0.private.clone(), self.0.path.clone(), self.0.variables.clone(), Some(groups))
    }

    /// Adds an environment variable to all the programs, for example one of the login shell. Use it before the clones.
    pub fn with_variable(self, name: &str, value: impl Into<OsString>) -> Self {
        let mut variables = self.0.variables.clone();
        variables.push((name.to_owned(), value.into()));
        Self::build(self.0.private.clone(), self.0.path.clone(), variables, self.0.groups.clone())
    }

    fn build(private: PathBuf, path: OsString, variables: Vec<(String, OsString)>, groups: Option<Grouping>) -> Self {
        let (environments, chosen) = (Mutex::default(), RwLock::default());
        Self(Arc::new(Inner { private, path, variables, environments, groups, chosen }))
    }

    /// The paths that the user chose, by the name of the program. All the clones see them.
    pub fn choose(&self, programs: BTreeMap<String, String>) {
        *self.0.chosen.write().unwrap_or_else(PoisonError::into_inner) = programs;
    }

    /// `None` if the user chose nothing. `Some(None)` if the app must not use this program.
    fn choice(&self, name: &str) -> Option<Option<PathBuf>> {
        let chosen = self.0.chosen.read().unwrap_or_else(PoisonError::into_inner);
        let path = chosen.get(name)?.trim();
        Some((!path.is_empty()).then(|| PathBuf::from(path)).filter(|path| is_program(path)))
    }

    pub(crate) fn is_off(&self, name: &str) -> bool {
        self.0
            .chosen
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .is_some_and(|path| path.trim().is_empty())
    }

    /// The folder where [`crate::Install`] puts its programs.
    pub fn private(&self) -> &Path {
        &self.0.private
    }

    pub(crate) fn on_path(&self, name: &str) -> Option<PathBuf> {
        if let Some(choice) = self.choice(name) {
            return choice;
        }
        env::split_paths(&self.0.path).map(|folder| folder.join(name)).find(|path| is_program(path))
    }

    pub(crate) fn in_private(&self, name: &str) -> Option<PathBuf> {
        if let Some(choice) = self.choice(name) {
            return choice;
        }
        ["node_modules/.bin", "bin"].iter().map(|folder| self.private().join(folder).join(name)).find(|p| is_program(p))
    }

    /// A program of the repository, from the nearest `node_modules`.
    pub(crate) fn near(&self, name: &str, folder: &Path, root: &Path) -> Option<PathBuf> {
        self.choice(name).unwrap_or_else(|| in_repository(name, folder, root))
    }

    pub(crate) fn installed(&self, name: &str) -> Option<PathBuf> {
        self.on_path(name).or_else(|| self.in_private(name))
    }

    /// A command in its own process group. It dies with its handle.
    pub(crate) fn command(&self, program: impl AsRef<OsStr>, folder: &Path) -> Command {
        let mut command = Command::new(program);
        command.current_dir(folder).envs(self.0.variables.iter().cloned()).env("PATH", &self.0.path);
        command.process_group(0).kill_on_drop(true);
        command
    }

    /// The same as [`Toolbox::command`], in a group of memory. Keep the group until the end of the program.
    pub(crate) fn grouped(&self, program: &Path, folder: &Path, heavy: Heavy) -> (Command, Option<Group>) {
        // The start of a group gives no error for a program that does not start.
        let group = self.0.groups.as_ref().filter(|_| is_program(program)).and_then(|open| open(heavy));
        let Some((first, rest)) = group.as_ref().and_then(|group| group.prefix().split_first()) else {
            return (self.command(program, folder), None);
        };
        let mut command = self.command(first, folder);
        command.args(rest).arg(program);
        (command, group)
    }

    /// The Python program of the environment of the project around `folder`. Asks Poetry at most once for a while.
    pub(crate) async fn python(&self, folder: &Path, root: &Path) -> Option<PathBuf> {
        let project = match self.lookup(folder, root) {
            Ok(python) => return python,
            Err(project) => project,
        };
        let python = self.ask_poetry(&project).await;
        self.environments().insert(project, (Instant::now(), python.clone()));
        python
    }

    /// Like [`Toolbox::python`] without a question to Poetry. `None` if only Poetry knows the answer.
    pub(crate) fn known_python(&self, folder: &Path, root: &Path) -> Option<PathBuf> {
        self.lookup(folder, root).ok().flatten()
    }

    /// The error is the folder of a Poetry project that nobody asked about.
    fn lookup(&self, folder: &Path, root: &Path) -> Result<Option<PathBuf>, PathBuf> {
        let local = folders_up(folder, root)
            .into_iter()
            .flat_map(|folder| [folder.join(".venv/bin/python"), folder.join("venv/bin/python")])
            .find(|path| is_program(path));
        let project = project::Python::around(folder, root);
        if local.is_some() || project.manager != Some(project::Manager::Poetry) {
            return Ok(local);
        }
        match self.environments().get(&project.folder) {
            Some((at, python)) if at.elapsed() < limits::PYTHON_ENVIRONMENT => Ok(python.clone()),
            _ => Err(project.folder),
        }
    }

    async fn ask_poetry(&self, folder: &Path) -> Option<PathBuf> {
        let mut command = self.command(self.on_path("poetry")?, folder);
        command.args(["env", "info", "--executable", "--no-ansi"]);
        let output = process::run(command, None, limits::FORMAT).await.ok().filter(process::Output::ok)?;
        Some(PathBuf::from(output.stdout.trim())).filter(|path| is_program(path))
    }

    fn environments(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, (Instant, Option<PathBuf>)>> {
        self.0.environments.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for Toolbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Toolbox").field("private", &self.0.private).finish_non_exhaustive()
    }
}

pub(crate) fn in_repository(name: &str, folder: &Path, root: &Path) -> Option<PathBuf> {
    folders_up(folder, root)
        .into_iter()
        .map(|folder| folder.join("node_modules/.bin").join(name))
        .find(|path| is_program(path))
}

pub(crate) fn is_program(path: &Path) -> bool {
    path.metadata().is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// Another process writes the file. A fork of a parallel test would keep it open and Linux would refuse to run it.
#[cfg(test)]
pub(crate) fn write_program(path: &Path, script: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut shell = std::process::Command::new("/bin/sh");
    shell.args(["-c", r#"printf '#!/bin/sh\n%s\n' "$1" > "$0" && chmod +x "$0""#]).arg(path).arg(script);
    assert!(shell.status().unwrap().success());
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_nearest_node_modules_wins() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        write_program(&root.join("node_modules/.bin/tool"), "");
        write_program(&root.join("apps/web/node_modules/.bin/tool"), "");
        let near = in_repository("tool", &root.join("apps/web/src"), root).unwrap();
        assert!(near.ends_with("apps/web/node_modules/.bin/tool"));
        let far = in_repository("tool", &root.join("apps/api/src"), root).unwrap();
        assert_eq!(far, root.join("node_modules/.bin/tool"));
        assert_eq!(in_repository("other", root, root), None);
    }

    #[test]
    fn the_choice_of_the_user_comes_before_every_place() {
        let folder = tempfile::tempdir().unwrap();
        let (root, bin) = (folder.path(), folder.path().join("bin"));
        for path in ["bin/tool", "node_modules/.bin/tool", "mine/tool"] {
            write_program(&root.join(path), "");
        }
        let tools = Toolbox::with_path(root.join("private"), &bin);
        let shared = tools.clone();
        let mine = root.join("mine/tool");
        let choose = |path: &str| shared.choose([("tool".to_string(), path.to_string())].into());
        choose(&mine.display().to_string());
        assert_eq!((tools.installed("tool"), tools.near("tool", root, root)), (Some(mine.clone()), Some(mine)));
        choose("");
        assert!(tools.is_off("tool") && tools.installed("tool").is_none() && tools.near("tool", root, root).is_none());
        choose("/nowhere/tool");
        assert!(!tools.is_off("tool") && tools.installed("tool").is_none(), "a wrong path does not hide itself");
        shared.choose(BTreeMap::new());
        assert_eq!(tools.installed("tool"), Some(bin.join("tool")));
    }

    #[test]
    fn path_comes_before_the_private_folder() {
        let folder = tempfile::tempdir().unwrap();
        let (private, bin) = (folder.path().join("private"), folder.path().join("bin"));
        write_program(&private.join("bin/tool"), "");
        let tools = Toolbox::with_path(&private, &bin);
        assert_eq!(tools.installed("tool"), Some(private.join("bin/tool")));
        write_program(&bin.join("tool"), "");
        assert_eq!(tools.installed("tool"), Some(bin.join("tool")));
        std::fs::write(bin.join("data"), "not a program").unwrap();
        assert_eq!(tools.installed("data"), None);
    }

    #[tokio::test]
    async fn the_environment_of_the_project_wins_over_poetry() {
        let folder = tempfile::tempdir().unwrap();
        let (root, bin) = (folder.path().join("app"), folder.path().join("bin"));
        let python = folder.path().join("poetry-env/bin/python");
        write_program(&python, "");
        write_program(&bin.join("poetry"), &format!("echo {}", python.display()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("pyproject.toml"), "[tool.poetry]\nname = \"app\"\n").unwrap();
        let tools = Toolbox::with_path(folder.path().join("private"), format!("{}:/bin:/usr/bin", bin.display()));
        assert_eq!(tools.known_python(&root.join("src"), &root), None);
        assert_eq!(tools.python(&root.join("src"), &root).await, Some(python.clone()));
        assert_eq!(tools.known_python(&root.join("src"), &root), Some(python));
        write_program(&root.join(".venv/bin/python"), "");
        assert_eq!(tools.python(&root.join("src"), &root).await, Some(root.join(".venv/bin/python")));
    }
}
