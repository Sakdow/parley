//! What one thread loaded and used, from the facts that Claude Code gives.

use crate::{
    inventory::Inventory,
    place::{real, short},
    weight,
};
use protocol::{Cause, Equipment, Rule, RuleReach, Server, ServerStatus, Skill, SkillSource};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// The search for the name of a skill reads this part of a message and of a rule.
const MAX_SEARCHED: usize = 64 * 1024;

/// The state of one thread. The engine stores it with the thread.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tracker {
    message: String,
    skills: Vec<String>,
    servers: Vec<Server>,
    loaded: Vec<Loaded>,
    used: BTreeMap<String, Used>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Loaded {
    file: PathBuf,
    why: Why,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Why {
    Start,
    Read(PathBuf),
    Import(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Used {
    count: u32,
    cause: Cause,
}

/// The `system/init` message of a session. Only these fields matter here.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Session {
    pub mcp_servers: Vec<SessionServer>,
    pub tools: Vec<String>,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SessionServer {
    pub name: String,
    #[serde(default)]
    pub status: String,
}

/// The input of the `InstructionsLoaded` hook.
#[derive(Debug, Clone, Deserialize)]
pub struct InstructionsLoaded {
    pub file_path: PathBuf,
    pub load_reason: String,
    #[serde(default)]
    pub trigger_file_path: Option<PathBuf>,
    #[serde(default)]
    pub parent_file_path: Option<PathBuf>,
    /// The hook ran in a subagent, which has its own context.
    #[serde(default)]
    pub agent_id: Option<String>,
}

impl Tracker {
    /// A session started or continued. The counts of the thread stay.
    pub fn session(&mut self, session: Session) {
        self.skills = session.skills;
        let old = std::mem::take(&mut self.servers);
        self.servers = session
            .mcp_servers
            .into_iter()
            .map(|server| Server {
                status: status(&server.status),
                tools: session.tools.iter().filter(|tool| is_tool_of(tool, &server.name)).count() as u32,
                calls: old.iter().find(|known| known.name == server.name).map_or(0, |known| known.calls),
                name: server.name,
                on: true,
            })
            .collect();
    }

    /// The state of one server changed during the session.
    pub fn server(&mut self, name: &str, status: ServerStatus, tools: Option<u32>) {
        if let Some(server) = self.servers.iter_mut().find(|server| server.name == name) {
            server.status = status;
            server.tools = tools.unwrap_or(server.tools);
        }
    }

    pub fn instructions(&mut self, hook: &InstructionsLoaded) {
        if hook.agent_id.is_some() {
            return;
        }
        let why = match (hook.load_reason.as_str(), &hook.trigger_file_path, &hook.parent_file_path) {
            ("include", _, Some(parent)) => Why::Import(parent.clone()),
            ("nested_traversal" | "path_glob_match", Some(file), _) => Why::Read(file.clone()),
            _ => Why::Start,
        };
        let file = real(&hook.file_path);
        if !self.loaded.iter().any(|known| known.file == file) {
            self.loaded.push(Loaded { file, why });
        }
    }

    /// Claude Code summarized the thread. It reads the files of the start again, and the others on demand.
    pub fn compacted(&mut self) {
        self.loaded.retain(|known| !matches!(known.why, Why::Read(_)));
    }

    /// The text that the user sent.
    pub fn message(&mut self, text: &str) {
        self.message = head(text).to_string();
    }

    /// Claude used a skill. The answer is the cause to show next to the step.
    pub fn skill(&mut self, name: &str) -> Cause {
        let cause = if names(&self.message, name) {
            Cause::YourMessage
        } else {
            let by = self.loaded.iter().find(|known| {
                fs::read(&known.file).is_ok_and(|bytes| names(head(&String::from_utf8_lossy(&bytes)), name))
            });
            by.map_or(Cause::Claude, |known| Cause::Named { by: short(&known.file) })
        };
        let used = self.used.entry(name.to_string()).or_insert_with(|| Used { count: 0, cause: cause.clone() });
        used.count += 1;
        used.cause = cause.clone();
        cause
    }

    /// Says if the thread used this skill. A skill of a plugin has two names: `plugin:name` and `name`.
    pub fn has_used(&self, skill: &str) -> bool {
        let short = |name: &str| name.rsplit(':').next().map(str::to_string);
        self.used
            .keys()
            .any(|name| name == skill || (name.contains(':') != skill.contains(':') && short(name) == short(skill)))
    }

    /// Claude called a tool. Only the tools of the MCP servers count.
    pub fn tool(&mut self, name: &str) {
        let servers = self.servers.iter_mut().filter(|server| is_tool_of(name, &server.name));
        if let Some(server) = servers.max_by_key(|server| server.name.len()) {
            server.calls += 1;
        }
    }

    /// `muted` are the servers that the user cut for this thread.
    pub fn equipment(&self, known: &Inventory, muted: &[String]) -> Equipment {
        let rules = self.rules(known);
        let in_session =
            |skill: &crate::KnownSkill| self.skills.is_empty() || self.skills.iter().any(|name| skill.answers_to(name));
        let listed = weight::listed(known.skills.iter().filter(|skill| in_session(skill)));
        let skills = self.skills(known, in_session);
        let mut servers = self.servers.clone();
        for server in &mut servers {
            server.on = !muted.contains(&server.name);
        }
        for name in muted.iter().filter(|name| !self.servers.iter().any(|server| server.name == **name)) {
            servers.push(Server { name: name.clone(), status: ServerStatus::Unknown, tools: 0, calls: 0, on: false });
        }
        let list = if self.skills.is_empty() { 0 } else { listed };
        Equipment { weights: weight::totals(&rules, &skills, list), skills, rules, servers, server_weights: Vec::new() }
    }

    fn rules(&self, known: &Inventory) -> Vec<Rule> {
        let mut rules: Vec<Rule> = known.rules.iter().map(|known| known.rule.clone()).collect();
        for loaded in &self.loaded {
            let cause = match &loaded.why {
                Why::Start => Cause::Start,
                Why::Read(file) => Cause::Read { file: known.shown(file) },
                Why::Import(parent) => Cause::Named { by: short(parent) },
            };
            match known.rules.iter().position(|rule| rule.file == loaded.file) {
                Some(at) => (rules[at].loaded, rules[at].cause) = (true, Some(cause)),
                None => rules.push(unknown_rule(&loaded.file, cause, known)),
            }
        }
        rules
    }

    fn skills(&self, known: &Inventory, in_session: impl Fn(&crate::KnownSkill) -> bool) -> Vec<Skill> {
        let mut skills: Vec<Skill> = Vec::new();
        for entry in &known.skills {
            let used = self.used.iter().filter(|(name, _)| entry.answers_to(name)).map(|(_, used)| used);
            let (count, cause) =
                used.fold((0, None), |(count, _), used| (count + used.count, Some(used.cause.clone())));
            if count > 0 || in_session(entry) {
                skills.push(Skill { used: count, cause, ..entry.skill.clone() });
            }
        }
        let names = self.skills.iter().chain(self.used.keys());
        for name in names.filter(|name| !known.skills.iter().any(|entry| entry.answers_to(name))) {
            if skills.iter().any(|skill| skill.name == *name) {
                continue;
            }
            let source = match name.split_once(':') {
                Some((plugin, _)) => SkillSource::Plugin { name: plugin.to_string() },
                None => SkillSource::Builtin,
            };
            let used = self.used.get(name);
            skills.push(Skill {
                name: name.clone(),
                text: String::new(),
                source,
                used: used.map_or(0, |used| used.count),
                threads: 0,
                cause: used.map(|used| used.cause.clone()),
                bytes: 0,
            });
        }
        skills
    }
}

/// A file that the inventory does not have, for example a policy of the organization.
fn unknown_rule(file: &Path, cause: Cause, known: &Inventory) -> Rule {
    let (front, bytes) = crate::front::read(file).unwrap_or_default();
    let repo = known.repos.iter().find(|repo| file.starts_with(real(&repo.path)));
    Rule {
        path: known.shown(file),
        title: front.heading.unwrap_or_else(|| short(file)),
        scope: repo.map_or(RuleReach::Everywhere, |repo| RuleReach::Repo { name: repo.name.clone() }),
        bytes,
        loaded: true,
        cause: Some(cause),
    }
}

fn status(text: &str) -> ServerStatus {
    match text {
        "connected" => ServerStatus::Connected,
        "pending" => ServerStatus::Pending,
        "needs-auth" | "needs_auth" => ServerStatus::NeedsAuth,
        "failed" => ServerStatus::Failed { reason: String::new() },
        _ => ServerStatus::Unknown,
    }
}

/// The start of the names of the tools of a server, which is also the rule for all of them. Claude Code replaces each
/// special character of the name by `_`.
pub fn tools_of(server: &str) -> String {
    let safe = |c: char| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' };
    "mcp__".chars().chain(server.chars().map(safe)).collect()
}

fn is_tool_of(tool: &str, server: &str) -> bool {
    tool.strip_prefix(&tools_of(server)).is_some_and(|rest| rest.starts_with("__"))
}

/// The text names the skill. A name that is also a common word needs a mark next to it, because "run the tests" does
/// not name the skill `run`.
fn names(text: &str, skill: &str) -> bool {
    let last = skill.rsplit(':').next().unwrap_or(skill);
    let mut candidates = vec![skill];
    if last != skill {
        candidates.push(last);
    }
    let text = text.to_lowercase();
    candidates.into_iter().any(|name| {
        let name = name.to_lowercase();
        let plain = name.chars().all(char::is_alphabetic);
        !name.is_empty()
            && text.match_indices(&name).any(|(at, _)| {
                let (before, after) = (&text[..at], &text[at + name.len()..]);
                let word = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
                let free = !before.chars().next_back().is_some_and(word) && !after.chars().next().is_some_and(word);
                free && (!plain || marked(before, after))
            })
    })
}

fn marked(before: &str, after: &str) -> bool {
    let line_before = before.rsplit('\n').next().unwrap_or_default();
    let line_after = after.split('\n').next().unwrap_or_default();
    let quotes = ['`', '"', '\'', '*', '«', '“', ':'];
    let opened = line_before.trim_end_matches([' ', '\u{a0}']).ends_with(quotes);
    let closed = line_after.trim_start_matches([' ', '\u{a0}']).starts_with(['`', '"', '\'', '*', '»', '”']);
    let command = line_before.strip_suffix('/').is_some_and(|rest| rest.is_empty() || rest.ends_with([' ', '`', '(']));
    command
        || (opened && closed)
        || line_before.split_whitespace().next_back().is_some_and(is_skill_word)
        || line_after.split_whitespace().next().is_some_and(is_skill_word)
}

fn is_skill_word(word: &str) -> bool {
    ["skill", "skills"].contains(&word.trim_matches(|c: char| !c.is_alphanumeric()))
}

fn head(text: &str) -> &str {
    &text[..text.floor_char_boundary(MAX_SEARCHED)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{inventory, testing::Files};
    use protocol::fixtures::repo;

    fn session(value: serde_json::Value) -> Session {
        serde_json::from_value(value).unwrap()
    }

    fn loaded(file: PathBuf, reason: &str, trigger: Option<PathBuf>) -> InstructionsLoaded {
        InstructionsLoaded {
            file_path: file,
            load_reason: reason.into(),
            trigger_file_path: trigger,
            parent_file_path: None,
            agent_id: None,
        }
    }

    fn setup() -> (Files, Inventory) {
        let dir = Files::new(&[
            ("home/.claude/rules/front.md", "# Front\nFollow the `draw-ui` skill."),
            ("home/.claude/skills/draw-ui/SKILL.md", "---\nname: draw-ui\ndescription: Draws\n---\nbody"),
            ("home/.claude/skills/run/SKILL.md", "---\nname: run\ndescription: Runs\n---\nbody"),
            ("repo/CLAUDE.md", "# Shop\n@docs/more.md"),
            ("repo/docs/more.md", "more"),
            ("repo/web/CLAUDE.md", "# Web"),
            ("repo/web/page.ts", ""),
        ]);
        let known = inventory(&dir.join("home"), &[repo("shop", dir.join("repo"))]);
        (dir, known)
    }

    #[test]
    fn the_cause_of_a_rule_is_the_one_of_claude_code() {
        let (dir, known) = setup();
        let mut tracker = Tracker::default();
        tracker.instructions(&loaded(dir.join("home/.claude/rules/front.md"), "session_start", None));
        tracker.instructions(&loaded(
            dir.join("repo/web/CLAUDE.md"),
            "nested_traversal",
            Some(dir.join("repo/web/page.ts")),
        ));
        let mut import = loaded(dir.join("repo/docs/more.md"), "include", None);
        import.parent_file_path = Some(dir.join("repo/CLAUDE.md"));
        tracker.instructions(&import);
        let rules = tracker.equipment(&known, &[]).rules;
        let cause = |path: &str| rules.iter().find(|rule| rule.path == path).unwrap().cause.clone();
        assert_eq!(cause("~/.claude/rules/front.md"), Some(Cause::Start));
        assert_eq!(cause("web/CLAUDE.md"), Some(Cause::Read { file: "web/page.ts".into() }));
        assert_eq!(cause("docs/more.md"), Some(Cause::Named { by: "repo/CLAUDE.md".into() }));
        assert_eq!(cause("CLAUDE.md"), None);
        tracker.compacted();
        let rules = tracker.equipment(&known, &[]).rules;
        assert_eq!(rules.iter().filter(|rule| rule.loaded).count(), 2);
    }

    #[test]
    fn a_second_load_keeps_the_first_cause_and_a_subagent_does_not_count() {
        let (dir, known) = setup();
        let mut tracker = Tracker::default();
        let file = dir.join("repo/web/CLAUDE.md");
        let mut other = loaded(file.clone(), "session_start", None);
        other.agent_id = Some("a1".into());
        tracker.instructions(&other);
        assert!(tracker.equipment(&known, &[]).rules.iter().all(|rule| !rule.loaded));
        tracker.instructions(&loaded(file.clone(), "nested_traversal", Some(dir.join("repo/web/page.ts"))));
        tracker.instructions(&loaded(file, "compact", None));
        let rules = tracker.equipment(&known, &[]).rules;
        assert_eq!(
            rules.iter().filter_map(|r| r.cause.clone()).collect::<Vec<_>>(),
            [Cause::Read { file: "web/page.ts".into() }]
        );
    }

    #[test]
    fn a_file_out_of_the_inventory_shows_too() {
        let (dir, known) = setup();
        dir.write("policy/CLAUDE.md", "# Policy");
        let mut tracker = Tracker::default();
        tracker.instructions(&loaded(dir.join("policy/CLAUDE.md"), "session_start", None));
        let rules = tracker.equipment(&known, &[]).rules;
        assert_eq!(rules.last().map(|rule| (rule.title.as_str(), rule.loaded)), Some(("Policy", true)));
    }

    #[test]
    fn the_cause_of_a_skill_is_the_message_then_a_rule_then_claude() {
        let (dir, known) = setup();
        let mut tracker = Tracker::default();
        tracker.message("Make the page nicer");
        assert_eq!(tracker.skill("draw-ui"), Cause::Claude);
        tracker.instructions(&loaded(dir.join("home/.claude/rules/front.md"), "session_start", None));
        assert_eq!(tracker.skill("draw-ui"), Cause::Named { by: "front.md".into() });
        tracker.message("Use draw-ui for the page");
        assert_eq!(tracker.skill("draw-ui"), Cause::YourMessage);
        let skills = tracker.equipment(&known, &[]).skills;
        let draw = skills.iter().find(|skill| skill.name == "draw-ui").unwrap();
        assert_eq!((draw.used, draw.cause.clone()), (3, Some(Cause::YourMessage)));
    }

    #[test]
    fn a_common_word_is_not_the_name_of_a_skill() {
        for (text, skill) in [
            ("run the tests", "run"),
            ("The loop: run it again", "run"),
            ("docs/run/file", "run"),
            ("redraw-ui", "draw-ui"),
            ("draw-ui-old", "draw-ui"),
            ("", "run"),
        ] {
            assert!(!names(text, skill), "{text}");
        }
        for (text, skill) in [
            ("/run", "run"),
            ("then /run now", "run"),
            ("use the skill run", "run"),
            ("the run skill", "run"),
            ("charge le skill « run »", "run"),
            ("with `run`", "run"),
            ("Load `writing:simple-french` first", "writing:simple-french"),
            ("Load simple-french first", "writing:simple-french"),
            ("DRAW-UI", "draw-ui"),
        ] {
            assert!(names(text, skill), "{text}");
        }
    }

    #[test]
    fn the_tools_of_a_server_have_its_name_without_the_special_characters() {
        assert_eq!(tools_of("claude.ai Logs"), "mcp__claude_ai_Logs");
        assert_eq!(tools_of("my-server_2"), "mcp__my-server_2");
        assert!(is_tool_of("mcp__claude_ai_Logs__search", "claude.ai Logs"));
        assert!(!is_tool_of("mcp__claude_ai_Logs2__search", "claude.ai Logs"));
    }

    #[test]
    fn servers_with_their_tools_their_calls_and_the_cut() {
        let (_dir, known) = setup();
        let mut tracker = Tracker::default();
        let init = serde_json::json!({
            "mcp_servers": [{"name": "my.logs", "status": "connected"}, {"name": "db", "status": "needs-auth"},
                {"name": "db__v2", "status": "other"}],
            "tools": ["Read", "mcp__my_logs__search", "mcp__my_logs__get", "mcp__db__v2__read"],
        });
        tracker.session(session(init.clone()));
        tracker.tool("mcp__my_logs__search");
        tracker.tool("mcp__db__v2__read");
        tracker.tool("Read");
        tracker.session(session(init));
        tracker.server("db", ServerStatus::Connected, Some(4));
        let servers = tracker.equipment(&known, &["my.logs".into(), "gone".into()]).servers;
        let shown: Vec<_> = servers.iter().map(|s| (s.name.as_str(), s.tools, s.calls, s.on)).collect();
        assert_eq!(
            shown,
            [("my.logs", 2, 1, false), ("db", 4, 0, true), ("db__v2", 1, 1, true), ("gone", 0, 0, false)]
        );
        assert_eq!(servers[1].status, ServerStatus::Connected);
    }

    #[test]
    fn the_session_says_which_skills_exist() {
        let (_dir, known) = setup();
        let mut tracker = Tracker::default();
        assert_eq!(tracker.equipment(&known, &[]).skills.len(), 2);
        tracker.session(session(serde_json::json!({"skills": ["draw-ui", "doctor", "kit:make"]})));
        let equipment = tracker.equipment(&known, &[]);
        let shown: Vec<_> = equipment.skills.iter().map(|s| (s.name.as_str(), s.source.clone())).collect();
        assert_eq!(
            shown,
            [
                ("draw-ui", SkillSource::Me),
                ("doctor", SkillSource::Builtin),
                ("kit:make", SkillSource::Plugin { name: "kit".into() })
            ]
        );
        assert_eq!(equipment.weights.first().map(|w| w.label.as_str()), Some(weight::SKILL_LIST));
    }

    #[test]
    fn the_state_survives_a_save() {
        let (dir, known) = setup();
        let mut tracker = Tracker::default();
        tracker.message("hello");
        tracker.session(session(serde_json::json!({"mcp_servers": [{"name": "logs", "status": "pending"}]})));
        tracker.instructions(&loaded(
            dir.join("repo/web/CLAUDE.md"),
            "nested_traversal",
            Some(dir.join("repo/web/page.ts")),
        ));
        tracker.skill("run");
        let saved = serde_json::to_string(&tracker).unwrap();
        let back: Tracker = serde_json::from_str(&saved).unwrap();
        assert_eq!(back, tracker);
        assert_eq!(back.equipment(&known, &[]), tracker.equipment(&known, &[]));
        assert_eq!(serde_json::from_str::<Tracker>("{}").unwrap(), Tracker::default());
    }
}
