//! The box at the bottom of the swarm. Its button picks the member that gets the post, and so does `@` in the text.

use super::{TeamPanel, View};
use crate::{
    client::Ask as _,
    team::{self, Agent},
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, Member, PostId, replica::OpenThread};
use ui::prelude::*;

const MENU_WIDTH: f32 = 280.;

/// A member that a post can go to. `None` is all of them.
struct Choice {
    member: Option<Member>,
    name: String,
    detail: String,
}

impl TeamPanel {
    pub(super) fn post_box(
        &self,
        field: &Entity<InputState>,
        open: &OpenThread,
        team: &[Agent],
        cx: &Context<Self>,
    ) -> PostBox {
        if let Some(question) = self.answering.as_ref().and_then(|id| open.posts.get(id)) {
            let name = team::name_of(&question.from, team);
            let text = question.text.lines().next().unwrap_or_default();
            let cancel = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.answering = None;
                cx.notify();
            });
            return PostBox::new(field, name.clone()).answering(format!("Answer to {name}: {text}"), cancel);
        }
        let to = self.to.as_ref().map_or_else(|| "All agents".into(), |member| team::name_of(member, team));
        let text = field.read(cx).value().to_string();
        let mention = mention(&text);
        let choices = choices(team, mention);
        let shown = (self.choosing || mention.is_some()) && !choices.is_empty();
        let menu = shown.then(|| {
            let close = cx.listener(|this, _: &(), _, cx| {
                this.choosing = false;
                cx.notify();
            });
            floating(Place::Above, self.menu(choices, mention.is_some(), cx), move |window, cx| close(&(), window, cx))
        });
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.choosing = !this.choosing;
            cx.notify();
        });
        PostBox::new(field, to).on_to(toggle).menu(menu)
    }

    fn menu(&self, choices: Vec<Choice>, typed: bool, cx: &Context<Self>) -> Menu {
        choices.into_iter().enumerate().fold(Menu::new("post-to-menu").width(MENU_WIDTH), |menu, (at, choice)| {
            let checked = choice.member == self.to;
            let member = choice.member.clone();
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(member.clone(), window, cx));
            let menu = menu.item(choice.name, pick).checked(checked);
            let menu = if choice.detail.is_empty() { menu } else { menu.detail(choice.detail) };
            if typed && at == 0 { menu.key("Enter") } else { menu }
        })
    }

    /// The post goes to `member`. A name after `@` leaves the text.
    fn pick(&mut self, member: Option<Member>, window: &mut Window, cx: &mut Context<Self>) {
        self.to = member;
        self.choosing = false;
        let field = self.field(window, cx);
        let text = field.read(cx).value().to_string();
        if let Some(word) = mention(&text) {
            let kept = text.get(..text.len() - word.len() - 1).unwrap_or_default().to_string();
            field.update(cx, |field, cx| field.set_value(kept, window, cx));
        }
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    /// Answers a question of an agent in the box of the swarm.
    pub fn answer(&mut self, question: PostId, window: &mut Window, cx: &mut Context<Self>) {
        self.show(None, cx);
        self.answering = Some(question);
        self.view = View::Posts;
        let field = self.field(window, cx);
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(super) fn field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(field) = &self.field {
            return field.clone();
        }
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Write, or @ to pick an agent"));
        let events = cx.subscribe_in(&field, window, |this, field, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.enter(field, window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        self.field = Some(field.clone());
        self.field_events = Some(events);
        field
    }

    /// Picks the first member that `@` finds, or sends the post.
    fn enter(&mut self, field: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let text = field.read(cx).value().to_string();
        let first = mention(&text).and_then(|word| {
            let replica = cx.replica();
            let open = replica.open.get(&self.thread)?;
            choices(&team::of(open), Some(word)).into_iter().next().map(|choice| choice.member)
        });
        match first {
            Some(member) => self.pick(member, window, cx),
            None => self.send_post(window, cx),
        }
    }

    fn send_post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.field.clone() else { return };
        let text = field.read(cx).value().trim().to_string();
        let post = {
            let replica = cx.replica();
            let Some(open) = replica.open.get(&self.thread) else { return };
            match (&self.answering, &self.to) {
                (Some(question), _) => (None, text, Some(question.clone())),
                (None, Some(member)) => (Some(member.clone()), text, None),
                (None, None) => {
                    let (to, text) = team::addressee(&text, &team::of(open));
                    (to, text, None)
                }
            }
        };
        let (to, text, answers) = post;
        if text.is_empty() {
            return;
        }
        cx.command(Command::Post { thread: self.thread.clone(), to, text, answers });
        field.update(cx, |field, cx| field.set_value("", window, cx));
        self.answering = None;
        self.choosing = false;
        self.view = View::Posts;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }
}

/// The word after `@` at the end of the text, while the user types it.
fn mention(text: &str) -> Option<&str> {
    let word = text.rsplit(char::is_whitespace).next()?;
    word.strip_prefix('@')
}

/// All the agents, Claude, then each agent. A word after `@` keeps the members whose name has it.
fn choices(team: &[Agent], typed: Option<&str>) -> Vec<Choice> {
    let all = [
        Choice { member: None, name: "All agents".into(), detail: String::new() },
        Choice { member: Some(Member::Claude), name: "Claude".into(), detail: String::new() },
    ];
    let agents = team.iter().rev().map(|agent| Choice {
        member: Some(Member::Agent(agent.call().into())),
        name: agent.name(),
        detail: agent.state().word().into(),
    });
    let typed = typed.map(str::to_lowercase);
    let fits = |choice: &Choice| typed.as_ref().is_none_or(|typed| choice.name.to_lowercase().contains(typed.as_str()));
    all.into_iter().chain(agents).filter(fits).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_after_a_sign_at_the_end_is_the_name_to_find() {
        assert_eq!(mention("tell @ben"), Some("ben"));
        assert_eq!(mention("@"), Some(""));
        assert_eq!(mention("tell @ben now"), None);
        assert_eq!(mention("tell @ben "), None);
        assert_eq!(mention("mail a@b"), None);
    }
}
