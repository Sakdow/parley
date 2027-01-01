//! The steps of a work on one line: a dot for each one, the icon of the current one, and their count, which opens the
//! list of the steps. When the work goes on, squares run from the old dot to the new one.

use super::{Menu, OnClick, Place, icon, sprint::drop_menu, tip};
use crate::{Icon, Layout as _, Tokens as _, Type as _, pixel, size};
use gpui_kit::{
    App, Div, ElementId, Hsla, SharedString, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};

/// The dots take this width at most. More steps have smaller cells, then only the ones around the current step show.
const DOTS: f32 = 122.;
const DISC: f32 = 20.;
const CELL: f32 = 16.;
const CELL_MIN: f32 = 5.;
/// Up to this number of steps, the cells keep their size.
const FEW: usize = 6;
const MENU: f32 = 320.;

/// Where one step of a work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepLook {
    /// It did not start.
    Later,
    Works,
    Waits,
    /// The work is at this step and does not move, such as in a pause.
    Held,
    Done,
    /// Its result can be wrong, because a step before it ran again.
    Old,
    Failed,
}

impl StepLook {
    /// The work is at this step.
    fn is_now(self) -> bool {
        matches!(self, Self::Works | Self::Waits | Self::Held)
    }
}

#[derive(IntoElement)]
pub struct StepLine {
    id: SharedString,
    steps: Vec<(Icon, SharedString, StepLook)>,
    count: SharedString,
    menu: Option<Menu>,
}

impl StepLine {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), steps: Vec::new(), count: SharedString::default(), menu: None }
    }

    pub fn step(mut self, glyph: Icon, name: impl Into<SharedString>, look: StepLook) -> Self {
        self.steps.push((glyph, name.into(), look));
        self
    }

    /// The count at the end, and the list that a click on it opens. The items of the menu have the id `<id>-menu` and
    /// their place.
    pub fn count(mut self, count: impl Into<SharedString>, fill: impl FnOnce(Menu) -> Menu) -> Self {
        self.count = count.into();
        self.menu = Some(fill(Menu::new(SharedString::from(format!("{}-menu", self.id))).width(MENU)));
        self
    }
}

/// The width of a cell and the side of its dot. Both are even, so that a dot stands on whole pixels.
fn cell_of(steps: usize, discs: usize) -> (f32, f32) {
    if steps <= FEW {
        return (CELL, 6.);
    }
    let others = steps.saturating_sub(discs).max(1) as f32;
    let cell = ((DOTS - discs as f32 * DISC) / others).floor().clamp(CELL_MIN, 10.);
    (cell, if cell >= 8. { 4. } else { 2. })
}

/// The steps that have a dot: all of them, or the ones around the current step.
fn window_of(steps: usize, now: Option<usize>) -> std::ops::Range<usize> {
    let most = 1 + ((DOTS - DISC) / CELL_MIN) as usize;
    let start = now.unwrap_or(0).saturating_sub(most / 2).min(steps.saturating_sub(most));
    start..steps.min(start + most)
}

impl RenderOnce for StepLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let looks = || self.steps.iter().map(|(.., look)| *look);
        let now = looks().position(StepLook::is_now).or_else(|| looks().position(|look| look == StepLook::Failed));
        let spot = |at: usize| SharedString::from(format!("{}-{at}", self.id));
        let key = ElementId::from((ElementId::from(self.id.clone()), "now"));
        let last = window.use_keyed_state(key, cx, |_, _| now);
        let before = *last.read(cx);
        if before != now {
            last.update(cx, |last, _| *last = now);
            if let (Some(from), Some(to)) = (before, now) {
                pixel::run(spot(from), spot(to), 3, if to > from { c.claude } else { c.removed }, window, cx);
            }
        }
        let is_disc = |at: usize, look: StepLook| look.is_now() || Some(at) == now;
        let discs = looks().enumerate().filter(|(at, look)| is_disc(*at, *look)).count();
        let shown = window_of(self.steps.len(), now);
        let (cell, side) = cell_of(self.steps.len(), discs);
        let around = self.steps.iter().enumerate().skip(shown.start).take(shown.len());
        let steps = around.map(|(at, (glyph, name, look))| {
            let disc = |back: Hsla, ink: Hsla| {
                div()
                    .row()
                    .justify_center()
                    .size(px(DISC))
                    .rounded_full()
                    .bg(back)
                    .child(icon(*glyph).size(px(12.)).text_color(ink))
            };
            let dot = |color: Hsla| div().size(px(side)).rounded_full().bg(color);
            let place =
                div().id(ElementId::NamedInteger(self.id.clone(), at as u64)).relative().flex_none().h(px(DISC));
            let place = match is_disc(at, *look) {
                true => place.w(px(DISC)).child(match look {
                    StepLook::Works => disc(c.claude, c.window),
                    StepLook::Waits => disc(c.signal, c.window),
                    StepLook::Failed => disc(c.removed, c.window),
                    _ => disc(c.line_strong, c.text_strong),
                }),
                false => {
                    let dot = match look {
                        StepLook::Done => dot(c.text_soft),
                        StepLook::Old => dot(c.text_soft).bg(c.pane).border_1().border_color(c.text_soft),
                        StepLook::Failed => dot(c.removed),
                        _ => dot(c.line_strong),
                    };
                    let (left, top) = (((cell - side) / 2.).floor(), (DISC - side) / 2.);
                    place.w(px(cell)).pl(px(left)).pt(px(top)).child(dot)
                }
            };
            place.tooltip(tip(name.clone())).when(now.is_some(), |el| el.child(pixel::spot(spot(at))))
        });
        let steps = steps.collect::<Vec<_>>();
        let count = self.menu.map(|menu| count(&self.id, self.count, menu, window, cx));
        div().id(self.id).row().gap(px(4.)).child(div().row().flex_none().children(steps)).children(count)
    }
}

fn count(id: &SharedString, text: SharedString, menu: Menu, window: &mut Window, cx: &mut App) -> Div {
    let c = *cx.colors();
    let part = |is_open: bool, toggle: OnClick| {
        div()
            .id(SharedString::from(format!("{id}-count")))
            .test_support()
            .role(Role::Button)
            .aria_label(SharedString::from(format!("Steps: {text}")))
            .aria_expanded(is_open)
            .tab_index(0)
            .row()
            .flex_none()
            .h(px(size::BUTTON_SMALL))
            .px(px(5.))
            .rounded(px(size::RADIUS_SMALL))
            .type_small()
            .whitespace_nowrap()
            .text_color(if is_open { c.text_strong } else { c.text_faint })
            .when(is_open, |el| el.bg(c.active))
            .cursor_pointer()
            .hover(move |s| s.bg(c.active).text_color(c.text_strong))
            .focus_visible(move |s| s.bg(c.active).text_color(c.text_strong))
            .child(text.clone())
            .on_click(move |event, window, cx| toggle(event, window, cx))
    };
    drop_menu(id, menu, Place::Below, part, window, cx)
}

/// The icons of the steps of a list, such as the one that a new ticket gets.
pub fn step_marks(icons: impl IntoIterator<Item = Icon>, cx: &App) -> Div {
    let c = *cx.colors();
    let mark = |glyph| {
        let mark = div().row().justify_center().flex_none().size(px(22.)).rounded_full().bg(c.hover);
        mark.child(icon(glyph).size(px(12.)).text_color(c.text_soft))
    };
    div().row().flex_wrap().justify_end().gap(px(3.)).mr(px(12.)).children(icons.into_iter().map(mark))
}

/// What an item of the list of steps says at its right end: the state of the step, then its time.
pub fn step_end(state: impl Into<SharedString>, color: Hsla, time: impl Into<SharedString>, cx: &App) -> Div {
    let time = Some(time.into()).filter(|time| !time.is_empty());
    let time =
        time.map(|time| div().min_w(px(44.)).flex().justify_end().text_color(cx.colors().text_faint).child(time));
    let state = div().text_color(color).child(state.into());
    div().row().type_small().gap(px(6.)).whitespace_nowrap().child(state).children(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_the_dots_fit_in_their_column() {
        for steps in 1..=60 {
            for discs in 0..=1 {
                let shown = window_of(steps, Some(steps - 1)).len().max(window_of(steps, None).len());
                let (cell, side) = cell_of(steps, discs);
                let width = (shown - discs.min(shown)) as f32 * cell + discs as f32 * DISC;
                assert!(width <= DOTS && side < cell, "{steps} steps take {width}");
            }
        }
    }

    #[test]
    fn the_current_step_always_shows() {
        assert_eq!(window_of(5, Some(2)), 0..5);
        for now in 0..60 {
            assert!(window_of(60, Some(now)).contains(&now), "{now}");
        }
    }
}
