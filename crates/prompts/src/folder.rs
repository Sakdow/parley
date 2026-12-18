use crate::{
    ALL, Original,
    template::{self, Problem, Values},
};
use protocol::{PromptInfo, PromptValue};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// In the text of one repository, this value is the text of all the repositories.
const GENERAL: &str = "general";
/// `owner/name` on a forge has two parts. A forge with groups has more.
const DEEPEST: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The text `{key}` has an error at {problem}")]
    Template { key: String, problem: Problem },
    #[error("The app cannot read or write {}: {error}", path.display())]
    Disk { path: PathBuf, error: io::Error },
    #[error("`{0}` is not the name of a repository")]
    Repository(String),
}

/// The texts of the user, in `prompts/<key>.md` and in `repos/<repository>/prompts/<key>.md`.
/// Nothing is kept in memory, so a change of a file applies to the next message.
#[derive(Debug, Clone)]
pub struct Prompts {
    folder: PathBuf,
}

impl Prompts {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    pub fn file(&self, key: &str, repo: Option<&str>) -> Result<PathBuf, Error> {
        let plain = |part: &str| !part.is_empty() && !part.starts_with('.') && !part.contains(['\\', ':', '\0']);
        let mut file = self.folder.clone();
        if let Some(repo) = repo {
            if !repo.split('/').all(plain) {
                return Err(Error::Repository(repo.into()));
            }
            file = file.join("repos").join(repo);
        }
        Ok(file.join("prompts").join(format!("{key}.md")))
    }

    fn read(&self, key: &str, repo: Option<&str>) -> Result<Option<String>, Error> {
        let path = self.file(key, repo)?;
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(Error::Disk { path, error }),
        }
    }

    /// The text of the repository, or the one of all the repositories, or the original.
    pub fn render(&self, original: &Original, repo: Option<&str>, values: &Values) -> Result<String, Error> {
        debug_assert!(
            values.names().eq({
                let mut names: Vec<_> = original.values.iter().map(|value| value.name).collect();
                names.sort_unstable();
                names
            }),
            "the values of `{}` are not the ones of the catalog",
            original.key
        );
        self.render_text(original.key, original.text, repo, values)
    }

    /// The same for a text that is not in the catalog, for example the description of a tool.
    pub fn render_text(&self, key: &str, original: &str, repo: Option<&str>, values: &Values) -> Result<String, Error> {
        let fill = |text: &str, values: &Values| {
            template::render(text, values).map_err(|problem| Error::Template { key: key.into(), problem })
        };
        let general = match self.read(key, None)? {
            Some(text) => fill(&text, values)?,
            None => fill(original, values)?,
        };
        match repo.map(|repo| self.read(key, Some(repo))).transpose()?.flatten() {
            Some(text) => fill(&text, &values.clone().with(GENERAL, general)),
            None => Ok(general),
        }
    }

    /// A text that is the same as the original is not kept, so it follows the next versions of the app.
    pub fn save(&self, key: &str, original: &str, names: &[&str], repo: Option<&str>, text: &str) -> Result<(), Error> {
        if repo.is_none() && text.trim() == original.trim() {
            return self.reset(key, None);
        }
        let known: Vec<&str> = names.iter().copied().chain(repo.map(|_| GENERAL)).collect();
        template::check(text, &known).map_err(|problem| Error::Template { key: key.into(), problem })?;
        let path = self.file(key, repo)?;
        write(&path, text).map_err(|error| Error::Disk { path, error })
    }

    pub fn reset(&self, key: &str, repo: Option<&str>) -> Result<(), Error> {
        let path = self.file(key, repo)?;
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::Disk { path, error }),
            _ => Ok(()),
        }
    }

    pub fn list(&self) -> Result<Vec<PromptInfo>, Error> {
        let repos = self.repositories();
        ALL.iter().map(|original| self.info(original, &repos)).collect()
    }

    fn info(&self, original: &Original, repos: &[String]) -> Result<PromptInfo, Error> {
        let values = original.values.iter().map(|value| PromptValue {
            name: value.name.into(),
            about: value.about.into(),
            needed: value.needed,
        });
        self.describe(
            PromptInfo {
                key: original.key.into(),
                group: original.group,
                title: original.title.into(),
                about: original.about.into(),
                values: values.collect(),
                original: original.text.into(),
                general: None,
                repos: BTreeMap::new(),
                file: PathBuf::new(),
            },
            repos,
        )
    }

    /// Adds what the user changed.
    pub fn describe(&self, info: PromptInfo, repos: &[String]) -> Result<PromptInfo, Error> {
        let key = info.key.clone();
        let mut own = BTreeMap::new();
        for repo in repos {
            if let Some(text) = self.read(&key, Some(repo))? {
                own.insert(repo.clone(), text);
            }
        }
        Ok(PromptInfo { general: self.read(&key, None)?, repos: own, file: self.file(&key, None)?, ..info })
    }

    /// The repositories that have a text of their own.
    pub fn repositories(&self) -> Vec<String> {
        let root = self.folder.join("repos");
        let mut found = Vec::new();
        visit(&root, DEEPEST, &mut |folder| {
            if let Ok(name) = folder.strip_prefix(&root) {
                found.push(name.to_string_lossy().replace('\\', "/"));
            }
        });
        found.sort();
        found
    }
}

/// Calls `found` with each folder that has a folder `prompts`.
fn visit(folder: &Path, depth: usize, found: &mut dyn FnMut(&Path)) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for path in entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()) {
        if path.file_name().is_some_and(|name| name == "prompts") {
            found(folder);
        } else if depth > 0 {
            visit(&path, depth - 1, found);
        }
    }
}

/// A reader never sees half of a text.
fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let draft = path.with_extension("md.new");
    fs::write(&draft, text)?;
    fs::rename(&draft, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SHORTEN;

    struct Place {
        _folder: tempfile::TempDir,
        prompts: Prompts,
    }

    fn place() -> Place {
        let folder = tempfile::tempdir().unwrap();
        Place { prompts: Prompts::new(folder.path()), _folder: folder }
    }

    impl Place {
        fn save(&self, repo: Option<&str>, text: &str) -> Result<(), Error> {
            self.prompts.save(SHORTEN.key, SHORTEN.text, &["message"], repo, text)
        }

        fn shown(&self, repo: Option<&str>) -> String {
            self.prompts.render(&SHORTEN, repo, &Values::default().with("message", "Too long")).unwrap()
        }
    }

    #[test]
    fn the_text_of_the_repository_wins_then_the_one_of_the_user_then_the_original() {
        let place = place();
        assert!(place.shown(Some("team/app")).contains("in 2 sentences at most"));
        place.save(None, "Cut this: {{message}}").unwrap();
        assert_eq!(place.shown(Some("team/app")), "Cut this: Too long");
        place.save(Some("team/app"), "{{general}}\nKeep the table names.").unwrap();
        assert_eq!(place.shown(Some("team/app")), "Cut this: Too long\nKeep the table names.");
        assert_eq!(place.shown(Some("team/other")), "Cut this: Too long");
        assert_eq!(place.shown(None), "Cut this: Too long");
        place.prompts.reset(SHORTEN.key, Some("team/app")).unwrap();
        assert_eq!(place.shown(Some("team/app")), "Cut this: Too long");
    }

    #[test]
    fn a_text_like_the_original_is_not_kept() {
        let place = place();
        place.save(None, "Cut this: {{message}}").unwrap();
        place.save(None, &format!("{}\n", SHORTEN.text)).unwrap();
        assert!(!place.prompts.file(SHORTEN.key, None).unwrap().exists());
        place.prompts.reset(SHORTEN.key, None).unwrap();
    }

    #[test]
    fn a_text_with_an_error_is_not_saved_and_not_sent() {
        let place = place();
        let error = place.save(None, "a\n{{mesage}}").unwrap_err().to_string();
        assert_eq!(error, "The text `shorten` has an error at line 2: no value has the name `mesage`");
        assert!(place.save(None, "{{general}}").is_err(), "only a repository has a general text");
        let file = place.prompts.file(SHORTEN.key, None).unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "{{#message}}").unwrap();
        let values = Values::default().with("message", "x");
        assert!(matches!(place.prompts.render(&SHORTEN, None, &values), Err(Error::Template { .. })));
    }

    #[test]
    fn a_repository_name_stays_in_the_folder() {
        let place = place();
        for name in ["../out", "", "a//b", "/etc", ".git/x"] {
            assert!(matches!(place.save(Some(name), "x"), Err(Error::Repository(_))), "{name}");
        }
    }

    #[test]
    fn the_list_has_the_originals_and_the_changes() {
        let place = place();
        place.save(None, "Cut this: {{message}}").unwrap();
        place.save(Some("team/app"), "{{general}}").unwrap();
        place.save(Some("notes"), "{{message}}").unwrap();
        let all = place.prompts.list().unwrap();
        assert_eq!(all.len(), ALL.len());
        let shorten = all.iter().find(|prompt| prompt.key == "shorten").unwrap();
        assert_eq!(shorten.general.as_deref(), Some("Cut this: {{message}}"));
        assert_eq!(shorten.repos.keys().map(String::as_str).collect::<Vec<_>>(), ["notes", "team/app"]);
        assert!(all.iter().filter(|prompt| prompt.general.is_some()).count() == 1);
    }
}
