//! The version of the app, the next one, and what the app needs on this computer.

use super::{
    SettingsPage,
    row::{Group, Line, Row, group},
};
use crate::{
    client::Ask as _,
    go::{self, Section, Target},
    setup, words,
};
use ui::prelude::*;

impl SettingsPage {
    pub(super) fn about(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let app = settings_app(Edition::of(cx).product(), format!("Version {}", ::link::BUILD), cx);
        vec![group("", [Row::sample(app)]), self.updates(cx), group("This computer", [setup_line(cx)])]
    }
}

fn setup_line(cx: &App) -> Line {
    let detail = match setup::not_ready(cx.replica()) {
        0 => "All the parts are ready".to_string(),
        count => format!("{} to set up", words::count(count, "part")),
    };
    Line::new("Setup", detail)
        .control(Button::new("open-setup", "Open").on_click(go::go(Target::Settings(Section::Setup))))
}
