//! The errors by what the user has to do, under the session that reads them.

use super::{
    FaultsPage,
    facts::{self, Entry, Kind, Watch},
    link,
};
use crate::{
    client::Ask as _,
    go::{self, Section, Target},
    words,
};
use accesskit::Role;
use gpui_kit::TestSupportExt as _;
use protocol::{Command, Fault, FaultId, FaultState, Maintainer};
use ui::prelude::*;

/// Why no study starts.
fn idle(watch: Watch) -> Option<String> {
    match watch {
        Watch::On => None,
        Watch::Off => Some("No session looks for the causes.".into()),
        Watch::Paused => Some("Paused. Claude does not study the new errors.".into()),
        Watch::Opening => Some("Opening the source folder.".into()),
        Watch::Full(count) => {
            Some(format!("Limit of this hour: {}. The other errors wait.", words::count(count as usize, "study")))
        }
    }
}

pub fn mark(fault: &Fault) -> FaultMark {
    match fault.state {
        FaultState::Studying | FaultState::Fixing => FaultMark::Works,
        _ => match Kind::of(fault) {
            Kind::Cured => FaultMark::Asks,
            Kind::App | Kind::Unsorted => FaultMark::None,
            Kind::Outside | Kind::Fixed | Kind::Ignored => FaultMark::Closed,
        },
    }
}

pub fn row_id(fault: &FaultId) -> String {
    format!("fault-{fault}")
}

impl FaultsPage {
    pub(super) fn errors(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let item = cx.processor(|this: &mut Self, at: usize, _, cx| this.entry(at, cx));
        let rows = list(self.list.clone(), item).size_full().pb(px(20.));
        fault_list("App errors", self.link(cx), idle(self.watch), rows, cx)
            .id("fault-list")
            .test_support()
            .role(Role::List)
            .aria_label("Errors, fixes first")
    }

    /// Where the errors go, or the button that chooses it.
    fn link(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(maintainer) = cx.replica().settings.maintainer.clone() else {
            let link = Button::new("link", "Link session").on_click(|_, _, cx| link::pick_source(cx));
            return link.tip("Choose the source folder of the app").into_any_element();
        };
        let this = cx.weak_entity();
        let Maintainer { thread, source, on, .. } = maintainer;
        let title = thread.as_ref().and_then(|thread| cx.replica().threads.get(thread)).map(words::thread_title);
        let menu = |menu: Menu| {
            let open = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                if let Some(thread) = thread.clone() {
                    window.dispatch_action(Box::new(go::Go(Target::Thread(thread))), cx);
                }
            };
            let menu = menu.width(290.).title("Send the errors to");
            let is_new = title.is_none();
            let menu = menu.item(title.unwrap_or_else(|| "New conversation".into()), open);
            let menu = menu.detail(words::path(&source)).checked(true).disabled(is_new);
            let menu = if on {
                menu
            } else {
                let resume = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.resume(cx));
                };
                menu.item("Study the new errors again", resume).icon(Icon::Play)
            };
            let unlink = |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                cx.command(Command::UnlinkMaintainer);
                go::tell("The errors stay here", None, window, cx);
            };
            menu.item("No session", unlink)
                .item("Settings of the errors", go::go(Target::Settings(Section::Maintainer)))
                .icon(Icon::Tune)
                .apart()
        };
        Pick::new("linked", "Linked session", menu).quiet().into_any_element()
    }

    fn entry(&mut self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.entries.get(at).cloned() {
            Some(Entry::Group { group, count }) => fault_group(group.name(), count, cx).into_any_element(),
            Some(Entry::Fault(id)) => {
                self.row(id, cx).map_or_else(|| gpui_kit::Empty.into_any_element(), IntoElement::into_any_element)
            }
            None => gpui_kit::Empty.into_any_element(),
        }
    }

    fn row(&self, id: FaultId, cx: &mut Context<Self>) -> Option<FaultRow> {
        let fault = cx.replica().faults.get(&id)?;
        let (title, _) = facts::headline(&fault.last.message);
        let when = words::sentence(&words::day(cx.now(), fault.last.at, cx.zone()));
        let is_open = self.open.as_ref().is_some_and(|open| open.id == id);
        let key = SharedString::from(row_id(&id));
        let row = FaultRow::new(key, mark(fault), title.to_string(), facts::state(fault), when).selected(is_open);
        Some(row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(Some(id.clone()), cx))))
    }
}
