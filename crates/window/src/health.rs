//! Claude Code is missing, too old or signed out: what is wrong and what corrects it. A page that sends something to
//! Claude shows this card.

use crate::{
    client::{Ask as _, News},
    words,
};
use protocol::{ClaudeHealth, Command, Live, Login};
use ui::prelude::*;

const INSTALL: &str = "curl -fsSL https://claude.ai/install.sh | bash";
const UPDATE: &str = "claude update";

#[derive(Debug, PartialEq)]
pub struct Need {
    pub title: String,
    pub detail: String,
    pub fix: Fix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// A command for a terminal.
    Run(&'static str),
    SignIn,
    /// The browser has the next step.
    Wait,
}

/// `None` if Claude Code works, or if the engine still looks for it.
pub fn need(claude: &ClaudeHealth) -> Option<Need> {
    let ClaudeHealth { path, version, wanted, ok, login, .. } = claude;
    if *ok {
        return login_need(login);
    }
    if !claude.is_checked() {
        return None;
    }
    let at_least = format!("Needs {wanted} or later.");
    Some(match (path, version) {
        (None, _) => Need { title: "Claude Code not found".into(), detail: at_least, fix: Fix::Run(INSTALL) },
        (Some(path), None) => Need {
            title: "Claude Code gives no version".into(),
            detail: format!("Program: {}. {at_least}", words::path(path)),
            fix: Fix::Run(INSTALL),
        },
        (Some(_), Some(version)) => {
            Need { title: format!("Claude Code {version} is too old"), detail: at_least, fix: Fix::Run(UPDATE) }
        }
    })
}

fn login_need(login: &Login) -> Option<Need> {
    let need = |title: &str, detail: String, fix| Some(Need { title: title.into(), detail, fix });
    match login {
        Login::Fine => None,
        Login::Out => need("Claude is signed out", "Sign in, and it goes on where it stopped.".into(), Fix::SignIn),
        Login::Waiting => need("Signing in", "Finish in your browser.".into(), Fix::Wait),
        Login::Failed { reason } => need("Sign-in failed", words::sentence(reason), Fix::SignIn),
    }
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

    /// What the user does about the login. `None` for the other needs.
    fn login(fix: Fix) -> Option<Button> {
        match fix {
            Fix::Run(_) => None,
            Fix::SignIn => {
                let sign_in = Button::new("claude-sign-in", "Sign in").primary().small();
                Some(sign_in.on_click(|_, _, cx| cx.command(Command::SignIn)))
            }
            Fix::Wait => {
                let cancel = Button::new("claude-cancel-sign-in", "Cancel").small();
                Some(cancel.on_click(|_, _, cx| cx.command(Command::CancelSignIn)))
            }
        }
    }

    fn again(&self, cx: &mut Context<Self>) -> Button {
        let check = cx.listener(|this, _: &ClickEvent, _, cx| this.check(cx));
        Button::new("claude-check", "Check again").small().busy(self.is_checking()).on_click(check)
    }

    fn note(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let text = "No change. Run the command in a terminal, then check again.";
        let note = div().id("claude-same").test_support().type_small().text_color(cx.colors().text_faint).child(text);
        self.same.then_some(note)
    }

    /// The command, the button that checks again and the result of the last check, or the sign-in.
    pub fn actions(&self, need: &Need, cx: &mut Context<Self>) -> Div {
        let line = div().row().gap(px(8.));
        let line = match need.fix {
            Fix::Run(command) => line.child(command_line("claude-command", command, cx).fill()).child(self.again(cx)),
            Fix::SignIn | Fix::Wait => line.children(Self::login(need.fix)),
        };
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
        let button = Self::login(need.fix).unwrap_or_else(|| self.again(cx));
        let head = div().flex().items_start().gap(px(8.)).child(dot).child(text).child(button);
        let card = div().id("claude-need").test_support().role(accesskit::Role::Alert).aria_label(name);
        let card = card.card(cx).col().gap(px(10.)).px(px(12.)).py(px(10.)).child(head);
        let card = match need.fix {
            Fix::Run(command) => card.child(command_line("claude-command", command, cx)).children(self.note(cx)),
            Fix::SignIn | Fix::Wait => card,
        };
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
            ..ClaudeHealth::default()
        };
        let old = need(&known).unwrap();
        assert_eq!((old.title.as_str(), old.fix), ("Claude Code 2.0.9 is too old", Fix::Run(UPDATE)));
        assert!(old.detail.contains("2.1"));
        let missing = need(&ClaudeHealth { path: None, version: None, ..known.clone() }).unwrap();
        assert_eq!(missing.fix, Fix::Run(INSTALL));
        let signed = |login| need(&ClaudeHealth { ok: true, login, ..known.clone() }).map(|need| need.fix);
        assert_eq!(signed(Login::Fine), None);
        assert_eq!(signed(Login::Out), Some(Fix::SignIn));
        assert_eq!(signed(Login::Waiting), Some(Fix::Wait));
        assert_eq!(signed(Login::Failed { reason: "Nobody signed in".into() }), Some(Fix::SignIn));
        assert_eq!(need(&ClaudeHealth::default()), None, "the engine did not look yet");
    }
}
