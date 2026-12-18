//! Claude Code is missing or too old: what is wrong, the command that installs it, and a new check. A page that sends
//! something to Claude shows this card.

use crate::{
    client::{Ask as _, News},
    words,
};
use protocol::{ClaudeHealth, Command, Live};
use ui::prelude::*;

const INSTALL: &str = "curl -fsSL https://claude.ai/install.sh | bash";
const UPDATE: &str = "claude update";

#[derive(Debug, PartialEq)]
pub struct Need {
    pub title: String,
    pub detail: String,
    pub command: &'static str,
}

/// `None` if Claude Code works, or if the engine still looks for it.
pub fn need(claude: &ClaudeHealth) -> Option<Need> {
    let ClaudeHealth { path, version, wanted, ok } = claude;
    if *ok || !claude.is_checked() {
        return None;
    }
    let at_least = format!("Il faut la version {wanted} ou plus.");
    Some(match (path, version) {
        (None, _) => Need { title: "Claude Code est introuvable".into(), detail: at_least, command: INSTALL },
        (Some(path), None) => Need {
            title: "Claude Code ne donne pas sa version".into(),
            detail: format!("Le programme est {}. {at_least}", words::path(path)),
            command: INSTALL,
        },
        (Some(_), Some(version)) => {
            Need { title: format!("Claude Code {version} est trop ancien"), detail: at_least, command: UPDATE }
        }
    })
}

pub struct Health {
    checking: Option<Task<()>>,
    /// The user checked again and the same problem is there.
    same: bool,
    _news: Subscription,
}

impl Health {
    pub fn new(cx: &mut App) -> Entity<Self> {
        let client = cx.client();
        cx.new(|cx| Self {
            checking: None,
            same: false,
            _news: cx.subscribe(&client, |this: &mut Self, _, news, cx| match news {
                News::Loaded => cx.notify(),
                News::Live(live) if matches!(&**live, Live::Claude(_)) => {
                    this.same = false;
                    cx.notify();
                }
                _ => {}
            }),
        })
    }

    pub fn is_checking(&self) -> bool {
        self.checking.is_some()
    }

    pub fn check(&mut self, cx: &mut Context<Self>) {
        self.same = false;
        let done = cx.command_result(Command::CheckClaude);
        self.checking = Some(cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.checking = None;
                this.same = done.is_ok() && need(&cx.replica().claude).is_some();
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn again(&self, cx: &mut Context<Self>) -> Button {
        let check = cx.listener(|this, _: &ClickEvent, _, cx| this.check(cx));
        Button::new("claude-check", "Vérifier à nouveau").small().busy(self.is_checking()).on_click(check)
    }

    fn note(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let text = "Rien n’a changé. Lance la commande dans un terminal, puis vérifie.";
        let note = div().id("claude-same").test_support().type_small().text_color(cx.colors().text_faint).child(text);
        self.same.then_some(note)
    }

    /// The command, the button that checks again and the result of the last check.
    pub fn actions(&self, need: &Need, cx: &mut Context<Self>) -> Div {
        let command = command_line("claude-command", need.command, cx).fill();
        let line = div().row().gap(px(8.)).child(command).child(self.again(cx));
        div().col().gap(px(6.)).child(line).children(self.note(cx))
    }
}

impl Render for Health {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(need) = need(&cx.replica().claude) else { return div() };
        let name = format!("{}. {}", need.title, need.detail);
        let text = div()
            .col()
            .fill()
            .child(div().strong().child(need.title.clone()))
            .child(div().type_small().text_color(cx.colors().text_soft).child(need.detail.clone()));
        let dot = div().pt(px(7.)).child(Dot::new(Tone::Signal));
        let head = div().flex().items_start().gap(px(8.)).child(dot).child(text).child(self.again(cx));
        let card = div().id("claude-need").test_support().role(accesskit::Role::Alert).aria_label(name);
        let card = card.card(cx).col().gap(px(10.)).px(px(12.)).py(px(10.)).child(head);
        let card = card.child(command_line("claude-command", need.command, cx)).children(self.note(cx));
        div().w_full().pb(px(8.)).child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_missing_and_how_to_get_it() {
        let known = ClaudeHealth {
            path: Some("/bin/claude".into()),
            version: Some("2.0.9".into()),
            wanted: "2.1".into(),
            ok: false,
        };
        let old = need(&known).unwrap();
        assert_eq!((old.title.as_str(), old.command), ("Claude Code 2.0.9 est trop ancien", UPDATE));
        assert!(old.detail.contains("2.1"));
        assert_eq!(need(&ClaudeHealth { path: None, version: None, ..known.clone() }).unwrap().command, INSTALL);
        assert_eq!(need(&ClaudeHealth { ok: true, ..known }), None);
        assert_eq!(need(&ClaudeHealth::default()), None, "the engine did not look yet");
    }
}
