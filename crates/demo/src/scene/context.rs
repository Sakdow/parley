use super::{DAY, MINUTE, ago};
use protocol::*;

pub fn limits() -> Limits {
    let gauge = |percent: f32, resets: i64| Gauge { percent, resets_at: Some(ago(-resets)) };
    let share = |label: &str, percent: f32, advice: &str| Share { label: label.into(), percent, advice: advice.into() };
    Limits {
        five_hours: Some(gauge(20.0, 3 * MINUTE)),
        week: Some(gauge(6.0, 5 * DAY)),
        others: vec![("Fable".into(), gauge(2.0, 5 * DAY))],
        heavy: vec![
            share("long_context", 83.0, ""),
            share("subagent_heavy", 61.0, ""),
            share("long_sessions", 44.0, ""),
            share("mcp_server: forge", 14.0, ""),
            share("mcp_server: logs", 6.0, ""),
        ],
        at: ago(MINUTE),
        ..Limits::default()
    }
}

/// What Claude Code offers, in its order.
pub fn models() -> Vec<ClaudeModel> {
    let model = |value: &str, name: &str, text: &str, resolved: &str, older: bool| ClaudeModel {
        value: value.into(),
        name: name.into(),
        text: text.into(),
        resolved: resolved.into(),
        older,
        efforts: Effort::ALL.into(),
    };
    vec![
        model("opus", "Opus 5.6", "For complex work and everyday tasks", "claude-opus-5-6", false),
        model("claude-opus-5-5", "Opus 5.5", "For complex work and everyday tasks", "claude-opus-5-5", false),
        model("fable", "Fable 5.2", "For your toughest challenges", "claude-fable-5-2", false),
        model("sonnet", "Sonnet 5.6", "Most efficient for simpler tasks", "claude-sonnet-5-6", false),
        model("haiku", "Haiku 5.5", "Fastest for quick answers", "claude-haiku-5-5", false),
        model("claude-fable-5-1", "Fable 5.1", "For your toughest challenges", "claude-fable-5-1", true),
        model("claude-opus-4-8", "Opus 4.8", "For complex work and everyday tasks", "claude-opus-4-8", true),
    ]
}

/// `muted` are the servers that the user cut for the thread. `charts` is the state of one of the servers.
pub fn equipment(muted: &[String], charts: ServerStatus) -> Equipment {
    let plugin = |name: &str| SkillSource::Plugin { name: name.into() };
    let skills = [
        ("simple-english", "Docs and comments in English", plugin("writing"), 3, Some("writing.md")),
        ("docs", "Shared documents with comments", plugin("office"), 11, None),
        ("ui-design", "Interfaces, pages and mockups", SkillSource::Me, 6, None),
        ("simple-french", "Internal texts in French", plugin("writing"), 4, None),
        ("claude-api", "Claude API and SDK", SkillSource::Builtin, 4, None),
        ("add-a-node", "Add a node and its tests", SkillSource::Repo { name: "nodes".into() }, 3, None),
        ("dataviz", "Charts and dashboards", SkillSource::Builtin, 3, None),
        ("slides", "Decks as .pptx", plugin("office"), 2, None),
        ("code-review", "Review a diff or a PR", SkillSource::Builtin, 1, None),
        ("update-config", "Settings, hooks and permissions", SkillSource::Builtin, 1, None),
        ("pdf", "PDF files", plugin("office"), 0, None),
        ("xlsx", "Excel and CSV files", plugin("office"), 0, None),
        ("deep-research", "Long research with sources", SkillSource::Builtin, 0, None),
        ("simplify", "Simplify the changed code", SkillSource::Builtin, 0, None),
        ("security-review", "Security of the current branch", SkillSource::Builtin, 0, None),
        ("init", "Create a CLAUDE.md", SkillSource::Builtin, 0, None),
    ];
    let rule = |path: &str, title: &str, scope: RuleReach, bytes: u32, loaded: bool, cause: Option<Cause>| Rule {
        path: path.into(),
        title: title.into(),
        scope,
        bytes,
        loaded,
        cause,
    };
    let server = |name: &str, status: ServerStatus, tools: u32, calls: u32| Server {
        name: name.into(),
        status,
        tools,
        calls,
        on: !muted.contains(&name.to_string()),
    };
    let servers = vec![
        server("forge", ServerStatus::Connected, 48, 244),
        server("logs", ServerStatus::Connected, 120, 170),
        server("messages", ServerStatus::NeedsAuth, 0, 90),
        server("tickets", ServerStatus::Connected, 31, 77),
        server("charts", charts, 0, 0),
        server("docs", ServerStatus::Connected, 9, 61),
        server("calendar", ServerStatus::Connected, 7, 12),
        server("browser", ServerStatus::Connected, 26, 4),
        server("sheets", ServerStatus::Connected, 12, 2),
        server("slides", ServerStatus::Connected, 8, 0),
    ];
    let tools: u32 = servers.iter().filter(|server| server.on).map(|server| server.tools).sum();
    let weight = |label: &str, tokens: u32| Weight { label: label.into(), tokens };
    let mut server_weights: Vec<Weight> =
        servers.iter().filter(|server| server.on).map(|server| weight(&server.name, server.tools * 100)).collect();
    server_weights.sort_by_key(|weight| std::cmp::Reverse(weight.tokens));
    Equipment {
        skills: skills
            .map(|(name, text, source, threads, by)| Skill {
                name: name.into(),
                text: text.into(),
                source,
                used: u32::from(by.is_some()),
                threads,
                cause: by.map(|by| Cause::Named { by: by.into() }),
                bytes: 20_480,
            })
            .into(),
        rules: vec![
            rule(
                "~/.claude/rules/writing.md",
                "Texts for others",
                RuleReach::Everywhere,
                2_900,
                true,
                Some(Cause::Start),
            ),
            rule("~/.claude/rules/comments.md", "Comments", RuleReach::Everywhere, 2_600, true, Some(Cause::Start)),
            rule(
                "~/.claude/rules/commits.md",
                "Commit messages",
                RuleReach::Everywhere,
                2_500,
                true,
                Some(Cause::Start),
            ),
            rule(
                "CLAUDE.md",
                "nodes",
                RuleReach::Repo { name: "nodes".into() },
                1_900,
                true,
                Some(Cause::Read { file: "search/db.ts".into() }),
            ),
            rule(
                ".claude/rules/songs.md",
                "Songs",
                RuleReach::Paths { repo: "nodes".into(), globs: vec!["songs/**".into()] },
                400,
                false,
                None,
            ),
        ],
        servers,
        weights: vec![
            weight("MCP tools", tools * 100),
            weight("Skill list", 9_800),
            weight("Personal rules", 3_900),
            weight("Rules of nodes", 800),
        ],
        server_weights,
    }
}

pub fn folder(repo: RepoId, folder: String) -> FolderContext {
    let layer = |kind: LayerKind, paths: &[&str], bytes: u32, decision: Option<&str>| Layer {
        kind,
        paths: paths.iter().map(|p| (*p).to_string()).collect(),
        bytes,
        decision: decision.map(DecisionId::from),
    };
    let mut layers = vec![
        layer(LayerKind::Personal, &["writing.md", "comments.md", "commits.md"], 8_000, None),
        layer(LayerKind::Repo, &["CLAUDE.md"], 1_900, folder.starts_with("tables").then_some("dec_stale")),
    ];
    if folder.starts_with("search") {
        layers.push(layer(LayerKind::Proposed, &[".claude/rules/search.md"], 400, Some("dec_rule")));
    }
    if folder.starts_with("songs") {
        layers.push(layer(
            LayerKind::Pattern { globs: vec!["songs/**".into()] },
            &[".claude/rules/songs.md"],
            400,
            None,
        ));
    }
    FolderContext { repo, folder, layers }
}
