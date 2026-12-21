//! What the tray shows, from the answer of the engine and the words of the filter.

use crate::{overlays::lookup, words};
use protocol::{
    Cause, ContextFill, Decision, DecisionId, DecisionKind, Equipment, RepoId, Rule, RuleReach, Server, ServerStatus,
    Share, Skill,
};
use ui::prelude::SharedString;

/// The servers on the screen before "more".
pub const SHORT: usize = 7;
/// More personal rules than this are one row that opens.
const ALONE: usize = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    Used,
    Never,
}

impl Kind {
    pub const ALL: [(Self, &'static str); 3] = [(Self::All, "All"), (Self::Used, "Used"), (Self::Never, "Never")];

    fn takes(self, skill: &Skill) -> bool {
        let used = skill.used > 0 || skill.threads > 0;
        match self {
            Self::All => true,
            Self::Used => used,
            Self::Never => !used,
        }
    }
}

pub fn counts(skills: &[Skill]) -> [usize; 3] {
    Kind::ALL.map(|(kind, _)| skills.iter().filter(|skill| kind.takes(skill)).count())
}

#[derive(Debug, PartialEq)]
pub enum Entry {
    Title { text: &'static str, end: String },
    Skill(SkillRow),
}

#[derive(Debug, PartialEq)]
pub struct SkillRow {
    pub name: SharedString,
    pub detail: SharedString,
    pub end: String,
    /// Claude loaded it in this thread.
    pub loaded: bool,
}

/// The size of a text in the context. The engine does not know it for the skills of Claude Code.
fn weight(bytes: u32) -> String {
    if bytes == 0 { String::new() } else { words::bytes(bytes.into()) }
}

fn cause(cause: &Cause) -> String {
    match cause {
        Cause::Start => "loaded at start".into(),
        Cause::Read { file } => format!("loaded with {}", words::file_name(file)),
        Cause::Named { by } => format!("cited by {}", words::file_name(by)),
        Cause::YourMessage => "in your message".into(),
        Cause::Claude => "picked by Claude".into(),
    }
}

pub fn skills(skills: &[Skill], kind: Kind, filter: &str) -> Vec<Entry> {
    let found = skills.iter().filter(|skill| kind.takes(skill)).filter(|skill| {
        let why = skill.cause.as_ref().map(cause).unwrap_or_default();
        let text = format!("{} {} {why}", skill.name, skill.text);
        lookup::rank(&text, filter).is_some()
    });
    let (loaded, mut others): (Vec<_>, Vec<_>) = found.partition(|skill| skill.cause.is_some());
    others.sort_by_key(|skill| std::cmp::Reverse(skill.threads));
    let mut entries = Vec::new();
    if !loaded.is_empty() {
        let bytes = loaded.iter().map(|skill| skill.bytes).sum();
        entries.push(Entry::Title { text: "Skills loaded in this thread", end: weight(bytes) });
        entries.extend(loaded.into_iter().map(|skill| {
            Entry::Skill(SkillRow {
                name: skill.name.clone().into(),
                detail: skill.cause.as_ref().map(cause).unwrap_or_default().into(),
                end: weight(skill.bytes),
                loaded: true,
            })
        }));
    }
    if !others.is_empty() {
        let end = if others[0].threads > 0 { "threads" } else { "" };
        entries.push(Entry::Title { text: "Available", end: end.into() });
        entries.extend(others.into_iter().map(|skill| {
            Entry::Skill(SkillRow {
                name: skill.name.clone().into(),
                detail: skill.text.clone().into(),
                end: if skill.threads > 0 { skill.threads.to_string() } else { String::new() },
                loaded: false,
            })
        }));
    }
    entries
}

/// Where the text of a rule opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A rule that waits for the answer of the user.
    Proposed(DecisionId),
    Repo {
        repo: RepoId,
        path: String,
    },
    /// A file outside the repositories. The system opens it.
    Disk(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct RuleRow {
    pub name: String,
    pub detail: String,
    pub end: String,
    pub source: Source,
}

#[derive(Debug, Default, PartialEq)]
pub struct Rules {
    pub proposed: Vec<RuleRow>,
    /// The rules of the user. They are one row if there are many.
    pub mine: Vec<RuleRow>,
    pub mine_bytes: u32,
    pub repo: Vec<RuleRow>,
    /// Rules that Claude reads only with some files.
    pub later: Vec<RuleRow>,
    pub total: u32,
}

impl Rules {
    pub fn is_grouped(&self) -> bool {
        self.mine.len() > ALONE
    }

    /// Claude read one in this thread, or proposes one.
    pub fn is_read(&self) -> bool {
        !(self.proposed.is_empty() && self.mine.is_empty() && self.repo.is_empty())
    }
}

pub fn rules<'a>(
    rules: &[Rule],
    proposed: impl Iterator<Item = (&'a Decision, Option<&'a str>)>,
    repo: impl Fn(&str) -> Option<RepoId>,
    filter: &str,
) -> Rules {
    let takes = |row: &RuleRow| lookup::rank(&format!("{} {}", row.name, row.detail), filter).is_some();
    let mut out = Rules::default();
    let proposed = proposed.filter_map(|(decision, owner)| match &decision.kind {
        DecisionKind::Rule(rule) => Some(RuleRow {
            name: [owner.unwrap_or_default(), &rule.folder].join("/").trim_matches('/').to_string(),
            detail: String::new(),
            end: "proposed".into(),
            source: Source::Proposed(decision.id.clone()),
        }),
        _ => None,
    });
    out.proposed = proposed.filter(takes).collect();
    for rule in rules {
        let (owner, reach) = match &rule.scope {
            RuleReach::Everywhere => (None, String::new()),
            RuleReach::Repo { name } => (Some(name), format!("for {name}")),
            RuleReach::Paths { repo, globs } => (Some(repo), globs.join(", ")),
        };
        let source = match owner.and_then(|name| repo(name)) {
            Some(repo) => Source::Repo { repo, path: rule.path.clone() },
            None => Source::Disk(rule.path.clone()),
        };
        let file = words::file_name(&rule.path);
        let name = match owner {
            // `CLAUDE.md` alone does not say which one it is.
            Some(owner) if file == rule.path => format!("{owner}/{file}"),
            _ => file.to_string(),
        };
        let row = RuleRow {
            name,
            detail: rule.cause.as_ref().filter(|_| rule.loaded).map(cause).unwrap_or(reach),
            end: weight(rule.bytes),
            source,
        };
        if !takes(&row) {
            continue;
        }
        if !rule.loaded {
            out.later.push(row);
            continue;
        }
        out.total += rule.bytes;
        if owner.is_some() {
            out.repo.push(row);
        } else {
            out.mine_bytes += rule.bytes;
            out.mine.push(row);
        }
    }
    out
}

#[derive(Debug, PartialEq)]
pub struct ServerRow {
    pub name: SharedString,
    pub calls: String,
    /// Its part of the limits of the week.
    pub share: String,
    pub on: bool,
    pub fix: Option<Fix>,
}

/// Why a server does not work, and the command that repairs it or tells more.
#[derive(Debug, PartialEq)]
pub struct Fix {
    /// The server waits for a sign-in. One command connects all of them.
    pub signed_out: bool,
    pub problem: String,
    pub command: String,
}

pub const SIGN_IN: &str = "claude /mcp";

fn fix(server: &Server) -> Option<Fix> {
    match &server.status {
        ServerStatus::NeedsAuth => {
            Some(Fix { signed_out: true, problem: "Signed out".into(), command: SIGN_IN.into() })
        }
        ServerStatus::Failed { reason } => Some(Fix {
            signed_out: false,
            problem: format!("Failed to start: {reason}"),
            command: format!("claude mcp get {}", server.name),
        }),
        _ => None,
    }
}

pub fn servers(servers: &[Server], muted: &[String], heavy: &[Share], filter: &str) -> Vec<ServerRow> {
    let rows = servers.iter().filter(|server| lookup::rank(&server.name, filter).is_some()).map(|server| {
        let on = !muted.contains(&server.name);
        let key = format!("mcp_server: {}", server.name);
        let share = heavy.iter().find(|share| share.label == key);
        ServerRow {
            name: server.name.clone().into(),
            calls: match (&server.status, server.calls) {
                (ServerStatus::Pending, _) => "starting…".into(),
                (_, 0) => String::new(),
                (_, calls) => words::count(calls as usize, "call"),
            },
            share: share.map(|share| format!("{:.0}%", share.percent)).unwrap_or_default(),
            on,
            // A server that is off cannot fail in this thread.
            fix: fix(server).filter(|_| on),
        }
    });
    rows.collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub label: SharedString,
    pub tokens: u32,
    pub mark: Mark,
}

/// The color of a part, the same in the bar and before its name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A source of Claude Code, in one of the five hues. The second part of a source is lighter.
    Source { hue: usize, light: bool },
    /// A part that Claude Code does not name, in the hue of its name.
    Named,
    /// What the messages take. A new thread removes it.
    Talk,
}

impl Part {
    pub fn is_talk(&self) -> bool {
        self.mark == Mark::Talk
    }
}

/// What Claude Code calls the messages in its list of weights.
const MESSAGES: &str = "messages";

/// The parts of the context, then the place that the messages take.
pub fn parts(equipment: &Equipment, fill: Option<ContextFill>) -> Vec<Part> {
    let (said, fixed): (Vec<_>, Vec<_>) = equipment.weights.iter().partition(|weight| weight.label == MESSAGES);
    let sum: u32 = fixed.iter().map(|weight| weight.tokens).sum();
    let rest = fill.map_or(0, |fill| fill.used.saturating_sub(sum));
    let talk = said.first().map_or(rest, |weight| weight.tokens);
    let weights = fixed.iter().map(|weight| (part_name(&weight.label), weight.tokens, mark_of(&weight.label)));
    let all = weights.chain([("Conversation".into(), talk, Mark::Talk)]).filter(|(_, tokens, _)| *tokens > 0);
    all.map(|(label, tokens, mark)| Part { label, tokens, mark }).collect()
}

fn mark_of(label: &str) -> Mark {
    let (hue, light) = match label {
        "system_tools" | "system_tools_deferred" => (0, false),
        "system_prompt" => (0, true),
        "skills" | "slash_commands" => (1, false),
        "custom_agents" | "agents" => (2, false),
        "mcp_tools" | "mcp_tools_deferred" => (3, false),
        "mcp_instructions" => (3, true),
        "memory_files" => (4, false),
        _ => return Mark::Named,
    };
    Mark::Source { hue, light }
}

/// The words for a category of Claude Code. The estimates of the app have their words already.
fn part_name(label: &str) -> SharedString {
    match label {
        "system_prompt" => "Claude Code prompt".into(),
        "system_tools" | "system_tools_deferred" => "Claude Code tools".into(),
        "mcp_tools" | "mcp_tools_deferred" => "MCP tools".into(),
        "mcp_instructions" => "MCP instructions".into(),
        "memory_files" => "Rules".into(),
        "skills" | "slash_commands" => "Skills".into(),
        "custom_agents" | "agents" => "Agents".into(),
        other => other.replace('_', " ").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{SkillSource, Weight};

    fn skill(name: &str, threads: u32, cause: Option<Cause>) -> Skill {
        Skill {
            name: name.into(),
            text: "Écrire un texte".into(),
            source: SkillSource::Me,
            used: u32::from(cause.is_some()),
            threads,
            cause,
            bytes: 2_000,
        }
    }

    fn names(entries: &[Entry]) -> Vec<String> {
        let name = |entry: &Entry| match entry {
            Entry::Title { text, .. } => format!("# {text}"),
            Entry::Skill(row) => row.name.to_string(),
        };
        entries.iter().map(name).collect()
    }

    #[test]
    fn the_skills_of_the_thread_come_first_then_the_most_used() {
        let known = [
            skill("rare", 1, None),
            skill("often", 8, None),
            skill("here", 2, Some(Cause::Named { by: "a/b.md".into() })),
        ];
        let all = skills(&known, Kind::All, "");
        assert_eq!(names(&all), ["# Skills loaded in this thread", "here", "# Available", "often", "rare"]);
        let Entry::Skill(here) = &all[1] else { panic!() };
        assert_eq!(here.detail.as_ref(), "cited by b.md");
        assert_eq!(names(&skills(&known, Kind::All, "RAR")), ["# Available", "rare"]);
        assert_eq!(names(&skills(&known, Kind::All, "ecrire often")), ["# Available", "often"]);
    }

    #[test]
    fn the_kinds_separate_what_was_never_used() {
        let known = [skill("new", 0, None), skill("often", 8, None), skill("here", 0, Some(Cause::Claude))];
        assert_eq!(counts(&known), [3, 2, 1]);
        assert_eq!(names(&skills(&known, Kind::Never, "")), ["# Available", "new"]);
    }

    fn rule(path: &str, scope: RuleReach, loaded: bool) -> Rule {
        Rule { path: path.into(), title: "x".into(), scope, bytes: 100, loaded, cause: loaded.then_some(Cause::Start) }
    }

    #[test]
    fn a_rule_opens_in_its_repository_or_on_the_disk() {
        let repo = |name: &str| (name == "shop").then(|| RepoId::from("repo_shop"));
        let known = [
            rule("~/.claude/rules/me.md", RuleReach::Everywhere, true),
            rule("CLAUDE.md", RuleReach::Repo { name: "shop".into() }, true),
            rule("api/CLAUDE.md", RuleReach::Paths { repo: "shop".into(), globs: vec!["api/**".into()] }, false),
        ];
        let all = rules(&known, [].into_iter(), repo, "");
        assert_eq!((all.total, all.mine_bytes), (200, 100));
        assert_eq!(all.mine[0].source, Source::Disk("~/.claude/rules/me.md".into()));
        assert_eq!(all.repo[0].name, "shop/CLAUDE.md");
        assert_eq!(all.repo[0].source, Source::Repo { repo: "repo_shop".into(), path: "CLAUDE.md".into() });
        assert_eq!(all.later[0].detail, "api/**");
    }

    #[test]
    fn a_muted_server_has_no_problem() {
        let server = |name: &str, status| Server { name: name.into(), status, tools: 1, calls: 1, on: true };
        let known = [server("a", ServerStatus::NeedsAuth), server("b", ServerStatus::Failed { reason: "x".into() })];
        let share = Share { label: "mcp_server: b".into(), percent: 7.2, advice: String::new() };
        let rows = servers(&known, &["a".into()], &[share], "");
        assert_eq!((rows[0].on, rows[0].fix.is_some(), rows[0].calls.as_str()), (false, false, "1 call"));
        assert_eq!((rows[1].on, rows[1].share.as_str()), (true, "7%"));
        assert_eq!(rows[1].fix.as_ref().unwrap().command, "claude mcp get b");
    }

    #[test]
    fn the_conversation_is_what_remains() {
        let equipment =
            Equipment { weights: vec![Weight { label: "Règles".into(), tokens: 300 }], ..Equipment::default() };
        let parts = parts(&equipment, Some(ContextFill { used: 1_000, size: 2_000 }));
        assert_eq!(
            parts.iter().map(|part| (part.tokens, part.is_talk())).collect::<Vec<_>>(),
            [(300, false), (700, true)]
        );
        assert_eq!(super::parts(&equipment, Some(ContextFill { used: 100, size: 2_000 })).len(), 1);
    }

    #[test]
    fn the_weights_of_claude_code_have_words_and_its_messages_are_the_conversation() {
        let weight = |label: &str, tokens| Weight { label: label.into(), tokens };
        let weights = vec![weight("messages", 500), weight("system_tools", 300), weight("new_thing", 50)];
        let equipment = Equipment { weights, ..Equipment::default() };
        let parts = parts(&equipment, Some(ContextFill { used: 900, size: 2_000 }));
        let names: Vec<_> = parts.iter().map(|part| (part.label.as_ref(), part.tokens, part.mark)).collect();
        let tools = Mark::Source { hue: 0, light: false };
        assert_eq!(
            names,
            [("Claude Code tools", 300, tools), ("new thing", 50, Mark::Named), ("Conversation", 500, Mark::Talk)]
        );
    }
}
