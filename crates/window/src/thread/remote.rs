//! Remote Control, in the line under the message box: claude.ai and the Claude app follow the thread and send messages
//! to it.

use super::ThreadView;
use crate::client::Ask as _;
use gpui_kit::ClipboardItem;
use protocol::{Command, Remote, ThreadId};
use ui::{
    pixel::{Link, Phone},
    prelude::*,
};

impl ThreadView {
    /// The item of Remote Control. `line` gives it the look of the other items of the line.
    pub(super) fn remote_item<E>(&self, line: E, cx: &mut Context<Self>) -> Option<AnyElement>
    where
        E: StatefulInteractiveElement + ParentElement + Styled + IntoElement + 'static,
    {
        let thread = self.thread(cx)?.clone();
        let c = *cx.colors();
        let phone = |link: Link| Points::<Phone>::new("phone", link);
        let item = match &thread.remote {
            Remote::Off => line
                .aria_label("Remote Control")
                .tooltip(tip("Follow and drive this thread from the Claude app"))
                .child(phone(Link::Off))
                .child("Remote")
                .on_click(set(thread.id.clone(), true)),
            // The link can take a while, so a click takes it back.
            Remote::Connecting => line
                .aria_label("Remote Control, connecting")
                .tooltip(tip("Click to cancel"))
                .child(phone(Link::Connecting))
                .child("Connecting")
                .on_click(set(thread.id.clone(), false)),
            Remote::On { url } => {
                let open = self.remote_menu;
                let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.remote_menu = !this.remote_menu;
                    cx.notify();
                });
                line.relative()
                    .aria_label("Remote Control, on")
                    .aria_expanded(open)
                    .text_color(c.link)
                    .when(open, |el| el.bg(c.raised))
                    .child(phone(Link::On))
                    .child("Remote on")
                    .on_click(toggle)
                    .when(open, |el| el.child(self.remote_menu(&thread.id, url, cx)))
            }
            Remote::Failed { error } => line
                .aria_label("Remote Control failed, try again")
                .text_color(c.removed)
                .tooltip(tip(format!("{error}. Click to try again.")))
                .child(icon(Icon::Warning).size(px(size::ICON_SMALL)))
                .child("Remote failed")
                .on_click(set(thread.id.clone(), true)),
        };
        Some(item.into_any_element())
    }

    fn remote_menu(&self, thread: &ThreadId, url: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let done = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.remote_menu = false;
                cx.notify();
            });
        };
        let (open, copy) = (url.to_owned(), url.to_owned());
        let (on_open, on_copy, on_off, on_close) = (done.clone(), done.clone(), done.clone(), done);
        let off = set(thread.clone(), false);
        let menu = Menu::new("remote-menu")
            .width(240.)
            .title("The Claude app lists this thread")
            .item("Open in claude.ai", move |_, _, cx| {
                cx.open_url(&open);
                on_open(cx);
            })
            .icon(Icon::External)
            .item("Copy link", move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                on_copy(cx);
            })
            .icon(Icon::Copy)
            .item("Turn off", move |event, window, cx| {
                off(event, window, cx);
                on_off(cx);
            })
            .icon(Icon::Close);
        floating(Place::AboveRight, menu, move |_, cx| on_close(cx))
    }
}

fn set(thread: ThreadId, on: bool) -> impl Fn(&ClickEvent, &mut Window, &mut App) + Clone + 'static {
    move |_, _, cx| cx.command(Command::SetRemote { thread: thread.clone(), on })
}
