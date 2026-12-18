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
    }
}

/// `muted` are the servers that the user cut for the thread.
pub fn equipment(muted: &[String]) -> Equipment {
    let plugin = |name: &str| SkillSource::Plugin { name: name.into() };
    let skills = [
        ("simple-english", "Docs et commentaires en anglais", plugin("writing"), 3, Some("writing.md")),
        ("docs", "Documents partagés et commentés", plugin("office"), 11, None),
        ("ui-design", "Interfaces, pages et maquettes", SkillSource::Me, 6, None),
        ("simple-french", "Textes internes en français", plugin("writing"), 4, None),
        ("claude-api", "API et SDK de Claude", SkillSource::Builtin, 4, None),
        ("add-a-node", "Ajouter un node et ses tests", SkillSource::Repo { name: "nodes".into() }, 3, None),
        ("dataviz", "Graphiques et tableaux de bord", SkillSource::Builtin, 3, None),
        ("slides", "Présentations au format .pptx", plugin("office"), 2, None),
        ("code-review", "Relire un diff ou une PR", SkillSource::Builtin, 1, None),
        ("update-config", "Réglages, hooks et permissions", SkillSource::Builtin, 1, None),
        ("pdf", "Fichiers PDF", plugin("office"), 0, None),
        ("xlsx", "Fichiers Excel et CSV", plugin("office"), 0, None),
        ("deep-research", "Recherche longue avec sources", SkillSource::Builtin, 0, None),
        ("simplify", "Simplifier le code modifié", SkillSource::Builtin, 0, None),
        ("security-review", "Sécurité de la branche en cours", SkillSource::Builtin, 0, None),
        ("init", "Créer un CLAUDE.md", SkillSource::Builtin, 0, None),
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
        server("charts", ServerStatus::Failed { reason: "connection refused".into() }, 0, 0),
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
                "Textes pour les autres",
                RuleReach::Everywhere,
                2_900,
                true,
                Some(Cause::Start),
            ),
            rule("~/.claude/rules/comments.md", "Commentaires", RuleReach::Everywhere, 2_600, true, Some(Cause::Start)),
            rule(
                "~/.claude/rules/commits.md",
                "Messages de commit",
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
            weight("Outils MCP", tools * 100),
            weight("Liste des skills", 9_800),
            weight("Règles personnelles", 3_900),
            weight("Règles de nodes", 800),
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
