//! The life of one thread on a real Git repository, through the public functions only.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use context::{Tracker, folder_context, health, inventory, marks, rule};
use protocol::{
    Cause, DecisionKind, Finding, LayerKind, ProposedRule, Repo, RuleMark, ServerStatus, Timestamp, fixtures,
};
use serde_json::json;
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

struct World {
    dir: TempDir,
    repo: Repo,
}

impl World {
    /// `None` if the machine has no `git`.
    fn new() -> Option<Self> {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("shop");
        let world = Self { repo: fixtures::repo("shop", &root), dir };
        for (path, text) in [
            ("home/.claude/CLAUDE.md", "Write short answers. Use the brief skill."),
            ("home/.claude/skills/brief/SKILL.md", "---\nname: brief\ndescription: Short answers\n---\nBody"),
            ("shop/CLAUDE.md", "# Shop\n\nRun `npm run test`. The client is in `src/api/client.ts`.\n@docs/style.md\n"),
            ("shop/docs/style.md", "Two spaces."),
            ("shop/.claude/rules/api.md", "---\npaths: \"src/api/**\"\n---\nKeep the types."),
            ("shop/.claude/commands/release.md", "---\ndescription: Make a release\n---\nGo"),
            ("shop/.gitignore", "dist/\n"),
            ("shop/dist/old.js", ""),
            ("shop/package.json", r#"{"scripts":{"build":"x"}}"#),
            ("shop/src/api/client.ts", ""),
            ("shop/src/web/CLAUDE.md", "The pages."),
            ("shop/src/web/page.ts", ""),
        ] {
            let path = world.dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let mut git = Command::new("git");
        git.args(["init", "-q"]).arg(&root).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        let ready = git.status().is_ok_and(|status| status.success());
        if !ready {
            eprintln!("skipped: git is not on this machine");
        }
        ready.then_some(world)
    }

    fn home(&self) -> std::path::PathBuf {
        self.dir.path().join("home")
    }

    fn file(&self, path: &str) -> std::path::PathBuf {
        self.repo.path.join(path)
    }
}

fn whole(world: &World) -> context::Tree {
    context::Tree::read(&world.repo.path, "")
}

fn hook(file: &Path, reason: &str, trigger: Option<&Path>) -> context::InstructionsLoaded {
    serde_json::from_value(json!({
        "hook_event_name": "InstructionsLoaded",
        "file_path": file,
        "memory_type": "Project",
        "load_reason": reason,
        "trigger_file_path": trigger,
    }))
    .unwrap()
}

#[test]
fn the_equipment_follows_the_facts_of_the_thread() {
    let Some(world) = World::new() else { return };
    let mut tracker = Tracker::default();
    tracker.session(
        serde_json::from_value(json!({
            "type": "system", "subtype": "init",
            "mcp_servers": [{"name": "tickets", "status": "connected"}, {"name": "chat", "status": "failed"}],
            "tools": ["Read", "mcp__tickets__search", "mcp__tickets__get"],
            "skills": ["brief", "release"],
        }))
        .unwrap(),
    );
    tracker.message("Fix the client, then use the release skill");
    tracker.instructions(&hook(&world.home().join(".claude/CLAUDE.md"), "session_start", None));
    tracker.instructions(&hook(&world.file("CLAUDE.md"), "session_start", None));
    let client = world.file("src/api/client.ts");
    tracker.instructions(&hook(&world.file(".claude/rules/api.md"), "path_glob_match", Some(&client)));
    assert_eq!(tracker.skill("release"), Cause::YourMessage);
    assert!(matches!(tracker.skill("brief"), Cause::Named { by } if by.ends_with("CLAUDE.md")));
    tracker.tool("mcp__tickets__search");

    let saved = serde_json::to_string(&tracker).unwrap();
    let tracker: Tracker = serde_json::from_str(&saved).unwrap();
    let known = inventory(&world.home(), std::slice::from_ref(&world.repo));
    let equipment = tracker.equipment(&known, &[]);

    let skill = |name: &str| equipment.skills.iter().find(|skill| skill.name == name).unwrap();
    assert_eq!((skill("release").used, skill("brief").used), (1, 1));
    let rule = |path: &str| equipment.rules.iter().find(|rule| rule.path == path).unwrap();
    assert_eq!(rule("CLAUDE.md").cause, Some(Cause::Start));
    assert!(
        matches!(&rule(".claude/rules/api.md").cause, Some(Cause::Read { file }) if file.ends_with("src/api/client.ts"))
    );
    assert!(!rule("src/web/CLAUDE.md").loaded);
    let tickets = equipment.servers.iter().find(|server| server.name == "tickets").unwrap();
    assert_eq!((tickets.tools, tickets.calls), (2, 1));
    assert!(equipment.servers.iter().any(|server| server.name == "chat" && server.status != ServerStatus::Connected));
    assert!(equipment.weights.windows(2).all(|pair| pair[0].tokens >= pair[1].tokens));
}

#[test]
fn a_proposed_rule_becomes_a_rule_of_its_folder() {
    let Some(world) = World::new() else { return };
    let proposal = ProposedRule {
        repo: world.repo.id.clone(),
        folder: "src/web".into(),
        path: ".claude/rules/web.md".into(),
        text: "Use the shared button.".into(),
        reason: "Said two times".into(),
        covers: 1,
    };
    let thread = fixtures::thread("t");
    let mut open = fixtures::decision("d", &thread);
    open.kind = DecisionKind::Rule(proposal.clone());
    let open = [open];
    let home = world.home();

    let before = folder_context(&home, &world.repo, "src/web", &open, &whole(&world));
    assert!(before.layers.iter().any(|layer| layer.kind == LayerKind::Proposed && layer.decision.is_some()));
    assert_eq!(marks(&home, &world.repo, &open, &whole(&world))["src/web"], RuleMark::Waiting);
    assert_eq!(marks(&home, &world.repo, &open, &whole(&world))["src/api"], RuleMark::Covered);

    let preview = rule::preview(&proposal, &world.repo, &home).unwrap();
    assert!(preview.base.is_none() && !preview.file.exists());
    let file = rule::write(&proposal, &world.repo, &home, None).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), preview.text);
    assert!(matches!(rule::write(&proposal, &world.repo, &home, None), Err(rule::RuleError::Exists(_))));
    let changed = ProposedRule { text: "Use the new button.".into(), ..proposal };
    let base = rule::preview(&changed, &world.repo, &home).unwrap().base;
    rule::write(&changed, &world.repo, &home, base.as_deref()).unwrap();

    let globs = rule::globs(&fs::read_to_string(&file).unwrap());
    assert_eq!(rule::covered(&world.repo.path, &globs).count, 2);
    let after = folder_context(&home, &world.repo, "src/web", &[], &whole(&world));
    let has = |path: &str| after.layers.iter().any(|layer| layer.paths.iter().any(|known| known == path));
    assert!(has(".claude/rules/web.md") && has("src/web/CLAUDE.md") && !has(".claude/rules/api.md"));
}

#[test]
fn the_health_check_sees_what_changed_since_the_rule() {
    let Some(world) = World::new() else { return };
    let check = || health::check(&world.home(), &world.repo, &health::History::default());
    let first: Vec<Finding> = check().into_iter().map(|line| line.finding).collect();
    assert_eq!(first, [Finding::MissingCommand { name: "npm run test".into() }]);

    fs::rename(world.file("src/api/client.ts"), world.file("src/api/http.ts")).unwrap();
    fs::write(world.file("package.json"), r#"{"scripts":{"test":"x"}}"#).unwrap();
    let second = check();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].finding, Finding::MissingFile { name: "src/api/client.ts".into() });
    assert_eq!((second[0].path.as_str(), second[0].line), ("CLAUDE.md", 3));

    let history = health::History { sessions: 40, now: Timestamp(i64::MAX / 2), ..Default::default() };
    let unused = health::check(&world.home(), &world.repo, &history);
    let never: Vec<&str> = unused
        .iter()
        .filter(|line| matches!(line.finding, Finding::NeverLoaded { .. }))
        .map(|line| line.path.as_str())
        .collect();
    assert_eq!(never, [".claude/rules/api.md", "src/web/CLAUDE.md"]);
}
