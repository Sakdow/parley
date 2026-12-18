//! The language server of the file on the screen. It is quiet while it works, and it takes a line above the editor
//! when the user can do something.

use super::{CodePanel, Spot, text, tree::Key, waiting};
use crate::{client::Ask as _, words};
use protocol::{Command, LanguageState, Query, RepoId};
use std::collections::HashMap;
use ui::prelude::*;

/// A repository and the name that the engine gives to the language.
type Server = (RepoId, String);

/// The lines that the user closed, in all the windows. Another state shows again. A program that is missing is missing
/// in all the repositories.
#[derive(Default)]
struct Closed(HashMap<(Option<RepoId>, String), LanguageState>);

impl Global for Closed {}

#[derive(Default)]
pub struct Help {
    /// What the user asked did not work.
    failed: Option<(Server, String)>,
    /// The command that runs.
    asked: Option<Task<()>>,
}

fn of((repo, path): &Key) -> Option<Server> {
    text::server(path).map(|language| (repo.clone(), language.to_string()))
}

/// What the server does by itself, for the bar under the code.
pub fn work(repo: &RepoId, language: &str, cx: &App) -> Option<AnyElement> {
    let (what, detail) = match cx.live().languages.get(&(repo.clone(), language.to_string()))? {
        LanguageState::Starting => (format!("{language} démarre"), String::new()),
        LanguageState::Loading { detail, percent: None } => (format!("{language} lit le repo"), detail.clone()),
        LanguageState::Loading { detail, percent: Some(percent) } => {
            (format!("{language} lit le repo, {percent} %"), detail.clone())
        }
        _ => return None,
    };
    let line = div().id("server-work").test_support().role(accesskit::Role::Status).aria_label(what.clone());
    let line = line.when(!detail.is_empty(), |el| el.tooltip(tip(detail)));
    let line = line.row().gap(px(6.)).child(Waves::new()).child(what);
    Some(waiting("server-wait", div().child(line), cx))
}

impl CodePanel {
    fn server(&self) -> Option<Server> {
        match &self.spot {
            Spot::File(key, _) => of(key),
            _ => None,
        }
    }

    /// True if the news is about the file on the screen.
    pub(super) fn hear_server(&mut self, server: &protocol::LanguageServer) -> bool {
        let here = self.server().is_some_and(|(repo, language)| repo == server.repo && language == server.language);
        if here && !matches!(server.state, LanguageState::Missing { .. } | LanguageState::Crashed { .. }) {
            self.help.failed = None;
        }
        here
    }

    /// Installs the program, or starts it again if the engine finds it.
    fn install(&mut self, (repo, language): Server, cx: &mut Context<Self>) {
        self.help.failed = None;
        let done = cx.attempt(Command::InstallLanguage { repo: repo.clone(), language: language.clone() });
        self.help.asked = Some(cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.help.asked = None;
                if let Err(refusal) = done {
                    this.help.failed = Some(((repo, language), words::refusal(&refusal).1));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The engine looks for the program each time that a window reads a file.
    fn look_again(&mut self, server: Server, tool: String, cx: &mut Context<Self>) {
        let Spot::File((repo, path), _) = self.spot.clone() else { return };
        self.help.failed = None;
        let answer = cx.ask(Query::File { repo, path, rev: None });
        self.help.asked = Some(cx.spawn(async move |this, cx| {
            let _ = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.help.asked = None;
                if matches!(cx.live().languages.get(&server), Some(LanguageState::Missing { .. })) {
                    this.help.failed = Some((server, format!("{tool} est toujours introuvable")));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn closed((repo, language): &Server, state: &LanguageState) -> (Option<RepoId>, String) {
        let everywhere = matches!(state, LanguageState::Missing { .. });
        ((!everywhere).then(|| repo.clone()), language.clone())
    }

    /// The line above the editor. `None` if the user has nothing to do or to know.
    pub(super) fn server_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let server = self.server()?;
        let language = server.1.clone();
        let state = cx.live().languages.get(&server)?.clone();
        let key = Self::closed(&server, &state);
        if cx.try_global::<Closed>().and_then(|closed| closed.0.get(&key)) == Some(&state) {
            return None;
        }
        let failed = self.help.failed.as_ref().filter(|(other, _)| *other == server).map(|(_, why)| why.clone());
        let busy = self.help.asked.is_some();
        let again = |label: &'static str| {
            let server = server.clone();
            let act = cx.listener(move |this, _: &ClickEvent, _, cx| this.install(server.clone(), cx));
            Button::new("server-install", label).small().busy(busy).on_click(act)
        };
        let (mark, title, detail, actions) = match &state {
            LanguageState::Missing { tool, command, megabytes, private: true } => {
                let install = again("Installer").tip(command.clone());
                let detail = format!("Pour les définitions, les références et les problèmes. {megabytes} Mo");
                (Self::mark(Icon::Warning, cx), format!("Il manque {tool}"), detail, vec![install.into_any_element()])
            }
            LanguageState::Missing { tool, command, private: false, .. } => {
                let look = {
                    let (server, tool) = (server.clone(), tool.clone());
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.look_again(server.clone(), tool.clone(), cx))
                };
                let copy = CopyButton::new("server-copy", command.clone(), "Copier la commande").label();
                let look = Button::new("server-look", "Vérifier").small().busy(busy).on_click(look);
                let actions = vec![copy.into_any_element(), look.into_any_element()];
                (Self::mark(Icon::Warning, cx), format!("Il manque {tool}"), command.clone(), actions)
            }
            LanguageState::Installing => {
                let tool = cx.live().tools.get(&language).cloned();
                let (tool, megabytes) = tool.unwrap_or_else(|| (format!("du serveur {language}"), 0));
                let size = if megabytes > 0 { format!("{megabytes} Mo") } else { String::new() };
                (Waves::new().into_any_element(), format!("Installation de {tool}"), size, Vec::new())
            }
            LanguageState::Crashed { reason } => {
                let title = format!("Le serveur {language} s’est arrêté");
                let restart = again("Relancer").into_any_element();
                (Dot::new(Tone::Bad).into_any_element(), title, reason.clone(), vec![restart])
            }
            LanguageState::Ready { warning: Some(warning) } => {
                let title = format!("Le serveur {language} ne lit pas tout");
                (Self::mark(Icon::Warning, cx), title, warning.clone(), Vec::new())
            }
            LanguageState::Starting
            | LanguageState::Loading { .. }
            | LanguageState::Ready { warning: None }
            | LanguageState::Stopped => return None,
        };
        let close = (state != LanguageState::Installing).then(|| {
            let hide = cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.default_global::<Closed>().0.insert(key.clone(), state.clone());
                cx.notify();
            });
            Button::icon("server-close", Icon::Close, "Masquer").small().on_click(hide)
        });
        let c = *cx.colors();
        let is_bad = failed.is_some();
        let detail = failed.unwrap_or(detail);
        let name = words::join([title.clone(), detail.clone()]);
        let line = div().id("server").test_support().role(accesskit::Role::Status).aria_label(name);
        let line = line
            .row()
            .flex_none()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(8.))
            .py(px(6.))
            .border_b_1()
            .border_color(c.line)
            .bg(c.raised)
            .child(div().flex().flex_none().items_center().justify_center().size(px(size::ICON_SMALL)).child(mark))
            .child(
                div()
                    .id("server-detail")
                    .col()
                    .fill()
                    .when(!detail.is_empty(), |el| el.tooltip(tip(detail.clone())))
                    .child(div().truncate().child(title))
                    .when(!detail.is_empty(), |el| {
                        let color = if is_bad { c.removed } else { c.text_faint };
                        el.child(div().truncate().type_small().text_color(color).child(detail))
                    }),
            )
            .child(div().row().flex_none().gap(px(6.)).children(actions).children(close));
        Some(line.into_any_element())
    }

    fn mark(glyph: Icon, cx: &App) -> AnyElement {
        icon(glyph).size(px(size::ICON_SMALL)).text_color(cx.colors().text_faint).into_any_element()
    }
}
