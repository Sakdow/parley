//! The setup of the app: what it uses on this computer, what is ready and what does not work without the rest.

use crate::{
    client::{Ask as _, News},
    go::{self, NewThread, Section, Target},
    health::{self, Health},
    words,
};
use gpui_kit::component::input::InputState;
use protocol::{
    Command, Need, SetupItem, SetupState,
    replica::{Replica, Touch},
};
use std::collections::BTreeSet;
use ui::prelude::*;

const WIDTH: f32 = 680.;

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
            Need::Workspace => names.push("un espace de travail".into()),
            Need::Identity => names.push("ton nom pour les commits".into()),
            Need::Forge => names.push("la forge".into()),
            Need::Language { language, .. } => {
                languages.insert(language.clone());
            }
        }
    }
    match languages.len() {
        0 => {}
        1 => names.push(format!("le programme pour {}", words::and(languages))),
        _ => names.push(format!("les programmes pour {}", words::and(languages))),
    }
    words::and(names)
}

/// The app asks for what is missing once a run, in one window.
struct Asked;

impl Global for Asked {}

/// Whether this window asks now for what is missing. It waits for the engine to look and for a first workspace.
pub fn ask_now(cx: &mut App) -> bool {
    let replica = cx.replica();
    if cx.has_global::<Asked>() || replica.setup.is_empty() || replica.workspaces.is_empty() {
        return false;
    }
    let ask = !to_ask(replica).is_empty();
    cx.set_global(Asked);
    ask
}

/// The user saw the page. The app does not ask again in this run.
pub fn seen(cx: &mut App) {
    cx.set_global(Asked);
}

/// The title of the line of a need, and what works with it.
fn title(need: &Need, replica: &Replica) -> (String, &'static str) {
    match need {
        Need::Claude => ("Claude Code".into(), "Sans lui, aucun fil ne part."),
        Need::Git => ("Git".into(), "Sans lui, pas de repo, pas de changements ni de livraison."),
        Need::Workspace => ("Un espace de travail".into(), "Il réunit les repos où Claude travaille."),
        Need::Identity => {
            ("Ton nom et ton email pour les commits".into(), "Sans eux, « Livrer » ne fait pas le commit.")
        }
        Need::Forge => ("La forge".into(), "Sans elle, pas de review, de PR ni de suivi de la CI."),
        Need::Language { language, repo } => {
            let repo = replica.repos.get(repo).map(|repo| format!(" · {}", repo.name)).unwrap_or_default();
            (format!("{language}{repo}"), "Sans lui, pas de définitions ni d’erreurs dans le code.")
        }
    }
}

pub struct SetupPage {
    name: Entity<InputState>,
    email: Entity<InputState>,
    saving: Option<Task<()>>,
    /// The engine refused the name or the email.
    refused: bool,
    checking: Option<Task<()>>,
    health: Entity<Health>,
    focus: FocusHandle,
    _news: Subscription,
}

impl SetupPage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            Self {
                name: cx.new(|cx| InputState::new(window, cx).placeholder("Prénom Nom")),
                email: cx.new(|cx| InputState::new(window, cx).placeholder("toi@example.com")),
                saving: None,
                refused: false,
                checking: None,
                health: Health::new(cx),
                focus: cx.focus_handle(),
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

    fn head(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let replica = cx.replica();
        let (missing, asked) = (not_ready(replica), to_ask(replica).len());
        let status = match (missing, asked) {
            (0, _) => "Tout est prêt.".to_string(),
            (_, 0) => format!("{} mis de côté. Le reste est prêt.", words::count(missing, "point")),
            (_, asked) if asked == missing => format!("{} à régler.", words::count(missing, "point")),
            (_, asked) => format!("{} à régler, {} de côté.", words::count(asked, "point"), missing - asked),
        };
        let check = cx.listener(|this, _: &ClickEvent, _, cx| this.check(cx));
        let again = Button::new("setup-check", "Vérifier à nouveau")
            .quiet()
            .before(Icon::Refresh)
            .busy(self.checking.is_some())
            .on_click(check);
        let tone = if asked > 0 { c.signal_text } else { c.text };
        div()
            .col()
            .gap(px(4.))
            .pt(px(28.))
            .child(div().row().justify_between().child(div().type_page().child("Mise en route")).child(again))
            .child(div().text_color(c.text_soft).child(
                "Ce que l’app utilise sur cet ordinateur. Seul le requis bloque, le reste ajoute des fonctions.",
            ))
            .child(
                div()
                    .id("setup-status")
                    .test_support()
                    .aria_label(status.clone())
                    .pt(px(8.))
                    .strong()
                    .text_color(tone)
                    .child(status),
            )
    }

    fn line(&mut self, item: &SetupItem, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let replica = cx.replica();
        let (key, index) = (item.need.key(), item_index(item, replica));
        let later = !item.need.is_required() && replica.settings.setup_later.contains(&key);
        let (title, effect) = title(&item.need, replica);
        let sign = match &item.state {
            SetupState::Ready { .. } => icon(Icon::Check).text_color(c.added).into_any_element(),
            _ if item.need.is_required() => icon(Icon::Warning).text_color(c.removed).into_any_element(),
            _ if later => div().pt(px(6.)).child(Dot::new(Tone::Faint).hollow()).into_any_element(),
            _ => div().pt(px(6.)).child(Dot::new(Tone::Signal)).into_any_element(),
        };
        let detail = self.detail(item, effect, later, replica);
        let mut actions = div().row().gap(px(8.)).flex_none();
        let mut below: Vec<AnyElement> = Vec::new();
        if !item.is_ready() {
            if !item.need.is_required() && !later {
                let put_off = move |_: &ClickEvent, _: &mut Window, cx: &mut App| put_off(key.clone(), cx);
                actions = actions.child(Button::new(("setup-later", index), "Plus tard").quiet().on_click(put_off));
            }
            let (action, more) = self.fix(item, index, cx);
            actions = actions.children(action);
            below.extend(more);
        }
        let text = div()
            .col()
            .fill()
            .min_w_0()
            .child(div().child(title))
            .child(div().type_small().text_color(if later { c.text_faint } else { c.text_soft }).child(detail));
        let head = div().flex().items_start().gap(px(12.)).child(div().w(px(size::ICON)).pt(px(2.)).child(sign));
        div()
            .id(SharedString::from(format!("need-{}", item.need.key())))
            .test_support()
            .col()
            .gap(px(10.))
            .py(px(12.))
            .border_t_1()
            .border_color(c.line)
            .child(head.child(text).child(actions))
            .when(!below.is_empty(), |el| el.child(div().pl(px(size::ICON + 12.)).col().gap(px(8.)).children(below)))
    }

    fn detail(&self, item: &SetupItem, effect: &str, later: bool, replica: &Replica) -> String {
        let found = match &item.state {
            SetupState::Ready { found } => found.as_str(),
            _ => "",
        };
        let ready = match &item.need {
            Need::Claude | Need::Git => format!("Version {found}"),
            Need::Workspace => format!("{} avec des repos", words::count(found.parse().unwrap_or(1), "espace")),
            Need::Identity => match found.rsplit_once(" <") {
                Some((name, email)) => format!("{name} · {}", email.trim_end_matches('>')),
                None => found.to_string(),
            },
            Need::Forge if found.starts_with("http") => format!("{found} ne répond pas pour l’instant"),
            Need::Forge => format!("Connecté en tant que {found}"),
            Need::Language { .. } => "Définitions, survol et erreurs dans le code.".into(),
        };
        let wrong = match (&item.need, &item.state) {
            (_, SetupState::Ready { .. }) => return ready,
            (Need::Claude, _) => health::need(&replica.claude).map(|need| need.title).unwrap_or_default(),
            (Need::Forge, SetupState::Broken { .. }) => {
                "La forge répond par une erreur. Vérifie l’adresse et le jeton.".into()
            }
            (Need::Forge, _) if replica.settings.forge.url.is_some() => "Il manque le jeton.".into(),
            (Need::Language { .. }, SetupState::Installable { tool, .. }) => format!("{tool} n’est pas installé."),
            (Need::Workspace, _) => "Aucun espace n’a de repo.".into(),
            (Need::Identity, _) => "Git ne connaît pas ton nom.".into(),
            (_, SetupState::Broken { .. }) => "Ne marche pas.".into(),
            _ => "Introuvable.".into(),
        };
        let wrong = if later { format!("Mis de côté. {wrong}") } else { wrong };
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
                let create = Button::new("setup-workspace", "Créer un espace").primary();
                (Some(create.on_click(go::go(Target::Workspace(None)))), Vec::new())
            }
            (Need::Forge, _) => {
                let open = Button::new("setup-forge", "Régler la forge");
                (Some(open.on_click(go::go(Target::Settings(Section::Reviews)))), Vec::new())
            }
            (Need::Identity, _) => (None, vec![self.identity_form(cx).into_any_element()]),
            (Need::Language { language, repo }, SetupState::Installable { command, megabytes, private: true, .. }) => {
                let install = Command::InstallLanguage { repo: repo.clone(), language: language.clone() };
                let label = format!("Installer ({megabytes} Mo)");
                let id = ("setup-install", index);
                let button = Button::new(id, label).on_click(move |_, _, cx| cx.command(install.clone()));
                let note = format!("L’app lance {command} dans son propre dossier.");
                let note = div().type_small().text_color(cx.colors().text_faint).child(note);
                (Some(button), vec![note.into_any_element()])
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
        Button::new(("setup-again", index), "Vérifier").busy(self.checking.is_some()).on_click(check)
    }

    fn identity_form(&self, cx: &mut Context<Self>) -> Div {
        let save = cx.listener(|this, _: &ClickEvent, _, cx| this.save_identity(cx));
        let button = Button::new("identity-save", "Enregistrer").primary().busy(self.saving.is_some()).on_click(save);
        let refused = self.refused.then(|| {
            let text = "Écris un nom et un email complet, par exemple prenom@example.com.";
            div().id("identity-refused").test_support().type_small().text_color(cx.colors().signal_text).child(text)
        });
        div()
            .col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(8.))
                    .child(div().id("identity-name").test_support().w(px(200.)).child(Field::new(&self.name, "Nom")))
                    .child(
                        div().id("identity-email").test_support().w(px(240.)).child(Field::new(&self.email, "Email")),
                    )
                    .child(button),
            )
            .children(refused)
            .child(
                div()
                    .type_small()
                    .text_color(cx.colors().text_faint)
                    .child("Git les garde pour tous tes repos. Un repo qui a les siens les garde."),
            )
    }

    fn group(&mut self, title: &str, required: bool, cx: &mut Context<Self>) -> Option<Div> {
        let items: Vec<SetupItem> =
            cx.replica().setup.iter().filter(|item| item.need.is_required() == required).cloned().collect();
        if items.is_empty() {
            return None;
        }
        let lines: Vec<_> = items.iter().map(|item| self.line(item, cx)).collect();
        Some(div().col().child(div().strong().pt(px(25.)).pb(px(7.)).child(title.to_string())).children(lines))
    }
}

/// The place of the item in the list, for the ids of its buttons.
fn item_index(item: &SetupItem, replica: &Replica) -> usize {
    replica.setup.iter().position(|other| other == item).unwrap_or_default()
}

fn put_off(key: String, cx: &mut App) {
    let mut settings = cx.replica().settings.clone();
    if !settings.setup_later.contains(&key) {
        settings.setup_later.push(key);
        cx.command(Command::UpdateSettings(settings.into()));
    }
}

impl Focusable for SetupPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SetupPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let looking = cx.replica().setup.is_empty();
        let required = self.group("Requis", true, cx);
        let more = self.group("Pour aller plus loin", false, cx);
        let wait = looking.then(|| div().pt(px(24.)).text_color(cx.colors().text_faint).child("L’app regarde…"));
        let ready = cx.replica().setup.iter().filter(|item| item.need.is_required()).all(SetupItem::is_ready);
        let start = (!looking && ready).then(|| {
            let start = Button::new("setup-start", "Nouveau fil").on_click(go::run(NewThread));
            div()
                .row()
                .justify_between()
                .gap(px(16.))
                .mt(px(24.))
                .pt(px(16.))
                .border_t_1()
                .border_color(cx.colors().line)
                .child(div().text_color(cx.colors().text_soft).child("Le requis est prêt. Claude peut travailler."))
                .child(start)
        });
        div().id("setup-page").track_focus(&self.focus).size_full().overflow_y_scroll().child(
            div().w_full().px(px(40.)).pb(px(48.)).row().justify_center().child(
                div()
                    .col()
                    .w_full()
                    .max_w(px(WIDTH))
                    .child(self.head(cx))
                    .children(wait)
                    .children(required)
                    .children(more)
                    .children(start),
            ),
        )
    }
}
