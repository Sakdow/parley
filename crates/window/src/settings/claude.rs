//! Claude Code, and how a new conversation starts.

use super::{
    SettingsPage,
    fields::Slot,
    row::{Group, Line, choice, group, nearest, switch},
};
use crate::{client::Ask as _, health, models, words};
use protocol::{ClaudeHealth, Detail, Effort, Mode};
use ui::prelude::*;

const DETAILS: [(Detail, &str); 3] = [(Detail::Normal, "Summary"), (Detail::Detailed, "Steps"), (Detail::Full, "All")];
const OUTPUT_LINES: [(u32, &str); 4] = [(6, "6 lines"), (12, "12 lines"), (24, "24 lines"), (48, "48 lines")];
const EFFORTS: [(Option<Effort>, &str); 6] = [
    (None, "Default"),
    (Some(Effort::Low), "Low"),
    (Some(Effort::Medium), "Medium"),
    (Some(Effort::High), "High"),
    (Some(Effort::Xhigh), "Extra high"),
    (Some(Effort::Max), "Max"),
];

/// The program that works.
fn known(claude: &ClaudeHealth) -> String {
    match (&claude.path, &claude.version) {
        (Some(path), Some(version)) => format!("Version {version}, {}", words::path(path)),
        _ => "Searching…".into(),
    }
}

impl SettingsPage {
    pub(super) fn claude(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let settings = self.settings(cx);
        let model = Line::new("Model", "You can change it in each conversation")
            .control(self.models(settings.claude.model.as_deref(), cx));
        let mode = Line::new("Mode", "What Claude can do alone").control(self.modes(settings.claude.mode, cx));
        let effort = Line::new("Effort", "More effort takes more time and more of your limits").control(choice(
            "effort",
            &EFFORTS,
            settings.claude.effort,
            self.set(|s, effort| s.claude.effort = effort, cx),
        ));
        let work = Line::new("Work of Claude", "How much you see of each step").control(choice(
            "detail",
            &DETAILS,
            settings.detail,
            self.set(|s, detail| s.detail = detail, cx),
        ));
        let tools = switch(
            "group-tools",
            "Group the tools",
            "One line for the tools that Claude uses between two texts",
            settings.group_tools,
            self.set(|s, on| s.group_tools = on, cx),
        );
        let output = Line::new("Output of a tool", "A click shows the rest").control(choice(
            "output-lines",
            &OUTPUT_LINES,
            nearest(&OUTPUT_LINES.map(|(value, _)| value), settings.output_lines),
            self.set(|s, lines| s.output_lines = lines, cx),
        ));
        let edit = cx.listener(|this, _: &ClickEvent, window, cx| this.open_texts(window, cx));
        let texts = Line::new("Prompts", "The texts that Claude receives")
            .control(Button::new("texts", "Edit prompts").on_click(edit));
        let path = Line::new("Path of Claude Code", "The app finds it alone if this is empty")
            .control(setting_field(Field::new(self.fields.get(Slot::Binary), Slot::Binary.name()).code()));
        vec![
            group("New conversation", [model, mode, effort]),
            group("In a conversation", [work, tools, output]),
            group("Texts and program", [texts, self.program(cx), path]),
        ]
    }

    fn program(&self, cx: &mut Context<Self>) -> Line {
        let Some(need) = health::need(&cx.replica().claude) else {
            let check =
                cx.listener(|this, _: &ClickEvent, _, cx| this.health.update(cx, |health, cx| health.check(cx)));
            let check =
                Button::new("claude-check", "Check again").busy(self.health.read(cx).is_checking()).on_click(check);
            return Line::new("Claude Code", known(&cx.replica().claude)).control(check);
        };
        let actions = self.health.update(cx, |health, cx| health.actions(&need, cx));
        Line::new("Claude Code", "").wrong(Some(format!("{}. {}", need.title, need.detail))).child(actions)
    }

    /// The newest models, then the older ones apart.
    fn models(&self, chosen: Option<&str>, cx: &Context<Self>) -> Pick {
        let known = &cx.replica().claude.models;
        let pick = self.set(|s, model: Option<String>| s.claude.model = model, cx);
        Pick::new("model", models::name(chosen, known), |menu| {
            let first = pick.clone();
            let menu = menu
                .width(300.)
                .item(words::model(None), move |_, window, cx| first(None, window, cx))
                .detail("From Claude Code settings")
                .checked(chosen.is_none());
            let offered = models::offered(known, chosen, true);
            let first_older = offered.iter().position(|model| model.older);
            offered.into_iter().enumerate().fold(menu, |menu, (at, model)| {
                let pick = pick.clone();
                let value = model.value.clone();
                let detail = if model.older { "Older model" } else { model.text.as_str() };
                let menu = menu
                    .item(model.name.clone(), move |_, window, cx| pick(Some(value.clone()), window, cx))
                    .detail(detail.to_owned())
                    .checked(chosen.is_some_and(|chosen| model.is(chosen)));
                if Some(at) == first_older { menu.apart() } else { menu }
            })
        })
    }

    fn modes(&self, chosen: Mode, cx: &Context<Self>) -> Pick {
        let pick = self.set(|s, mode| s.claude.mode = mode, cx);
        Pick::new("mode", words::mode(chosen), |menu| {
            Mode::ALL.into_iter().fold(menu.width(330.), |menu, mode| {
                let pick = pick.clone();
                menu.item(words::mode(mode), move |_, window, cx| pick(mode, window, cx))
                    .detail(words::mode_detail(mode))
                    .checked(mode == chosen)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_which_program_runs() {
        let claude = ClaudeHealth {
            path: Some("/bin/claude".into()),
            version: Some("2.1.3".into()),
            wanted: "2.1".into(),
            ok: true,
            ..ClaudeHealth::default()
        };
        assert_eq!(known(&claude), "Version 2.1.3, /bin/claude");
        assert_eq!(known(&ClaudeHealth::default()), "Searching…");
    }
}
