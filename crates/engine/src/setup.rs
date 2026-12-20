//! What the app needs on this computer. The engine looks at start, after a change of the settings or of the
//! repositories, and when a window asks. The windows get the list each time it changes.

use crate::{Shared, blocking, code, forge};
use editor::Language;
use protocol::{Live, Need, Refusal, RefusalCode, Repo, SetupItem, SetupState};
use review::ForgeError;
use std::{path::Path, time::Duration};

/// After this time, the forge counts as offline and not as wrong.
const FORGE_ANSWER: Duration = Duration::from_secs(5);

pub async fn check(engine: &Shared) {
    let items = look(engine).await;
    if engine.known.set_setup(items.clone()) {
        engine.live(Live::Setup(items));
    }
}

/// Writes the name and the email of the commits, then looks again.
pub async fn set_identity(engine: &Shared, name: String, email: String) -> Result<(), Refusal> {
    let Some((name, email)) = protocol::commit_identity(&name, &email) else {
        return Err(Refusal::new(RefusalCode::Invalid, "write a name and an email"));
    };
    let git = engine.git.clone();
    blocking(move || git.set_identity(&name, &email)).await.map_err(crate::failed)?;
    check(engine).await;
    Ok(())
}

async fn look(engine: &Shared) -> Vec<SetupItem> {
    engine.known.claude_checked().await;
    let health = engine.known.claude();
    let claude = match (&health.version, health.ok) {
        (Some(version), true) => SetupState::Ready { found: version.clone() },
        (Some(version), false) => SetupState::Broken { reason: format!("version {version} is too old") },
        (None, _) if health.path.is_some() => SetupState::Broken { reason: "no version".into() },
        (None, _) => SetupState::Missing,
    };
    let repos = repos(engine);
    let git = engine.git.clone();
    let paths: Vec<_> = repos.iter().map(|repo| repo.path.clone()).collect();
    let (version, identity) = blocking(move || {
        let version = git.version();
        // Each repository can have its own identity. The first one without it counts. A folder that is gone does not.
        let identities: Vec<_> = paths.iter().filter_map(|path| git.repo(path).identity().ok()).collect();
        let identity = match identities.iter().position(Option::is_none) {
            None if !identities.is_empty() => identities.into_iter().flatten().next(),
            None => git.identity().ok().flatten(),
            Some(_) => None,
        };
        (version, identity)
    })
    .await;
    let mut items = vec![
        SetupItem { need: Need::Claude, state: claude },
        SetupItem { need: Need::Git, state: version.map_or(SetupState::Missing, |found| SetupState::Ready { found }) },
        SetupItem { need: Need::Workspace, state: workspace(engine) },
        SetupItem {
            need: Need::Identity,
            state: identity.map_or(SetupState::Missing, |found| SetupState::Ready { found }),
        },
        SetupItem { need: Need::Forge, state: forge_state(engine).await },
    ];
    items.extend(languages(engine, &repos).await);
    items
}

/// The repositories of the workspaces, each one time.
fn repos(engine: &Shared) -> Vec<Repo> {
    let state = engine.state();
    let mut ids: Vec<_> = state.workspaces.values().flat_map(|workspace| workspace.repos.iter()).collect();
    ids.sort();
    ids.dedup();
    ids.into_iter().filter_map(|id| state.repos.get(id).cloned()).collect()
}

fn workspace(engine: &Shared) -> SetupState {
    let state = engine.state();
    let full = state.workspaces.values().filter(|workspace| !workspace.repos.is_empty()).count();
    match full {
        0 => SetupState::Missing,
        count => SetupState::Ready { found: count.to_string() },
    }
}

async fn forge_state(engine: &Shared) -> SetupState {
    let client = match forge::client(engine).await {
        Ok(client) => client,
        Err(refusal) if refusal.code == RefusalCode::NotConfigured => return SetupState::Missing,
        Err(refusal) => return SetupState::Broken { reason: refusal.detail },
    };
    let url = engine.state().settings.forge.url.clone().unwrap_or_default();
    match tokio::time::timeout(FORGE_ANSWER, client.me()).await {
        Ok(Ok(login)) => SetupState::Ready { found: login },
        // The computer can be offline. The token is not wrong for that.
        Ok(Err(ForgeError::Offline(_))) | Err(_) => SetupState::Ready { found: url },
        Ok(Err(error)) => SetupState::Broken { reason: error.to_string() },
    }
}

/// One item for each language of the repositories. The first repository that misses its program names it.
async fn languages(engine: &Shared, repos: &[Repo]) -> Vec<SetupItem> {
    let (engine, repos) = (engine.clone(), repos.to_vec());
    blocking(move || {
        let mut items: Vec<SetupItem> = Vec::new();
        for language in Language::ALL {
            let with: Vec<_> = repos.iter().filter(|repo| uses(&repo.path, language)).collect();
            let Some(first) = with.first() else { continue };
            let missing = with.iter().find_map(|repo| {
                let install = engine.code.servers.missing(&code::root_of(repo), language)?;
                Some((repo.id.clone(), install))
            });
            let (repo, state) = match missing {
                None => (first.id.clone(), SetupState::Ready { found: String::new() }),
                Some((repo, install)) => (
                    repo,
                    SetupState::Installable {
                        tool: install.tool,
                        command: install.command.join(" "),
                        megabytes: install.megabytes,
                        private: install.private,
                    },
                ),
            };
            items.push(SetupItem { need: Need::Language { language: language.name().into(), repo }, state });
        }
        items
    })
    .await
}

/// The files at the top of a repository that say that it uses a language.
fn uses(root: &Path, language: Language) -> bool {
    let marks: &[&str] = match language {
        Language::TypeScript => &["package.json", "tsconfig.json"],
        Language::Python => &["pyproject.toml", "setup.py", "requirements.txt"],
        Language::Go => &["go.mod"],
        Language::Rust => &["Cargo.toml"],
    };
    marks.iter().any(|mark| root.join(mark).is_file())
}
