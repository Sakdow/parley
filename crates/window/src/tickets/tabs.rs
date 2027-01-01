//! The head of the page of the tickets: its tabs on two lines at most, and the menu of those that have no room.

use super::TicketsPage;
use crate::client::Ask as _;
use protocol::TicketTab;
use ui::prelude::*;

/// A longer name of a team is cut in its tab. The title of its groups has the whole name.
const TAB: usize = 22;
/// The lines of the tabs.
const LINES: usize = 2;
/// About the width of a letter, and of the space around the name and the count of a tab.
const LETTER: f32 = 7.4;
const AROUND: f32 = 29.;
/// The width of the title of the page and of the button that follows a team, then of the menu.
const BESIDE: f32 = 160.;
const MENU: f32 = 100.;

pub(super) fn cut(name: &str) -> String {
    match name.char_indices().nth(TAB) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.into(),
    }
}

/// The lines that tabs of these widths take.
fn lines(tabs: impl Iterator<Item = f32>, width: f32) -> usize {
    let (lines, _) = tabs.fold((1, 0.), |(lines, used), tab| match used + tab > width && used > 0. {
        true => (lines + 1, tab),
        false => (lines, used + tab),
    });
    lines
}

/// The places of the tabs that have room in a head of this width. The open tab is always one of them.
fn shown(tabs: &[f32], width: f32, open: Option<usize>) -> Vec<usize> {
    let mut all: Vec<usize> = (0..tabs.len()).collect();
    let takes = |some: &[usize]| lines(some.iter().filter_map(|at| tabs.get(*at).copied()), width - BESIDE - MENU);
    // Before its first drawing, the page does not know its width.
    if width <= 0. || lines(tabs.iter().copied(), width - BESIDE) <= LINES {
        return all;
    }
    while takes(&all) > LINES {
        let Some(last) = all.iter().rposition(|at| Some(*at) != open) else { break };
        all.remove(last);
    }
    all
}

impl TicketsPage {
    fn tab_name(&self, tab: TicketTab, cx: &App) -> String {
        match tab {
            TicketTab::Mine => "Mine".into(),
            TicketTab::Team(team) => self.team(team, cx).map(|team| team.name).unwrap_or_default(),
            TicketTab::Others => "Others".into(),
        }
    }

    pub(super) fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tracker = &cx.replica().settings.tracker;
        let (has_teams, is_connected) = (!tracker.teams.is_empty(), tracker.is_connected());
        let open = self.tabs.iter().position(|(tab, _)| *tab == self.tab);
        let all: Vec<_> = self.tabs.iter().map(|(tab, count)| (*tab, self.tab_name(*tab, cx), *count)).collect();
        let letter = LETTER * ui::Design::global(cx).look.text;
        let wide = |(_, name, count): &(TicketTab, String, usize)| {
            (cut(name).chars().count() + count.to_string().len()) as f32 * letter + AROUND
        };
        let places = shown(&all.iter().map(wide).collect::<Vec<_>>(), self.width, open);
        let this = cx.weak_entity();
        let go = move |tab: TicketTab, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.show(tab, window, cx));
        };
        let is_open = |at: &usize| Some(*at) == open && !self.searches(cx);
        let at = places.iter().position(is_open).unwrap_or(usize::MAX);
        let here: Vec<_> = places.iter().filter_map(|at| all.get(*at)).collect();
        let to: Vec<_> = here.iter().map(|(tab, ..)| *tab).collect();
        let tabs = here
            .into_iter()
            .fold(Segmented::new("tickets-tab", at), |tabs, (_, name, count)| tabs.counted(cut(name), *count));
        let pick = go.clone();
        let tabs = tabs.on_pick(move |index, window, cx| {
            if let Some(tab) = to.get(index) {
                pick(*tab, window, cx);
            }
        });
        let away = all.iter().enumerate().filter(|(at, _)| !places.contains(at));
        let more = (places.len() < all.len()).then(|| {
            away.fold(MoreTabs::new("more-tabs"), |more, (_, (tab, name, count))| {
                let (go, tab) = (go.clone(), *tab);
                more.tab(name.clone(), *count, move |_, window, cx| go(tab, window, cx))
            })
        });
        let find = cx.listener(|this, _: &ClickEvent, window, cx| this.find_team(window, cx));
        let button = match has_teams {
            true => Button::icon("follow-team", Icon::Plus, "Follow another team"),
            false => Button::new("follow-team", "Follow a team").before(Icon::Plus),
        };
        let menu = self.finds.as_ref().map(|(menu, _)| menu.clone());
        let button = button.quiet().opens(menu.is_some()).on_click(find);
        let button = is_connected.then(|| with_menu(button, menu).into_any_element());
        let after = more.map(IntoElement::into_any_element).into_iter().chain(button);
        let field = Field::new(&self.search, "Search, or paste a link").icon(Icon::Search);
        let this = cx.weak_entity();
        let on_width = move |width, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.width = width;
                cx.notify();
            });
        };
        tabs_head("Tickets", tabs, after, field).child(hear_width(self.width, on_width))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_lines_of_tabs_have_room_and_the_others_go_to_the_menu() {
        let (six, wide) = ([100.; 6], BESIDE + 300.);
        assert_eq!(shown(&six, wide, Some(0)), [0, 1, 2, 3, 4, 5], "two lines of three, without a menu");
        assert_eq!(shown(&[100.; 7], wide, Some(0)), [0, 1, 2, 3], "the menu takes the place of a tab on each line");
        assert_eq!(shown(&[100.; 7], wide, Some(6)), [0, 1, 2, 6], "the open tab stays");
        assert_eq!(shown(&[100.; 7], 0., Some(6)).len(), 7);
        assert_eq!(shown(&[400.; 3], 100., Some(2)), [0, 2], "a tab that is too wide has its own line");
    }

    #[test]
    fn a_long_name_is_cut() {
        assert_eq!(cut("Lab"), "Lab");
        assert_eq!(cut("The team of the deliveries in two days"), "The team of the delive…");
    }
}
