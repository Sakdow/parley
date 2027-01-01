//! How a control changes a setting, and the session that repairs the app.

use super::{
    SettingsPage,
    row::{Group, Line, group, number, switch},
};
use crate::{client::Ask as _, faults::link, go, words};
use protocol::{Command, Maintainer, Settings};
use ui::prelude::*;

const PER_HOUR: [(u32, &str); 3] = [(2, "2"), (6, "6"), (12, "12")];

impl SettingsPage {
    /// A listener that changes one field.
    pub(super) fn set<T: 'static>(
        &self,
        put: impl Fn(&mut Settings, T) + Clone + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(T, &mut Window, &mut App) + Clone + 'static {
        let this = cx.weak_entity();
        move |value, _, cx| {
            let put = put.clone();
            let _ = this.update(cx, |this, cx| this.change(|settings| put(settings, value), cx));
        }
    }

    pub(super) fn faults(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let see = Button::new("see-faults", "Open").on_click(go::go(go::Target::Faults(None)));
        let errors = Line::new("Errors of the app", self.fault_count(cx)).control(see);
        let Some(Maintainer { on, source, per_hour, thread, .. }) = self.settings(cx).maintainer else {
            let pick = Button::new("link", "Link session").on_click(|_, _, cx| link::pick_source(cx));
            let none = Line::new("Linked session", "Pick the sources of the app. Claude studies each error there.");
            return vec![group("", [errors, none.control(pick)])];
        };
        let off = |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::UnlinkMaintainer);
        let title = thread.and_then(|id| cx.replica().threads.get(&id).map(words::thread_title));
        let maintainer = |settings: &mut Settings, change: &dyn Fn(&mut Maintainer)| {
            if let Some(maintainer) = &mut settings.maintainer {
                change(maintainer);
            }
        };
        let linked = [
            errors,
            Line::new("Linked session", title.unwrap_or_else(|| "It starts with the next error".into()))
                .control(Button::new("unlink", "Unlink").on_click(off)),
            Line::new("Sources of the app", words::path(&source))
                .control(Button::new("source", "Change").on_click(|_, _, cx| link::pick_source(cx))),
        ];
        let studies = [
            switch(
                "maintain",
                "Study the errors alone",
                "Claude looks for the cause and proposes a fix",
                on,
                self.set(move |s, on| maintainer(s, &|m| m.on = on), cx),
            ),
            number(
                "per-hour",
                ("Studies per hour", "Each one counts in your limits"),
                &PER_HOUR,
                per_hour,
                |count| count.to_string(),
                self.set(move |s, count| maintainer(s, &|m| m.per_hour = count), cx),
            ),
        ];
        vec![group("", linked), group("Studies", studies)]
    }

    fn fault_count(&self, cx: &App) -> String {
        let faults = cx.replica().faults.values().filter(|fault| fault.state.is_open());
        match faults.count() {
            0 => "None is open".into(),
            count => format!("{} open", words::count(count, "error")),
        }
    }
}
