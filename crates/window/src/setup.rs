//! The setup of the app: what it uses on this computer, what is ready and what does not work without the rest. It is a
//! page of the settings.

use crate::{
    client::{Ask as _, News},
    go::{self, NewThread, Section, Target},
    health::{self, Health},
    settings::row::{Group, Line, Row, group},
    words,
};
use gpui_kit::component::input::InputState;
use protocol::{
    Command, Need, SetupItem, SetupState,
    replica::{Replica, Touch},
};
use std::collections::BTreeSet;
use ui::prelude::*;

/// The needs that the app asks for at start: the required ones, and the others that the user did not put off.
pub fn to_ask(replica: &Replica) -> Vec<&SetupItem> {
    let later = &replica.settings.setup_later;
    let asks = |item: &&SetupItem| item.need.is_required() || !later.contains(&item.need.key());
    replica.setup.iter().filter(|item| !item.is_ready()).filter(asks).collect()
}

/// The needs that are not ready, put off or not.
pub fn not_ready(replica: &Replica) -> usize {
    replica.setup.iter().filter(|item| !item.is_ready()).count()
}

/// The names of the needs inside a sentence. The languages go together.
pub fn names(items: &[&SetupItem]) -> String {
    let mut languages = BTreeSet::new();
    let mut names = Vec::new();
    for item in items {
        match &item.need {
            Need::Claude => names.push("Claude Code".into()),
            Need::Git => names.push("Git".into()),
            Need::Workspace => names.push("a workspace".into()),
            Need::Identity => names.push("your name for commits".into()),
            Need::Forge => names.push("the forge".into()),
            Need::Language { language, .. } => {
                languages.insert(language.clone());
            }
        }
    }
    match languages.len() {
        0 => {}
        1 => names.push(format!("the {} server", words::and(languages))),
        _ => names.push(format!("the {} servers", words::and(languages))),
    }
    words::and(names)
}

/// The app asks for what is missing once a run, in one window.
#[derive(Default)]
pub struct Asked {
    /// The user saw the page.
    seen: bool,
}

impl Global for Asked {}

/// Whether this window asks now for what is missing. It waits for the engine to look and for a first workspace.
pub fn ask_now(cx: &mut App) -> bool {
    let replica = cx.replica();
    if cx.has_global::<Asked>() || replica.setup.is_empty() || replica.workspaces.is_empty() {
        return false;
    }
    let ask = !to_ask(replica).is_empty();
    cx.set_global(Asked::default());
    ask
}

/// The user saw the page. The app does not ask again in this run.
pub fn seen(cx: &mut App) {
    if !is_seen(cx) {
        cx.set_global(Asked { seen: true });
    }
}

pub fn is_seen(cx: &App) -> bool {
    cx.try_global::<Asked>().is_some_and(|asked| asked.seen)
}

/// Where the setup is, for the line under the title of the page.
pub fn says(cx: &App) -> String {
    let replica = cx.replica();
    match replica.setup.is_empty() {
        true => "The app looks at what it uses on this computer.".into(),
        false => status(not_ready(replica), to_ask(replica).len()),
    }
}

/// The name of a need, and what does not work without it.
fn title(need: &Need, replica: &Replica) -> (String, &'static str) {
    match need {
        Need::Claude => ("Claude Code".into(), "No conversation starts without it."),
        Need::Git => ("Git".into(), "No change and no PR without it."),
        Need::Workspace => ("A workspace".into(), "It has the repos where Claude works."),
        Need::Identity => ("Your name for the commits".into(), "Ship cannot commit without it."),
        Need::Forge => ("Gitea".into(), "No review and no PR without it."),
        Need::Language { language, repo } => {
            let repo = replica.repos.get(repo).map(|repo| format!(", {}", repo.name)).unwrap_or_default();
            (format!("{language}{repo}"), "Code cannot show the errors without it.")
        }
    }
}

/// Where the setup is, in one or two sentences.
fn status(missing: usize, asked: usize) -> String {
    let parts = |count: usize| if count == 1 { "One part".to_string() } else { format!("{count} parts") };
    let is = |count: usize| if count == 1 { "is" } else { "are" };
    let waits = |count: usize| if count == 1 { "waits" } else { "wait" };
    let later = missing - asked;
    match (asked, later) {
        (0, 0) => "All the parts are ready.".into(),
        (0, _) => format!("{} {} for later. The rest is ready.", parts(later), waits(later)),
        (_, 0) => format!("{} {} missing. The rest is ready.", parts(asked), is(asked)),
        _ => format!("{} {} missing. {} {} for later.", parts(asked), is(asked), parts(later), waits(later)),
    }
}

pub struct Setup {
    name: Entity<InputState>,
    email: Entity<InputState>,
    saving: Option<Task<()>>,
    /// The engine refused the name or the email.
    refused: bool,
    checking: Option<Task<()>>,
    health: Entity<Health>,
    _news: Subscription,
}

impl Setup {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            Self {
                name: cx.new(|cx| InputState::new(window, cx).placeholder("First Last")),
                email: cx.new(|cx| InputState::new(window, cx).placeholder("you@example.com")),
                saving: None,
                refused: false,
                checking: None,
                health: Health::new(cx),
                _news: cx.subscribe(&client, |_, _, news, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
                        cx.notify();
                    }
                }),
            }
        })
    }

    /// Looks at the computer again.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        let done = cx.command_result(Command::CheckSetup);
        self.checking = Some(cx.spawn(async move |this, cx| {
            let _ = done.await;
            let _ = this.update(cx, |this, cx| {
                this.checking = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn save_identity(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_string();
        let email = self.email.read(cx).value().trim().to_string();
        let done = cx.command_result(Command::SetIdentity { name, email });
        self.refused = false;
        self.saving = Some(cx.spawn(async move |this, cx| {
            let refused = done.await.is_err();
            let _ = this.update(cx, |this, cx| {
                this.saving = None;
                this.refused = refused;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn line(&mut self, item: &SetupItem, cx: &mut Context<Self>) -> Row {
        let replica = cx.replica();
        let (key, index) = (item.need.key(), item_index(item, replica));
        let later = !item.need.is_required() && replica.settings.setup_later.contains(&key);
        let (title, effect) = title(&item.need, replica);
        let mark = match &item.state {
            SetupState::Ready { .. } => SetupMark::Ready,
            _ if item.need.is_required() => SetupMark::Needed,
            _ if later => SetupMark::Later,
            _ => SetupMark::Asks,
        };
        let detail = self.detail(item, effect, replica);
        let said = format!("{title} {detail}");
        let row = SetupRow::new(SharedString::from(format!("need-{key}")), mark, title, detail);
        if item.is_ready() {
            return Row::said(&said, row);
        }
        let put_off = (mark == SetupMark::Asks).then(|| {
            let put_off = move |_: &ClickEvent, _: &mut Window, cx: &mut App| put_off(key.clone(), cx);
            Button::new(("setup-later", index), "Later").quiet().on_click(put_off)
        });
        let (action, below) = self.fix(item, index, cx);
        Row::said(&said, row.actions(put_off.into_iter().chain(action)).children(below))
    }

    fn detail(&self, item: &SetupItem, effect: &str, replica: &Replica) -> String {
        let found = match &item.state {
            SetupState::Ready { found } => found.as_str(),
            _ => "",
        };
        let ready = match &item.need {
            Need::Claude | Need::Git => format!("Version {found}"),
            Need::Workspace => format!("{} with repos", words::count(found.parse().unwrap_or(1), "workspace")),
            Need::Identity => match found.rsplit_once(" <") {
                Some((name, email)) => format!("{name}, {}", email.trim_end_matches('>')),
                None => found.to_string(),
            },
            Need::Forge if found.starts_with("http") => format!("{found} does not answer"),
            Need::Forge => format!("Signed in as {found}"),
            Need::Language { .. } => "Code shows the errors and the definitions".into(),
        };
        let wrong = match (&item.need, &item.state) {
            (_, SetupState::Ready { .. }) => return ready,
            (Need::Claude, _) => health::need(&replica.claude)
                .map(|need| need.title)
                .map(|title| format!("{title}."))
                .unwrap_or_default(),
            (Need::Forge, SetupState::Broken { .. }) => {
                "Gitea answers with an error. Look at the address and the token.".into()
            }
            (Need::Forge, _) if replica.settings.forge.url.is_some() => "The token is missing.".into(),
            (Need::Language { .. }, SetupState::Installable { tool, .. }) => format!("{tool} is not installed."),
            (Need::Workspace, _) => "No workspace has a repo.".into(),
            (Need::Identity, _) => "Git does not know it.".into(),
            (_, SetupState::Broken { .. }) => "It does not work.".into(),
            _ => "Not found.".into(),
        };
        format!("{wrong} {effect}").trim().to_string()
    }

    /// The button that fixes the need, and what goes under its line: a command, a form.
    fn fix(&mut self, item: &SetupItem, index: usize, cx: &mut Context<Self>) -> (Option<Button>, Vec<AnyElement>) {
        match (&item.need, &item.state) {
            (Need::Claude, _) => {
                let Some(need) = health::need(&cx.replica().claude) else { return (None, Vec::new()) };
                let actions = self.health.update(cx, |health, cx| health.actions(&need, cx));
                (None, vec![actions.into_any_element()])
            }
            (Need::Workspace, _) => {
                let create = Button::new("setup-workspace", "Create workspace").primary();
                (Some(create.on_click(go::go(Target::Workspace(None)))), Vec::new())
            }
            (Need::Forge, _) => {
                let open = Button::new("setup-forge", "Set up Gitea");
                (Some(open.on_click(go::go(Target::Settings(Section::Reviews)))), Vec::new())
            }
            (Need::Identity, _) => (None, vec![self.identity_form(cx).into_any_element()]),
            (Need::Language { language, repo }, SetupState::Installable { command, megabytes, private: true, .. }) => {
                let install = Command::InstallLanguage { repo: repo.clone(), language: language.clone() };
                let tip = format!("{megabytes} MB. Runs {command} in the folder of the app.");
                let button = Button::new(("setup-install", index), "Install").tip(tip);
                (Some(button.on_click(move |_, _, cx| cx.command(install.clone()))), Vec::new())
            }
            (Need::Language { .. }, SetupState::Installable { command, .. }) => {
                let line = command_line(("setup-command", index), command.clone(), cx);
                (Some(self.again(index, cx)), vec![line.into_any_element()])
            }
            _ => (Some(self.again(index, cx)), Vec::new()),
        }
    }

    fn again(&self, index: usize, cx: &mut Context<Self>) -> Button {
        let check = cx.listener(|this, _: &ClickEvent, _, cx| this.check(cx));
        Button::new(("setup-again", index), "Check again").busy(self.checking.is_some()).on_click(check)
    }

    fn identity_form(&self, cx: &mut Context<Self>) -> Div {
        let save = cx.listener(|this, _: &ClickEvent, _, cx| this.save_identity(cx));
        let button = Button::new("identity-save", "Save").busy(self.saving.is_some()).on_click(save);
        let refused = self.refused.then_some("Write a name and a full email, like name@example.com.");
        let fields = [("identity-name", &self.name, "Name"), ("identity-email", &self.email, "Email")];
        setup_form(
            fields.map(|(id, input, name)| (id, Field::new(input, name).into_any_element())),
            button,
            "Git uses them for all the repos. A repo with its own name keeps it.",
            refused.map(|text| ("identity-refused", text)),
            cx,
        )
    }

    /// The parts that wait, the ones that are ready, then what the user can do with the page.
    pub fn groups(&mut self, cx: &mut Context<Self>) -> Vec<Group> {
        let replica = cx.replica();
        let asked: Vec<String> = to_ask(replica).iter().map(|item| item.need.key()).collect();
        let mut items = replica.setup.clone();
        items.sort_by_key(|item| !item.need.is_required());
        let works = !items.is_empty() && items.iter().all(|item| !item.need.is_required() || item.is_ready());
        let (ready, waits): (Vec<_>, Vec<_>) = items.into_iter().partition(SetupItem::is_ready);
        let (missing, later): (Vec<_>, Vec<_>) = waits.into_iter().partition(|item| asked.contains(&item.need.key()));
        let mut groups = Vec::new();
        for (name, items) in [("Missing", missing), ("For later", later), ("Ready", ready)] {
            if !items.is_empty() {
                let rows: Vec<Row> = items.iter().map(|item| self.line(item, cx)).collect();
                groups.push(group(name, rows));
            }
        }
        let start = works.then(|| {
            let start = Button::new("setup-start", "New thread").on_click(go::run(NewThread));
            Line::new("Claude can work", "The parts that it needs are ready").control(start)
        });
        groups.push(group("", std::iter::once(self.check_line(cx)).chain(start)));
        groups
    }

    fn check_line(&self, cx: &mut Context<Self>) -> Line {
        let check = cx.listener(|this, _: &ClickEvent, _, cx| this.check(cx));
        let looks = self.checking.is_some() || cx.replica().setup.is_empty();
        let button = Button::new("setup-check", "Check again").busy(looks).on_click(check);
        Line::new("Is it still true?", "Looks at each part again").control(button)
    }
}

/// The place of the item in the list, for the ids of its buttons.
fn item_index(item: &SetupItem, replica: &Replica) -> usize {
    replica.setup.iter().position(|other| other == item).unwrap_or_default()
}

fn put_off(key: String, cx: &mut App) {
    let mut settings = cx.settings().clone();
    if !settings.setup_later.contains(&key) {
        settings.setup_later.push(key);
        cx.command(Command::UpdateSettings(settings.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_counts_what_is_missing_and_what_waits() {
        assert_eq!(status(0, 0), "All the parts are ready.");
        assert_eq!(status(1, 1), "One part is missing. The rest is ready.");
        assert_eq!(status(4, 3), "3 parts are missing. One part waits for later.");
        assert_eq!(status(2, 0), "2 parts wait for later. The rest is ready.");
    }
}
