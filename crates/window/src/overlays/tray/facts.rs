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
pub struct SkillRow {
    pub name: SharedString,
    /// Why Claude read it. Empty if it did not.
    pub why: SharedString,
    pub detail: SharedString,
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

/// The skills that Claude read in the thread, then the others, the most used first.
pub fn skills(skills: &[Skill], kind: Kind, filter: &str) -> Vec<SkillRow> {
    let found = skills.iter().filter(|skill| kind.takes(skill)).filter(|skill| {
        let why = skill.cause.as_ref().map(cause).unwrap_or_default();
        let text = format!("{} {} {why}", skill.name, skill.text);
        lookup::rank(&text, filter).is_some()
    });
    let (loaded, mut others): (Vec<_>, Vec<_>) = found.partition(|skill| skill.cause.is_some());
    others.sort_by_key(|skill| std::cmp::Reverse(skill.threads));
    let row = |skill: &Skill| SkillRow {
        name: skill.name.clone().into(),
        why: skill.cause.as_ref().map(cause).unwrap_or_default().into(),
        detail: words::join([skill.text.clone(), weight(skill.bytes)].into_iter().filter(|text| !text.is_empty()))
            .into(),
        loaded: skill.cause.is_some(),
    };
    loaded.into_iter().chain(others).map(row).collect()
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
    /// The files that it covers.
    pub place: String,
    /// Why Claude read it, and its size.
    pub detail: String,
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
) -> Rules {
    let mut out = Rules::default();
    let proposed = proposed.filter_map(|(decision, owner)| match &decision.kind {
        DecisionKind::Rule(rule) => Some(RuleRow {
            name: "Claude proposes a rule".into(),
            place: String::new(),
            detail: [owner.unwrap_or_default(), &rule.folder].join("/").trim_matches('/').to_string(),
            source: Source::Proposed(decision.id.clone()),
        }),
        _ => None,
    });
    out.proposed = proposed.collect();
    for rule in rules {
        let (owner, place) = match &rule.scope {
            RuleReach::Everywhere => (None, "All repos".into()),
            RuleReach::Repo { name } => (Some(name), name.clone()),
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
            place,
            detail: words::join(
                [rule.cause.as_ref().filter(|_| rule.loaded).map(cause).unwrap_or_default(), weight(rule.bytes)]
                    .into_iter()
                    .filter(|text| !text.is_empty()),
            ),
            source,
        };
        if !rule.loaded {
            out.later.push(row);
            continue;
        }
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

/// Whether a thread and the new ones start with other servers off.
pub fn differ(here: &[String], others: &[String]) -> bool {
    here.len() != others.len() || here.iter().any(|server| !others.contains(server))
}

pub fn servers(servers: &[Server], muted: &[String], heavy: &[Share]) -> Vec<ServerRow> {
    let rows = servers.iter().map(|server| {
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

/// A part of the context, in the order of the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: &'static str,
    pub tokens: u32,
    /// What it holds, with the size of each piece.
    pub detail: String,
}

/// What Claude Code calls the messages in its list of weights.
const MESSAGES: &str = "messages";
/// The parts of the bar. Only the first one goes away in a new thread.
const PARTS: [&str; 3] = ["The conversation", "Rules and skills", "Tools"];

/// What the messages take, then what Claude reads at each message.
pub fn parts(equipment: &Equipment, fill: Option<ContextFill>) -> Vec<Part> {
    let (said, fixed): (Vec<_>, Vec<_>) = equipment.weights.iter().partition(|weight| weight.label == MESSAGES);
    let sum: u32 = fixed.iter().map(|weight| weight.tokens).sum();
    let rest = fill.map_or(0, |fill| fill.used.saturating_sub(sum));
    let talk = said.first().map_or(rest, |weight| weight.tokens);
    let mut parts = PARTS.map(|name| Part { name, tokens: 0, detail: String::new() });
    (parts[0].tokens, parts[0].detail) = (talk, tokens(talk));
    for weight in fixed.iter().filter(|weight| weight.tokens > 0) {
        let part = if is_tool(&weight.label) { &mut parts[2] } else { &mut parts[1] };
        part.tokens += weight.tokens;
        let piece = format!("{} {}", part_name(&weight.label), tokens(weight.tokens));
        part.detail = if part.detail.is_empty() { piece } else { format!("{}, {piece}", part.detail) };
    }
    parts.into_iter().filter(|part| part.tokens > 0).collect()
}

fn tokens(count: u32) -> String {
    format!("{} tokens", words::thousands(count.into()))
}

/// The instructions of Claude Code and of the servers go with the tools.
fn is_tool(label: &str) -> bool {
    label.starts_with("system_") || label.starts_with("mcp_")
}

/// A share of the context in words. A part that Claude reads is never `0%`.
pub fn share(tokens: u32, size: u32) -> String {
    let percent = (f64::from(tokens) * 100. / f64::from(size.max(1))).round();
    if percent < 1. { "<1%".into() } else { format!("{percent:.0}%") }
}

/// The words for a category of Claude Code. The estimates of the app have their words already.
fn part_name(label: &str) -> String {
    match label {
        "system_prompt" => "Claude Code prompt".into(),
        "system_tools" | "system_tools_deferred" => "Claude Code tools".into(),
        "mcp_tools" | "mcp_tools_deferred" => "MCP tools".into(),
        "mcp_instructions" => "MCP instructions".into(),
        "memory_files" => "Rules".into(),
        "skills" | "slash_commands" => "Skills".into(),
        "custom_agents" | "agents" => "Agents".into(),
        other => other.replace('_', " "),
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

    fn names(rows: &[SkillRow]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_ref()).collect()
    }

    #[test]
    fn the_skills_of_the_thread_come_first_then_the_most_used() {
        let known = [
            skill("rare", 1, None),
            skill("often", 8, None),
            skill("here", 2, Some(Cause::Named { by: "a/b.md".into() })),
        ];
        let all = skills(&known, Kind::All, "");
        assert_eq!(names(&all), ["here", "often", "rare"]);
        assert_eq!((all[0].why.as_ref(), all[0].loaded, all[1].loaded), ("cited by b.md", true, false));
        assert_eq!(names(&skills(&known, Kind::All, "RAR")), ["rare"]);
        assert_eq!(names(&skills(&known, Kind::All, "ecrire often")), ["often"]);
    }

    #[test]
    fn the_kinds_separate_what_was_never_used() {
        let known = [skill("new", 0, None), skill("often", 8, None), skill("here", 0, Some(Cause::Claude))];
        assert_eq!(counts(&known), [3, 2, 1]);
        assert_eq!(names(&skills(&known, Kind::Never, "")), ["new"]);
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
        let all = rules(&known, [].into_iter(), repo);
        assert_eq!((all.mine_bytes, all.mine[0].place.as_str()), (100, "All repos"));
        assert_eq!(all.mine[0].source, Source::Disk("~/.claude/rules/me.md".into()));
        assert_eq!(all.repo[0].name, "shop/CLAUDE.md");
        assert_eq!(all.repo[0].source, Source::Repo { repo: "repo_shop".into(), path: "CLAUDE.md".into() });
        assert_eq!(all.later[0].place, "api/**");
    }

    #[test]
    fn a_muted_server_has_no_problem() {
        let server = |name: &str, status| Server { name: name.into(), status, tools: 1, calls: 1, on: true };
        let known = [server("a", ServerStatus::NeedsAuth), server("b", ServerStatus::Failed { reason: "x".into() })];
        let share = Share { label: "mcp_server: b".into(), percent: 7.2, advice: String::new() };
        let rows = servers(&known, &["a".into()], &[share]);
        assert_eq!((rows[0].on, rows[0].fix.is_some(), rows[0].calls.as_str()), (false, false, "1 call"));
        assert_eq!((rows[1].on, rows[1].share.as_str()), (true, "7%"));
        assert_eq!(rows[1].fix.as_ref().unwrap().command, "claude mcp get b");
    }

    #[test]
    fn the_conversation_is_what_remains() {
        let equipment =
            Equipment { weights: vec![Weight { label: "Règles".into(), tokens: 300 }], ..Equipment::default() };
        let parts = parts(&equipment, Some(ContextFill { used: 1_000, size: 2_000 }));
        let known: Vec<_> = parts.iter().map(|part| (part.name, part.tokens)).collect();
        assert_eq!(known, [("The conversation", 700), ("Rules and skills", 300)]);
        assert_eq!(super::parts(&equipment, Some(ContextFill { used: 100, size: 2_000 })).len(), 1);
    }

    #[test]
    fn the_weights_of_claude_code_have_words_and_its_messages_are_the_conversation() {
        let weight = |label: &str, tokens| Weight { label: label.into(), tokens };
        let mut weights = vec![weight("messages", 500), weight("system_tools", 300)];
        weights.extend([weight("mcp_tools", 40), weight("new_thing", 50)]);
        let equipment = Equipment { weights, ..Equipment::default() };
        let parts = parts(&equipment, Some(ContextFill { used: 900, size: 2_000 }));
        let names: Vec<_> = parts.iter().map(|part| (part.name, part.tokens, part.detail.as_str())).collect();
        let tools = "Claude Code tools 300 tokens, MCP tools 40 tokens";
        let rules = "new thing 50 tokens";
        let expected =
            [("The conversation", 500, "500 tokens"), ("Rules and skills", 50, rules), ("Tools", 340, tools)];
        assert_eq!(names, expected);
    }

    #[test]
    fn a_small_part_is_never_nothing() {
        assert_eq!([share(1, 1_000), share(145, 1_000), share(1_000, 1_000)], ["<1%", "15%", "100%"]);
    }
}
