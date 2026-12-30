//! The menu of a message of the user. The message changes and leaves again, the conversation goes back to it, the files
//! come back alone, or a new thread continues the conversation from it. Claude forgets what follows the point.

use super::{Piece, ThreadView};
use crate::{
    client::Ask as _,
    go::{self, Target},
    keys, words,
};
use gpui_kit::{actions, component::input::TextareaState};
use protocol::{Command, Origin, ThreadId, TurnId, TurnState, replica::OpenThread};
use std::collections::BTreeSet;
use ui::{Place, prelude::*};

actions!(message, [EditMessage, ResumeHere, BranchHere]);

/// The keys of the open menu of a message.
pub const CONTEXT: &str = "MessageMenu";

/// The lines of the text area of a message that changes.
const ROWS: (usize, usize) = (2, 12);
const BUSY: &str = "Stop Claude first";
/// The files that show by their name before a restore.
const NAMES: usize = 3;

/// What replaces a message, or shows under it, after a choice in its menu.
pub(super) enum Back {
    Edit { at: u32, input: Entity<TextareaState>, files: bool },
    Resume { at: u32, files: bool },
}

impl Back {
    fn at(&self) -> u32 {
        match self {
            Self::Edit { at, .. } | Self::Resume { at, .. } => *at,
        }
    }
}

/// A choice of the menu that cuts the conversation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Edit,
    Resume,
    Branch,
}

/// The turns from a point: the messages that Claude read, and the files that they changed.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Rest {
    pub messages: usize,
    pub files: Vec<String>,
}

pub(super) fn rest(open: &OpenThread, from: u32) -> Rest {
    let mut files = BTreeSet::new();
    let mut messages = 0;
    for turn in open.turns.range(from..).map(|(_, turn)| turn) {
        messages += usize::from(turn.origin.calls_claude());
        files.extend(turn.changed.iter().map(|file| (&file.path, &file.repo)));
    }
    Rest { messages, files: files.into_iter().map(|(path, _)| path.clone()).collect() }
}

fn busy(open: &OpenThread) -> bool {
    open.turns.values().any(|turn| turn.state.is_open() && turn.state != TurnState::Queued)
}

/// "the next 3 messages", "the next message".
fn following(count: usize) -> String {
    if count == 1 { "the next message".into() } else { format!("the next {count} messages") }
}

fn gone(count: usize) -> &'static str {
    if count == 1 { "It leaves the thread." } else { "They leave the thread." }
}

/// The label of the switch that puts the files back. `when` is "before" or "after" the message.
fn put_back(count: usize, when: &str) -> String {
    match count {
        1 => format!("Also restore the file to {when} this message"),
        _ => format!("Also restore the {count} files to {when} this message"),
    }
}

/// `cart.ts, total.ts and 2 more`
fn named(files: &[String]) -> String {
    let names: Vec<&str> = files.iter().take(NAMES).map(|path| words::file_name(path)).collect();
    match files.len().saturating_sub(NAMES) {
        0 => names.join(", "),
        more => format!("{} and {more} more", names.join(", ")),
    }
}

impl ThreadView {
    pub(super) fn menu_button(&self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let opened = self.menu == Some((at, None));
        let toggle = cx.listener(move |this, _: &ClickEvent, window, cx| this.open_menu(at, None, window, cx));
        div()
            .relative()
            .child(Button::icon(("message-menu", at as usize), Icon::More, "Message actions").small().on_click(toggle))
            .when(opened, |el| {
                let close = cx.listener(|this, _: &(), window, cx| this.close_menu(window, cx));
                let close = move |window: &mut Window, cx: &mut App| close(&(), window, cx);
                el.child(floating(Place::BelowRight, self.menu_with_keys(at, cx), close))
            })
            .into_any_element()
    }

    /// The menu of a right click on the message.
    pub(super) fn menu_at(&self, at: u32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (open, Some(point)) = self.menu? else { return None };
        if open != at {
            return None;
        }
        let close = cx.listener(|this, _: &(), window, cx| this.close_menu(window, cx));
        let close = move |window: &mut Window, cx: &mut App| close(&(), window, cx);
        Some(floating_at(point, self.menu_with_keys(at, cx), close).into_any_element())
    }

    /// The menu, and the keys that choose in it.
    fn menu_with_keys(&self, at: u32, cx: &mut Context<Self>) -> Div {
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(move |this, _: &EditMessage, window, cx| this.choose(at, Choice::Edit, window, cx)))
            .on_action(cx.listener(move |this, _: &ResumeHere, window, cx| this.choose(at, Choice::Resume, window, cx)))
            .on_action(cx.listener(move |this, _: &BranchHere, window, cx| this.choose(at, Choice::Branch, window, cx)))
            .child(self.message_menu(at, cx))
    }

    /// A message of the user, when no turn runs. Going back needs a turn after the message.
    fn can(&self, at: u32, choice: Choice, cx: &App) -> bool {
        let Some(open) = cx.replica().open.get(&self.id) else { return false };
        let mine = open.turns.get(&at).is_some_and(|turn| turn.origin == Origin::You);
        let later = open.turns.range(at + 1..).next().is_some();
        mine && !busy(open) && (choice != Choice::Resume || later)
    }

    fn choose(&mut self, at: u32, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(at, choice, cx) {
            return;
        }
        self.menu = None;
        match choice {
            Choice::Edit => self.edit_message(at, window, cx),
            Choice::Resume => self.ask_resume(at, window, cx),
            Choice::Branch => self.branch_here(at, cx),
        }
        cx.notify();
    }

    pub(super) fn open_menu(
        &mut self,
        at: u32,
        point: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let again = self.menu == Some((at, None)) && point.is_none();
        self.menu = (!again).then_some((at, point));
        if self.menu.is_some() {
            // The button of the menu takes the keyboard on the press of the mouse, after this click.
            let focus = self.menu_focus.clone();
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        if self.back.is_none() {
            self.composer.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn message_menu(&self, at: u32, cx: &mut Context<Self>) -> Menu {
        let replica = cx.replica();
        let open = replica.open.get(&self.id);
        let turn = open.and_then(|open| open.turns.get(&at)).cloned();
        let is_busy = open.is_some_and(busy);
        let later = open.map(|open| rest(open, at + 1)).unwrap_or_default();
        let changed = open.map(|open| rest(open, at).files).unwrap_or_default();
        let has_later = open.is_some_and(|open| open.turns.range(at + 1..).next().is_some());
        let this = cx.weak_entity();
        let act = |choice: Choice| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.choose(at, choice, window, cx));
            }
        };
        let detail = |text: String| if is_busy { BUSY.to_string() } else { text };
        let mut menu = Menu::new("message-actions").width(300.).keyboard(&self.menu_focus);
        let Some(turn) = turn else { return menu };
        if turn.origin == Origin::You {
            menu = menu
                .item("Edit and rerun", act(Choice::Edit))
                .icon(Icon::Edit)
                .key(keys::of::<EditMessage>(cx))
                .detail(detail("New text replaces this one".into()))
                .disabled(is_busy);
            if has_later {
                menu = menu
                    .item("Resume from here", act(Choice::Resume))
                    .icon(Icon::Restore)
                    .key(keys::of::<ResumeHere>(cx))
                    .detail(detail(format!("Claude forgets {}", following(later.messages))))
                    .disabled(is_busy);
            }
            menu = menu
                .item("New thread from here", act(Choice::Branch))
                .icon(Icon::Branch)
                .key(keys::of::<BranchHere>(cx))
                .detail(detail("This thread stays as is".into()))
                .disabled(is_busy);
        }
        if let Some(checkpoint) = turn.checkpoint {
            let this = this.clone();
            let restore = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.command(Command::Restore { checkpoint: checkpoint.clone() });
                let _ = this.update(cx, |this, cx| this.close_menu(window, cx));
            };
            menu = menu
                .item("Restore files only", restore)
                .icon(Icon::Changes)
                .detail(detail(match named(&changed).as_str() {
                    "" => "As before this message".into(),
                    names => format!("{names}, with your own changes"),
                }))
                .disabled(is_busy)
                .apart();
        }
        menu
    }

    fn edit_message(&mut self, at: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = self.turn(at, cx).cloned() else { return };
        let files = cx.replica().open.get(&self.id).is_some_and(|open| !rest(open, at).files.is_empty());
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1));
        write_text(&input, turn.text, window, cx);
        input.focus_handle(cx).focus(window, cx);
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        self.back = Some(Back::Edit { at, input, files });
        self.measure_message(at, cx);
    }

    fn ask_resume(&mut self, at: u32, window: &mut Window, cx: &mut Context<Self>) {
        let files = cx.replica().open.get(&self.id).is_some_and(|open| !rest(open, at + 1).files.is_empty());
        self.back = Some(Back::Resume { at, files });
        self.back_focus.focus(window, cx);
        self.measure_message(at, cx);
    }

    /// The new thread exists once the engine found the answer of Claude to keep. It opens then.
    fn branch_here(&mut self, at: u32, cx: &mut Context<Self>) {
        let Some(turn) = self.turn(at, cx).map(|turn| turn.id.clone()) else { return };
        let id = ThreadId::new();
        self.branch = Some(id.clone());
        cx.command(Command::Branch { id, thread: self.id.clone(), turn });
    }

    pub(super) fn open_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.branch.clone().filter(|id| cx.replica().threads.contains_key(id)) else { return };
        self.branch = None;
        window.dispatch_action(Box::new(go::Go(Target::Thread(id))), cx);
    }

    fn close_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(back) = self.back.take() else { return };
        self.composer.focus_handle(cx).focus(window, cx);
        self.measure_message(back.at(), cx);
    }

    fn measure_message(&mut self, at: u32, cx: &mut Context<Self>) {
        self.list.pause_following_tail();
        let index = self.pieces.iter().position(|piece| matches!(piece, Piece::You { turn, .. } if *turn == at));
        if let Some(index) = index {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
    }

    fn rewind(&mut self, at: u32, files: bool, text: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = self.turn(at, cx).map(|turn| turn.id.clone()) else { return };
        self.rerun = text.clone().map(|text| (turn.clone(), text));
        let sent = cx.command_result(Command::Rewind { thread: self.id.clone(), turn, files, text });
        cx.spawn_in(window, async move |this, cx| {
            if sent.await.is_err() {
                let _ = this.update_in(cx, |this, window, cx| this.not_rerun(window, cx));
            }
        })
        .detach();
        self.close_back(window, cx);
        self.list.set_follow_mode(FollowMode::Tail);
        self.list.scroll_to_end();
    }

    /// The engine looks for the answer to keep after it took the command, so its refusal comes later. The new text goes to
    /// the message box.
    pub(super) fn not_rerun(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, text)) = self.rerun.take() {
            self.write_again(&text, window, cx);
        }
    }

    /// The old message left the thread, so the new one took its place.
    pub(super) fn forget_rerun(&mut self, cx: &App) {
        let open = cx.replica().open.get(&self.id);
        let stays = |old: &TurnId| open.is_some_and(|open| open.turns.values().any(|turn| turn.id == *old));
        self.rerun.take_if(|(old, _)| !stays(old));
    }

    fn send_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Back::Edit { at, input, files }) = &self.back else { return };
        let text = input.read(cx).value().trim().to_string();
        if !text.is_empty() {
            let (at, files) = (*at, *files);
            self.rewind(at, files, Some(text), window, cx);
        }
    }

    /// Escape closes the text area only while it holds the text of the message, so no change is lost.
    fn edit_keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Back::Edit { at, input, .. }) = &self.back else { return };
        let same = self.turn(*at, cx).is_some_and(|turn| turn.text.trim() == input.read(cx).value().trim());
        match event.keystroke.key.as_str() {
            "enter" if event.keystroke.modifiers.secondary(cx) => self.send_edit(window, cx),
            "escape" if same => self.close_back(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The switch that puts the files back too. Its state lives in `back`.
    fn files_switch(&self, changed: &[String], when: &str, on: bool, cx: &mut Context<Self>) -> Div {
        let label = put_back(changed.len(), when);
        let toggle = cx.listener(|this, on: &bool, _, cx| {
            if let Some(Back::Edit { files, .. } | Back::Resume { files, .. }) = &mut this.back {
                *files = *on;
            }
            cx.notify();
        });
        // The restore puts back whole files, and the user can work in the same ones.
        let warning = if on { ". Your own changes in them go too." } else { "" };
        let names = SharedString::from(format!("{}{warning}", named(changed)));
        let names = div()
            .id("back-names")
            .test_support()
            .aria_label(names.clone())
            .text_color(cx.colors().text_faint)
            .child(names);
        div()
            .row()
            .items_start()
            .gap(px(8.))
            .type_small()
            .text_color(cx.colors().text_soft)
            .child(
                Switch::new("back-files", label.clone(), on).on_toggle(move |on, window, cx| toggle(&on, window, cx)),
            )
            .child(div().fill().min_w_0().col().gap(px(2.)).child(label).child(names))
    }

    fn back_frame(cx: &App) -> Div {
        let c = *cx.colors();
        div()
            .col()
            .gap(px(10.))
            .border_1()
            .border_color(c.line_strong)
            .rounded(px(size::RADIUS_CARD))
            .px(px(12.))
            .py(px(10.))
    }

    /// The text area in place of the message, with the choice of the files and what Claude forgets.
    pub(super) fn edit_box(&self, at: u32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Back::Edit { at: editing, input, files }) = &self.back else { return None };
        if *editing != at {
            return None;
        }
        let c = *cx.colors();
        let open = cx.replica().open.get(&self.id);
        let changed = open.map(|open| rest(open, at)).unwrap_or_default();
        let later = open.map(|open| rest(open, at + 1)).unwrap_or_default();
        let is_busy = open.is_some_and(busy);
        let empty = input.read(cx).value().trim().is_empty();
        let forgets = (later.messages > 0).then(|| format!("Claude forgets {}.", following(later.messages)));
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| this.close_back(window, cx));
        let send = cx.listener(|this, _: &ClickEvent, window, cx| this.send_edit(window, cx));
        let element = Self::back_frame(cx)
            .id(("edit-message", at as usize))
            .test_support()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| this.edit_keys(event, window, cx)))
            .bg(c.raised)
            .child(text_area(input, "Edited message"))
            .children(forgets.map(|text| div().type_small().text_color(c.text_faint).child(text)))
            .when(!changed.files.is_empty(), |el| el.child(self.files_switch(&changed.files, "before", *files, cx)))
            .child(
                div()
                    .row()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.))
                    .child(Button::new("edit-cancel", "Cancel").small().quiet().on_click(cancel))
                    .child(
                        Button::new("edit-send", "Rerun")
                            .small()
                            .primary()
                            .disabled(empty || is_busy)
                            .key(keys::fixed("secondary-enter", cx))
                            .on_click(send),
                    ),
            );
        Some(element.into_any_element())
    }

    /// The card under the message that asks before the turns after it go.
    pub(super) fn resume_card(&self, at: u32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Back::Resume { at: asked, files }) = &self.back else { return None };
        if *asked != at {
            return None;
        }
        let (c, files) = (*cx.colors(), *files);
        let open = cx.replica().open.get(&self.id);
        let later = open.map(|open| rest(open, at + 1)).unwrap_or_default();
        let is_busy = open.is_some_and(busy);
        let forgets = format!("Claude forgets {}. {}", following(later.messages), gone(later.messages));
        let resume = cx.listener(move |this, _: &ClickEvent, window, cx| this.rewind(at, files, None, window, cx));
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| this.close_back(window, cx));
        let keys = cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "enter" && !is_busy {
                cx.stop_propagation();
                this.rewind(at, files, None, window, cx);
            }
        });
        let element = Self::back_frame(cx)
            .id(("resume-card", at as usize))
            .test_support()
            .track_focus(&self.back_focus)
            .on_key_down(keys)
            .mt(px(8.))
            .bg(c.pane)
            .child(forgets)
            .when(!later.files.is_empty(), |el| el.child(self.files_switch(&later.files, "after", files, cx)))
            .child(
                div()
                    .row()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(6.))
                    .child(Button::new("resume-cancel", "Cancel").small().quiet().on_click(cancel))
                    .child(
                        Button::new("resume-here", "Resume from here")
                            .small()
                            .primary()
                            .disabled(is_busy)
                            .key(keys::fixed("enter", cx))
                            .on_click(resume),
                    ),
            );
        Some(element.into_any_element())
    }

    /// The lines at the top of a thread that continues the conversation of another one.
    pub(super) fn branched(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(from) = self.thread(cx).and_then(|thread| thread.branched_from.clone()) else {
            return gpui_kit::Empty.into_any_element();
        };
        let c = *cx.colors();
        let title = cx.replica().threads.get(&from.thread).map(|thread| thread.title.clone());
        let head = match &title {
            Some(title) => format!("Continues “{title}”"),
            None => "Continues a closed thread".into(),
        };
        div()
            .col()
            .gap(px(2.))
            .child(
                div()
                    .row()
                    .gap(px(8.))
                    .min_h(px(24.))
                    .text_color(c.text_soft)
                    .child(icon(Icon::Branch).size(px(size::ICON_SMALL)).text_color(c.text_faint))
                    .child(div().fill().min_w_0().truncate().child(head))
                    .when(title.is_some(), |el| {
                        el.child(
                            Button::new("branched-from", "Open")
                                .small()
                                .quiet()
                                .on_click(go::go(Target::Thread(from.thread))),
                        )
                    }),
            )
            .child(
                div()
                    .pl(px(size::ICON_SMALL + 8.))
                    .type_small()
                    .text_color(c.text_faint)
                    .child("Claude remembers the conversation up to the chosen message, not after."),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{FileStat, Turn, fixtures::*};

    fn open(turns: Vec<Turn>) -> OpenThread {
        OpenThread { turns: turns.into_iter().map(|turn| (turn.index, turn)).collect(), ..OpenThread::default() }
    }

    fn stat(path: &str) -> FileStat {
        FileStat { repo: "r".into(), path: path.into(), old_path: None, added: 1, removed: 0 }
    }

    #[test]
    fn the_rest_counts_the_messages_to_claude_and_each_file_once() {
        let thread = thread("a");
        let note = Turn {
            origin: Origin::Restored { checkpoint: "c".into(), files: 1, block: None },
            ..turn("n", &thread, 2)
        };
        let open = open(vec![
            Turn { changed: vec![stat("a.ts")], ..turn("t0", &thread, 0) },
            Turn { changed: vec![stat("a.ts"), stat("b.ts")], ..turn("t1", &thread, 1) },
            note,
            Turn { changed: vec![stat("b.ts")], ..turn("t3", &thread, 3) },
        ]);
        let files = ["a.ts", "b.ts"].map(String::from).to_vec();
        assert_eq!(rest(&open, 1), Rest { messages: 2, files: files.clone() });
        assert_eq!(rest(&open, 0), Rest { messages: 3, files });
        assert_eq!(rest(&open, 4), Rest::default());
    }

    #[test]
    fn the_counts_read_well() {
        assert_eq!(following(1), "the next message");
        assert_eq!(following(3), "the next 3 messages");
        assert_eq!(gone(1), "It leaves the thread.");
        assert_eq!(put_back(1, "after"), "Also restore the file to after this message");
        assert_eq!(put_back(3, "before"), "Also restore the 3 files to before this message");
        let files = ["src/a.ts", "src/b.ts", "lib/c.ts", "d.ts", "e.ts"].map(String::from);
        assert_eq!(named(&files[..1]), "a.ts");
        assert_eq!(named(&files[..3]), "a.ts, b.ts, c.ts");
        assert_eq!(named(&files), "a.ts, b.ts, c.ts and 2 more");
    }
}
