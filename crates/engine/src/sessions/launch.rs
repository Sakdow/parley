//! How a `claude` process starts for a thread.

use crate::{Engine, brief, failed, forge, works};
use claude::{APP_SERVER, ASK_TOOL, Launch, WRITERS};
use core_logic::tools;
use prompts::Values;
use protocol::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The bridge reads this variable to say which thread calls it.
pub const THREAD_VARIABLE: &str = "APP_THREAD";
/// Gives the task tools of Claude Code to every model.
const TASKS_VARIABLE: &str = "CLAUDE_CODE_ENABLE_TODO_TOOLS";
/// Claude Code reads the rules (`CLAUDE.md`, `.claude/rules`) of the folders of `--add-dir` only with this variable.
const RULES_VARIABLE: &str = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD";
/// How long the first turn of a process waits for the MCP servers. Without it, a turn starts before the connectors of
/// claude.ai answer, and Claude reads that their tools do not exist.
const SERVERS_WAIT: (&str, &str) = ("CLAUDE_CODE_MCP_STARTUP_WAIT_MS", "10000");
/// Gives the tools that make and publish artifacts. `claude -p` starts without them, and no page of its documentation
/// names this variable.
const ARTIFACTS: (&str, &str) = ("CLAUDE_CODE_ARTIFACT", "1");
/// A question to the user is a tool call that can wait for hours.
const TOOL_TIMEOUT_MS: u64 = 7 * 24 * 3600 * 1000;

pub fn compose(engine: &Engine, thread: &Thread, forget: bool) -> Result<Launch, Refusal> {
    let binary = binary(engine)?;
    let folders = engine.folders(thread);
    let cwd = match (&thread.cwd, folders.first()) {
        (Some(cwd), _) => cwd.clone(),
        (None, Some((_, folder))) => folder.clone(),
        (None, None) => scratch(engine, thread.id.as_str())?,
    };
    if !cwd.is_dir() {
        let detail = format!("the folder {} does not exist", cwd.display());
        return Err(Refusal::new(RefusalCode::NotFound, detail));
    }
    let mut add_dirs: Vec<PathBuf> =
        folders.iter().map(|(_, folder)| folder.clone()).filter(|folder| !cwd.starts_with(folder)).collect();
    if thread.reviewed().is_some() {
        let copies = forge::copies(engine);
        std::fs::create_dir_all(&copies).map_err(failed)?;
        add_dirs.push(copies);
    }
    // The files of a ticket. The folder is there before them, because a process takes its folders at its start.
    if thread.reviewed().is_some() || thread.worked().is_some() || thread.pulls().next().is_some() {
        let attached = brief::attached(engine, &thread.id);
        std::fs::create_dir_all(&attached).map_err(failed)?;
        add_dirs.push(attached);
        add_dirs.extend(brief::attached_before(engine, thread));
    }
    let scope = engine.scope(thread);
    let system = flags(thread).with("config", engine.options.config.display().to_string());
    let mut append = engine.write(&prompts::SYSTEM, scope.as_deref(), &system)?;
    if let Some(lead) = works::lead(engine, thread)? {
        append = format!("{append}\n\n{lead}");
    }
    let mut denied_tools = vec![ASK_TOOL.to_string()];
    denied_tools.extend(thread.muted.iter().map(|server| context::tools_of(server)));
    // A review and a study of an error only read. The user decides what changes, after them.
    if thread.reviewed().is_some() || thread.kind == ThreadKind::Maintain {
        denied_tools.extend(WRITERS.map(String::from));
    }
    Ok(Launch {
        binary,
        cwd,
        session: thread.session.clone().filter(|_| !forget),
        resume_at: thread.resume_at.as_ref().map(|at| at.message.clone()).filter(|_| !forget),
        fork: thread.resume_at.as_ref().is_some_and(|at| at.fork),
        model: thread.model.clone(),
        effort: thread.effort.map(Effort::flag),
        mode: thread.mode,
        unattended: false,
        isolated: false,
        settings: settings(engine, thread),
        mcp_config: mcp(engine, thread),
        agents: works::agents(engine, thread)?,
        system_append: Some(append),
        unanswered: Some(engine.write(&prompts::UNANSWERED, scope.as_deref(), &Values::default())?),
        add_dirs,
        denied_tools,
        allowed_tools: vec![format!("mcp__{APP_SERVER}")],
        env: env(engine, &thread.id),
        more_args: engine.state().settings.claude.args.clone(),
        group: None,
    })
}

/// The text names only the tools that this thread has.
fn flags(thread: &Thread) -> Values {
    let listed = tools::list(thread);
    let has = |name: &str| listed.iter().any(|tool| tool["name"] == name);
    let own = ["name_thread", "propose_rule", "report_turn", "finish_step"];
    own.into_iter().fold(Values::default(), |values, name| values.flag(name, has(name))).flag("team", has("read_team"))
}

/// What a process takes only at its start. It takes a new model and a new mode while it runs, and a resumed conversation
/// keeps its first text after the system prompt.
pub fn setup(launch: &Launch) -> String {
    let Launch { binary, effort, settings, mcp_config, agents, add_dirs, denied_tools, env, more_args, .. } = launch;
    json!([binary, effort, settings, mcp_config, agents, add_dirs, denied_tools, env, more_args]).to_string()
}

/// A session without a thread: no tool, no hook, no MCP server and no repository.
pub fn alone(engine: &Engine) -> Result<Launch, Refusal> {
    let (binary, cwd) = (binary(engine)?, scratch(engine, "alone")?);
    Ok(Launch {
        model: engine.state().settings.claude.model.clone(),
        env: engine.options.env.clone(),
        group: engine.memory.open(Heavy::App),
        ..Launch::text_only(binary, cwd)
    })
}

fn binary(engine: &Engine) -> Result<PathBuf, Refusal> {
    let health = engine.known.claude();
    match health.path {
        Some(path) if health.ok => Ok(path),
        Some(_) => {
            let version = health.version.unwrap_or_default();
            let detail = format!("Claude Code {version} is too old. Install {} or later", health.wanted);
            Err(Refusal::new(RefusalCode::ClaudeMissing, detail))
        }
        None => Err(Refusal::new(RefusalCode::ClaudeMissing, "Claude Code is not installed")),
    }
}

fn scratch(engine: &Engine, name: &str) -> Result<PathBuf, Refusal> {
    let folder = engine.options.folder.join("scratch").join(name);
    std::fs::create_dir_all(&folder).map_err(failed)?;
    Ok(folder)
}

fn env(engine: &Engine, thread: &ThreadId) -> Vec<(String, String)> {
    let mut env = engine.options.env.clone();
    env.push((RULES_VARIABLE.to_string(), "1".to_string()));
    env.extend(chosen(engine.state().settings.claude.clone()));
    env.extend([
        (link::FOLDER_VARIABLE.to_string(), engine.options.folder.display().to_string()),
        (THREAD_VARIABLE.to_string(), thread.to_string()),
        ("MCP_TOOL_TIMEOUT".to_string(), TOOL_TIMEOUT_MS.to_string()),
    ]);
    env
}

/// The last value of a name wins, so the variables of the user come after those of the app.
fn chosen(claude: ClaudeSettings) -> Vec<(String, String)> {
    let app = [Some(SERVERS_WAIT), Some(ARTIFACTS), claude.tasks.then_some((TASKS_VARIABLE, "1"))];
    let app = app.into_iter().flatten().map(|(name, value)| (name.to_string(), value.to_string()));
    app.chain(claude.env).collect()
}

fn mcp(engine: &Engine, thread: &Thread) -> Value {
    json!({ "mcpServers": { tools::SERVER: {
        "type": "stdio",
        // Claude Code hides the tools of a server behind a search when there are many of them.
        "alwaysLoad": true,
        "command": engine.options.bridge,
        "args": ["bridge", "mcp"],
        "env": {
            link::FOLDER_VARIABLE: engine.options.folder,
            THREAD_VARIABLE: thread.id,
        },
    } } })
}

fn settings(engine: &Engine, thread: &Thread) -> Value {
    // A study only reads. A hook of the project, such as a check at the end of a turn, makes errors that are not its own.
    if thread.kind == ThreadKind::Maintain {
        return json!({ "disableAllHooks": true });
    }
    let command = format!("{} bridge hook", quoted(&engine.options.bridge));
    let hook = json!([{ "hooks": [{ "type": "command", "command": command, "timeout": 10 }] }]);
    json!({ "hooks": { "InstructionsLoaded": hook, "Stop": hook } })
}

/// One word for a POSIX shell.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_of_the_app_names_only_the_tools_of_the_thread() {
        use protocol::fixtures;
        let names = ["name_thread", "propose_rule", "report_turn", "finish_step", "read_team"];
        let told = |thread: &Thread| {
            let text =
                prompts::template::render(prompts::SYSTEM.text, &flags(thread).with("config", "/config")).unwrap();
            assert!(text.contains("open_in_face") && text.contains("ask_decision"), "{text}");
            names.into_iter().filter(|name| text.contains(name)).collect::<Vec<_>>()
        };
        let thread = fixtures::thread("a");
        let new = Thread { named: false, ..thread.clone() };
        assert_eq!(told(&new), ["name_thread", "propose_rule", "report_turn", "read_team"]);
        let named = Thread { named: true, ..thread.clone() };
        assert_eq!(told(&named), ["propose_rule", "report_turn", "read_team"]);
        let work = Thread { work: Some("SHOP-1".into()), ..named.clone() };
        assert_eq!(told(&work), ["propose_rule", "finish_step", "read_team"]);
        let review = Thread { kind: ThreadKind::Review { pull: "p".into() }, ..named };
        assert_eq!(told(&review), Vec::<&str>::new());
    }

    #[test]
    fn a_path_is_one_word_for_the_shell() {
        assert_eq!(quoted(Path::new("/opt/my app/engine")), "'/opt/my app/engine'");
        assert_eq!(quoted(Path::new("/it's")), r"'/it'\''s'");
    }

    #[test]
    fn the_variables_of_the_app_hold_unless_the_user_says_otherwise() {
        for (name, value) in [SERVERS_WAIT, ARTIFACTS] {
            let last = |claude: ClaudeSettings| {
                chosen(claude).into_iter().rev().find(|(key, _)| key == name).map(|(_, value)| value)
            };
            assert_eq!(last(ClaudeSettings::default()).as_deref(), Some(value));
            let env = [(name.to_string(), "0".to_string())].into();
            assert_eq!(last(ClaudeSettings { env, ..ClaudeSettings::default() }).as_deref(), Some("0"));
        }
    }
}
