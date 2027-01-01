//! The search over all the pages of the settings.

use super::{Part, SettingsPage, row::Line};
use crate::go::Close;
use gpui_kit::component::input::{InputEvent, InputState};
use ui::prelude::*;

/// What people also call a setting, by the name of its row.
const WORDS: [(&str, &str); 31] = [
    ("Theme", "theme dark light system night day mode color"),
    ("Contrast", "readable light dark"),
    ("Text size", "font letters zoom bigger smaller"),
    ("Banner and color", "animation picture image background hue emblem logo workspace"),
    ("Banner", "animation picture image background photo wallpaper scene"),
    ("Your picture", "image photo background zoom"),
    ("Color", "hue emblem logo"),
    ("Emblem", "logo icon image"),
    ("Top line", "border color"),
    ("Orange from", "alert usage quota percent"),
    ("Model", "opus sonnet haiku fable"),
    ("Mode", "permissions plan accept"),
    ("Effort", "thinking reasoning"),
    ("Detail", "verbose tools summary"),
    ("Prompts", "text instructions template"),
    ("Path of Claude Code", "binary program cli"),
    ("Account", "sign in connect email"),
    ("Access", "token sign in password connect"),
    ("Address", "url server host"),
    ("Automatic updates", "version upgrade release install"),
    ("Look for updates", "version upgrade release"),
    ("Its steps", "flow list"),
    ("Statuses that end a ticket", "finished done closed"),
    ("Experimental versions", "beta preview updates"),
    ("Another repo", "folder git add clone"),
    ("Another workspace", "home project new"),
    ("Repo folders", "root path scan"),
    ("Agent profiles", "subagent crew team"),
    ("Language", "french english"),
    ("Time to undo", "delay send hold wait"),
    ("Record the timings", "slow performance trace"),
];

/// All that the search reads in a row.
pub fn text_of(line: &Line) -> String {
    let said = line.said();
    let more = WORDS.iter().find(|(name, _)| said[0] == *name).map_or("", |(_, words)| words);
    format!("{} {} {} {more}", said[0], said[1], said[2]).to_lowercase()
}

/// The words that the user wrote.
pub struct Wanted(Vec<String>);

impl Wanted {
    pub fn new(text: &str) -> Option<Self> {
        let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
        (!words.is_empty()).then_some(Self(words))
    }

    /// Each word is in the row or in the name of its group, or starts a word of the name of the page.
    fn finds(&self, page: &str, group: &str, row: &str) -> bool {
        /// A shorter start gives whole pages while the user still writes.
        const START: usize = 3;
        let (page, group) = (page.to_lowercase(), group.to_lowercase());
        let on_page =
            |word: &str| word.chars().count() >= START && page.split_whitespace().any(|name| name.starts_with(word));
        self.0.iter().all(|word| row.contains(word.as_str()) || group.contains(word.as_str()) || on_page(word))
    }
}

impl SettingsPage {
    pub(super) fn wanted(&self, cx: &App) -> Option<Wanted> {
        Wanted::new(&self.find.read(cx).value())
    }

    /// The rows of each page that has some.
    fn found(&self, wanted: &Wanted, cx: &mut Context<Self>) -> Vec<(usize, Part, Vec<AnyElement>)> {
        let mut pages = Vec::new();
        for (at, (part, _, name)) in Part::all().enumerate() {
            let rows = self.groups(part, cx).into_iter().flat_map(|group| {
                let is_found =
                    |said: &Option<String>| said.as_ref().is_some_and(|said| wanted.finds(name, group.name, said));
                group.rows.into_iter().filter(|row| is_found(&row.said)).map(|row| row.element).collect::<Vec<_>>()
            });
            let rows: Vec<_> = rows.collect();
            if !rows.is_empty() {
                pages.push((at, part, rows));
            }
        }
        pages
    }

    pub(super) fn results(&self, wanted: &Wanted, cx: &mut Context<Self>) -> Vec<Div> {
        let found = self.found(wanted, cx);
        if found.is_empty() {
            return vec![settings_nothing("No setting has these words.", cx)];
        }
        let page = |(at, part, rows): (usize, Part, Vec<AnyElement>)| {
            let open = cx.listener(move |this, _: &ClickEvent, window, cx| this.leave_search(part, window, cx));
            settings_found(("found", at), part.name(), open, rows, cx)
        };
        found.into_iter().map(page).collect()
    }

    pub(super) fn searched(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.to_memory = false;
                self.scroll.set_offset(Point::default());
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.open_first(window, cx),
            _ => {}
        }
    }

    /// Enter in the field opens the first page of the results.
    fn open_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted(cx) else { return };
        if let Some((_, part, _)) = self.found(&wanted, cx).into_iter().next() {
            self.leave_search(part, window, cx);
        }
    }

    pub(super) fn leave_search(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(part, window, cx);
        self.focus.focus(window, cx);
    }

    pub(super) fn end_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.find.read(cx).value().is_empty() {
            self.find.update(cx, |find, cx| find.set_value("", window, cx));
            self.scroll.set_offset(Point::default());
            cx.notify();
        }
    }

    /// Escape empties the field before it closes something else.
    pub(super) fn escaped(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.find.focus_handle(cx).is_focused(window) || self.focus.is_focused(window);
        if here && event.keystroke.key == "escape" && !self.find.read(cx).value().is_empty() {
            self.end_search(window, cx);
            cx.stop_propagation();
        }
    }

    /// The same from a control of the results. An open menu closes first.
    pub(super) fn closed(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.wanted(cx).is_none() {
            return cx.propagate();
        }
        self.end_search(window, cx);
        self.focus.focus(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_answers_to_its_other_names() {
        let finds = |text: &str, page: &str, group: &str, row: &str| {
            Wanted::new(text).is_some_and(|wanted| wanted.finds(page, group, &text_of(&Line::new(row.to_string(), ""))))
        };
        assert!(finds("font", "Appearance", "Reading", "Text size"));
        assert!(finds("TOKEN gitea", "Reviews", "Gitea", "Access"), "the group counts");
        assert!(finds("shortc", "Shortcuts", "Threads", "New thread"), "the page counts");
        assert!(!finds("sh", "Shortcuts", "Threads", "New thread"), "two letters do not give a whole page");
        assert!(!finds("font token", "Appearance", "Reading", "Text size"), "all the words count");
        assert!(Wanted::new("  ").is_none());
    }
}
