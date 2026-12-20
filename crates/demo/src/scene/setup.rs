use protocol::*;

fn item(need: Need, state: SetupState) -> SetupItem {
    SetupItem { need, state }
}

fn ready(found: &str) -> SetupState {
    SetupState::Ready { found: found.into() }
}

fn typescript() -> Need {
    Need::Language { language: "TypeScript".into(), repo: "repo_nodes".into() }
}

/// A computer where everything works.
pub fn setup() -> Vec<SetupItem> {
    vec![
        item(Need::Claude, ready("2.1.348")),
        item(Need::Git, ready("2.43.0")),
        item(Need::Workspace, ready("2")),
        item(Need::Identity, ready("You <you@atelier.test>")),
        item(Need::Forge, ready("you")),
        item(typescript(), ready("")),
        item(Need::Language { language: "Go".into(), repo: "repo_stack".into() }, ready("")),
    ]
}

/// A new computer: Git has no identity, the forge has no token and a language has no program.
pub fn unset() -> Vec<SetupItem> {
    let install = SetupState::Installable {
        tool: "typescript-language-server".into(),
        command: "npm install typescript-language-server typescript".into(),
        megabytes: 40,
        private: true,
    };
    let gopls = SetupState::Installable {
        tool: "gopls".into(),
        command: "go install golang.org/x/tools/gopls@latest".into(),
        megabytes: 30,
        private: false,
    };
    vec![
        item(Need::Claude, ready("2.1.348")),
        item(Need::Git, ready("2.43.0")),
        item(Need::Workspace, ready("2")),
        item(Need::Identity, SetupState::Missing),
        item(Need::Forge, SetupState::Missing),
        item(typescript(), install),
        item(Need::Language { language: "Go".into(), repo: "repo_stack".into() }, gopls),
    ]
}

/// The first start of the app, before a workspace.
pub fn first_start() -> Vec<SetupItem> {
    vec![
        item(Need::Claude, ready("2.1.348")),
        item(Need::Git, ready("2.43.0")),
        item(Need::Workspace, SetupState::Missing),
        item(Need::Identity, ready("You <you@atelier.test>")),
        item(Need::Forge, SetupState::Missing),
    ]
}
