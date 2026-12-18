//! The skills and the commands that Claude Code finds on the disk.

use crate::{front, place::real, settings::Settings, sources::markdown_files, tree::Tree};
use protocol::{Repo, Skill, SkillSource};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Claude Code cuts the description of a skill at this number of characters in the list that it sends.
pub(crate) const MAX_LISTED: usize = 1536;
const SYNCED: &str = "anthropic-skills";

/// A skill or a command, and the file that holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownSkill {
    pub skill: Skill,
    pub file: PathBuf,
    /// The other names that start this skill.
    pub(crate) aliases: Vec<String>,
    /// Claude sees the name and the description at each start of a session.
    pub(crate) listed: bool,
}

impl KnownSkill {
    pub fn answers_to(&self, name: &str) -> bool {
        self.skill.name == name || self.aliases.iter().any(|alias| alias == name)
    }
}

#[derive(Default)]
struct Finder {
    found: Vec<KnownSkill>,
    seen: HashSet<PathBuf>,
}

impl Finder {
    fn add(&mut self, file: &Path, name: String, alias: Option<String>, source: &SkillSource) {
        let Ok((front, bytes)) = front::read(file) else { return };
        let taken = |known: &KnownSkill| {
            known.skill.name == name && (known.skill.source == *source || known.skill.source == SkillSource::Me)
        };
        if self.found.iter().any(taken) || !self.seen.insert(real(file)) {
            return;
        }
        let text = front.description.or(front.first_line).unwrap_or_default();
        let aliases = alias.or(front.name).filter(|alias| *alias != name).into_iter().collect();
        let skill = Skill { name, text, source: source.clone(), used: 0, threads: 0, cause: None, bytes };
        self.found.push(KnownSkill { skill, file: file.to_path_buf(), aliases, listed: !front.manual });
    }

    /// The `<name>/SKILL.md` files of a folder.
    fn skills(&mut self, folder: &Path, source: &SkillSource) {
        for (name, path) in children(folder) {
            let reserved = name.eq_ignore_ascii_case("synced") || name == SYNCED;
            if !reserved || matches!(source, SkillSource::Plugin { .. }) {
                self.add(&path.join("SKILL.md"), name, None, source);
            }
        }
    }

    fn commands(&mut self, folder: &Path, prefix: &str, source: &SkillSource) {
        for file in markdown_files(folder) {
            let Some(path) = crate::place::inside(&file.with_extension(""), folder) else { continue };
            self.add(&file, format!("{prefix}{}", path.replace('/', ":")), None, source);
        }
    }

    fn plugin(&mut self, root: &Path, declared: &Value) {
        let manifest = json(&root.join(".claude-plugin/plugin.json"));
        let Some(plugin) = manifest["name"].as_str().map(String::from).or_else(|| last_name(root)) else { return };
        let source = SkillSource::Plugin { name: plugin.clone() };
        let mut add = |file: &Path, folder: String| {
            let name = front::read(file).ok().and_then(|(front, _)| front.name);
            let last = name.clone().unwrap_or_else(|| folder.clone());
            let full = if last.starts_with(&format!("{plugin}:")) { last } else { format!("{plugin}:{last}") };
            self.add(file, full, Some(format!("{plugin}:{folder}")), &source);
        };
        let extra = [&manifest["skills"], &declared["skills"]].into_iter().flat_map(texts);
        let folders: Vec<PathBuf> =
            [root.join("skills")].into_iter().chain(extra.map(|path| root.join(path))).collect();
        let mut any = false;
        for folder in &folders {
            let own = folder.join("SKILL.md");
            if own.is_file() {
                any = true;
                add(&own, last_name(folder).unwrap_or_default());
            }
            for (name, path) in children(folder) {
                let file = path.join("SKILL.md");
                if file.is_file() {
                    any = true;
                    add(&file, name);
                }
            }
        }
        let single = root.join("SKILL.md");
        if !any && single.is_file() {
            add(&single, plugin.clone());
        }
        let commands: Vec<String> = texts(&manifest["commands"]).collect();
        let prefix = format!("{plugin}:");
        for folder in if commands.is_empty() { vec!["commands".into()] } else { commands } {
            self.commands(&root.join(folder), &prefix, &source);
        }
    }
}

pub(crate) fn all(home: &Path, repos: &[(Repo, Arc<Tree>)]) -> Vec<KnownSkill> {
    let claude = home.join(".claude");
    let user = Settings::read(home, None);
    let mut finder = Finder::default();
    finder.skills(&claude.join("skills"), &SkillSource::Me);
    finder.commands(&claude.join("commands"), "", &SkillSource::Me);
    let mut hidden: Vec<(Option<String>, BTreeMap<String, Value>)> = vec![(None, user.map("skillOverrides"))];
    let mut plugins: BTreeMap<PathBuf, Value> = BTreeMap::new();
    if repos.is_empty() {
        plugins.extend(enabled_plugins(home, None, &user));
    }
    for (repo, tree) in repos {
        let source = SkillSource::Repo { name: repo.name.clone() };
        for folder in tree.folders.iter().filter(|folder| folder.is_empty() || !folder.contains(".claude")) {
            let base = repo.path.join(folder).join(".claude");
            if !base.is_dir() {
                continue;
            }
            nested(&mut finder, &base, folder, &source);
        }
        let settings = Settings::read(home, Some(&repo.path));
        plugins.extend(enabled_plugins(home, Some(&repo.path), &settings));
        hidden.push((Some(repo.name.clone()), settings.map("skillOverrides")));
    }
    for (root, declared) in &plugins {
        finder.plugin(root, declared);
    }
    if user.flag("syncClaudeAiSkills") != Some(false)
        && let Some(folder) = newest(&claude.join("skills/synced"))
    {
        let source = SkillSource::Plugin { name: SYNCED.into() };
        for (name, path) in children(&folder) {
            finder.add(&path.join("SKILL.md"), format!("{SYNCED}:{name}"), Some(name), &source);
        }
    }
    finder.found.retain(|known| !is_off(known, &hidden));
    finder.found
}

/// A nested skill takes the name of its folder in front if another skill of the repository has the same name.
fn nested(finder: &mut Finder, claude: &Path, folder: &str, source: &SkillSource) {
    if folder.is_empty() {
        finder.skills(&claude.join("skills"), source);
        finder.commands(&claude.join("commands"), "", source);
        return;
    }
    for (name, path) in children(&claude.join("skills")) {
        let clash = finder.found.iter().any(|known| known.skill.name == name);
        let name = if clash { format!("{folder}:{name}") } else { name };
        finder.add(&path.join("SKILL.md"), name, None, source);
    }
}

fn is_off(known: &KnownSkill, hidden: &[(Option<String>, BTreeMap<String, Value>)]) -> bool {
    let off = |map: &BTreeMap<String, Value>| map.get(&known.skill.name).and_then(Value::as_str) == Some("off");
    match &known.skill.source {
        SkillSource::Plugin { .. } => false,
        SkillSource::Repo { name } => hidden.iter().any(|(repo, map)| repo.as_ref() == Some(name) && off(map)),
        _ => hidden.iter().any(|(repo, map)| repo.is_none() && off(map)),
    }
}

/// The folder of each plugin that is on, with the components that its marketplace declares.
fn enabled_plugins(home: &Path, repo: Option<&Path>, settings: &Settings) -> Vec<(PathBuf, Value)> {
    let folder = home.join(".claude/plugins");
    let installed = json(&folder.join("installed_plugins.json"));
    let enabled = settings.map("enabledPlugins");
    let mut out = Vec::new();
    for (id, _) in enabled.iter().filter(|(_, on)| **on == Value::Bool(true)) {
        let installs = installed["plugins"][id].as_array().map(Vec::as_slice).unwrap_or_default();
        let fits = |install: &&Value| match install["projectPath"].as_str() {
            Some(path) => repo.is_some_and(|repo| real(repo) == real(Path::new(path))),
            None => true,
        };
        let install = installs.iter().filter(fits).max_by_key(|install| install["projectPath"].is_string());
        if let Some(path) = install.and_then(|install| install["installPath"].as_str()) {
            out.push((PathBuf::from(path), install.map(|i| i["entryDeclarations"].clone()).unwrap_or_default()));
        }
    }
    if settings.flag("syncClaudeAiPlugins") != Some(false)
        && let Some(synced) = newest(&folder.join("synced"))
    {
        for (name, path) in children(&synced) {
            if enabled.get(&format!("{name}@synced")) != Some(&Value::Bool(false)) {
                out.push((path, Value::Null));
            }
        }
    }
    out
}

/// Claude Code keeps one folder for each account. The last one that it wrote belongs to the account in use.
fn newest(folder: &Path) -> Option<PathBuf> {
    let written = |path: &PathBuf| fs::metadata(path.join("manifest.json")).and_then(|meta| meta.modified()).ok();
    children(folder).into_iter().map(|(_, path)| path).max_by_key(written)
}

/// The folders in a folder, in the order of their names.
fn children(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path()))
        .filter(|(_, path)| path.is_dir())
        .collect();
    out.sort_unstable();
    out
}

fn last_name(path: &Path) -> Option<String> {
    path.file_name().map(|name| name.to_string_lossy().into_owned())
}

fn json(file: &Path) -> Value {
    fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The paths of a manifest field, which is a text or a list.
fn texts(value: &Value) -> impl Iterator<Item = String> + '_ {
    let one = value.as_str().map(String::from);
    one.into_iter().chain(value.as_array().into_iter().flatten().filter_map(|item| item.as_str().map(String::from)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;
    use protocol::fixtures::repo;

    const SKILL: &str = "---\ndescription: Does it\n---\nbody";

    fn names(dir: &Files) -> Vec<String> {
        let root = dir.join("repo");
        let repos: Vec<(Repo, Arc<Tree>)> =
            if root.is_dir() { vec![(repo("shop", &root), Arc::new(Tree::read(&root, "")))] } else { Vec::new() };
        all(&dir.join("home"), &repos).into_iter().map(|known| known.skill.name).collect()
    }

    #[test]
    fn skills_and_commands_of_the_user_and_of_the_repository() {
        let dir = Files::new(&[
            ("home/.claude/skills/draw/SKILL.md", SKILL),
            ("home/.claude/skills/synced/x/SKILL.md", SKILL),
            ("home/.claude/skills/empty/README.md", ""),
            ("home/.claude/commands/front/comp.md", "Makes a component"),
            ("repo/.claude/skills/ship/SKILL.md", "---\nname: send\n---\nFirst line"),
            ("repo/.claude/skills/draw/SKILL.md", SKILL),
            ("repo/.claude/commands/ship.md", "the skill wins"),
            ("repo/apps/web/.claude/skills/ship/SKILL.md", SKILL),
            ("repo/apps/web/.claude/skills/only/SKILL.md", SKILL),
        ]);
        assert_eq!(names(&dir), ["draw", "front:comp", "ship", "only", "apps/web:ship"]);
        let found =
            all(&dir.join("home"), &[(repo("shop", dir.join("repo")), Arc::new(Tree::read(&dir.join("repo"), "")))]);
        assert!(found[2].answers_to("send") && found[2].skill.text == "First line");
        assert_eq!(found[2].skill.source, SkillSource::Repo { name: "shop".into() });
        assert_eq!(found[1].skill.text, "Makes a component");
    }

    #[test]
    fn only_the_plugins_that_are_on() {
        let dir = Files::new(&[
            ("home/.claude/settings.json", r#"{"enabledPlugins":{"a@m":true,"b@m":false,"c@m":true,"d@m":true}}"#),
            ("repo/.claude/settings.json", r#"{"enabledPlugins":{"b@m":true,"c@m":false}}"#),
            ("p/a/.claude-plugin/plugin.json", r#"{"name":"alpha","skills":"./more"}"#),
            ("p/a/skills/one/SKILL.md", "---\nname: fancy\n---\nx"),
            ("p/a/more/two/SKILL.md", SKILL),
            ("p/a/commands/about.md", "x"),
            ("p/b/skills/three/SKILL.md", "---\nname: b:three\n---\n"),
            ("p/c/skills/four/SKILL.md", SKILL),
            ("p/d/.claude-plugin/plugin.json", r#"{"name":"delta"}"#),
            ("p/d/SKILL.md", SKILL),
        ]);
        let entry = |name: &str, extra: &str| {
            format!(
                r#""{name}@m":[{{"scope":"user","installPath":"{}"{extra}}}]"#,
                dir.join(&format!("p/{name}")).display()
            )
        };
        let other = r#","projectPath":"/another/project""#;
        let list = [entry("a", ""), entry("b", ""), entry("c", ""), entry("d", "")].join(",");
        dir.write("home/.claude/plugins/installed_plugins.json", &format!(r#"{{"version":2,"plugins":{{{list}}}}}"#));
        assert_eq!(names(&dir), ["alpha:fancy", "alpha:two", "alpha:about", "b:three", "delta:delta"]);
        let list = [entry("a", other), entry("b", other)].join(",");
        dir.write("home/.claude/plugins/installed_plugins.json", &format!(r#"{{"version":2,"plugins":{{{list}}}}}"#));
        assert!(names(&dir).is_empty());
    }

    #[test]
    fn what_comes_from_the_account() {
        let dir = Files::new(&[
            ("home/.claude/settings.json", r#"{"enabledPlugins":{"off@synced":false}}"#),
            ("home/.claude/skills/synced/acc/pdf/SKILL.md", SKILL),
            ("home/.claude/plugins/synced/acc/manifest.json", "{}"),
            ("home/.claude/plugins/synced/acc/on/skills/a/SKILL.md", SKILL),
            ("home/.claude/plugins/synced/acc/off/skills/b/SKILL.md", SKILL),
        ]);
        assert_eq!(names(&dir), ["on:a", "anthropic-skills:pdf"]);
        dir.write("home/.claude/settings.json", r#"{"syncClaudeAiSkills":false,"syncClaudeAiPlugins":false}"#);
        assert!(names(&dir).is_empty());
    }

    #[test]
    fn a_skill_that_is_off_does_not_show() {
        let dir = Files::new(&[
            ("home/.claude/settings.json", r#"{"skillOverrides":{"a":"off","b":"name-only"}}"#),
            ("home/.claude/skills/a/SKILL.md", SKILL),
            ("home/.claude/skills/b/SKILL.md", SKILL),
        ]);
        assert_eq!(names(&dir), ["b"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_skill_works_and_shows_once() {
        let dir = Files::new(&[("shared/draw/SKILL.md", SKILL), ("home/.claude/skills/x/SKILL.md", SKILL)]);
        for name in ["draw", "draw-again"] {
            std::os::unix::fs::symlink(dir.join("shared/draw"), dir.join("home/.claude/skills").join(name)).unwrap();
        }
        assert_eq!(names(&dir), ["draw", "x"]);
    }
}
