//! The parts that all the settings have: a title, its effect, and the control on the right.

use ui::prelude::*;

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Line {
    title: SharedString,
    detail: SharedString,
    lead: Option<AnyElement>,
    wrong: Option<SharedString>,
    control: Option<AnyElement>,
    below: Vec<AnyElement>,
    click: Option<(ElementId, Click)>,
}

impl Line {
    pub fn new(title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        let (title, detail) = (title.into(), detail.into());
        Self { title, detail, lead: None, wrong: None, control: None, below: Vec::new(), click: None }
    }

    /// An element before the title, such as the emblem of a workspace.
    pub fn lead(mut self, lead: impl IntoElement) -> Self {
        self.lead = Some(lead.into_any_element());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// Replaces the effect by what is wrong.
    pub fn wrong(mut self, text: Option<impl Into<SharedString>>) -> Self {
        self.wrong = text.map(Into::into);
        self
    }

    /// The pointer can also click the text of a switch.
    fn click(mut self, id: ElementId, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some((id, Box::new(action)));
        self
    }
}

impl ParentElement for Line {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.below.extend(elements);
    }
}

impl RenderOnce for Line {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let text = div()
            .col()
            .fill()
            .child(div().child(self.title))
            .when(!self.detail.is_empty() && self.wrong.is_none(), |el| {
                el.child(div().type_small().text_color(c.text_faint).child(self.detail))
            })
            .children(self.wrong.map(|text| div().type_small().text_color(c.signal_text).child(text)));
        let line = div()
            .row()
            .gap(px(16.))
            .children(self.lead)
            .child(text)
            .children(self.control.map(|el| div().flex_none().child(el)));
        div()
            .col()
            .justify_center()
            .min_h(px(56.))
            .py(px(9.))
            .border_t_1()
            .border_color(c.line)
            .child(match self.click {
                Some((id, action)) => line
                    .id(id)
                    .cursor_pointer()
                    .on_click(move |event, window, cx| action(event, window, cx))
                    .into_any_element(),
                None => line.into_any_element(),
            })
            .when(!self.below.is_empty(), |el| {
                el.child(div().col().gap(px(8.)).pt(px(8.)).pb(px(3.)).children(self.below))
            })
    }
}

/// A setting that is on or off.
pub fn switch(
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    on: bool,
    set: impl Fn(bool, &mut Window, &mut App) + Clone + 'static,
) -> Line {
    let toggle = set.clone();
    Line::new(title, detail).control(Switch::new(id, title, on).on_toggle(set)).click(
        ElementId::NamedChild(std::sync::Arc::new(id.into()), "line".into()),
        move |_, window, cx| {
            toggle(!on, window, cx);
        },
    )
}

/// Values where one is on. A value from a file that is not in the list shows no choice.
pub fn choice<T: Copy + PartialEq + 'static>(
    id: &'static str,
    values: &[(T, &'static str)],
    now: T,
    set: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Segmented {
    let on = values.iter().position(|(value, _)| *value == now).unwrap_or(usize::MAX);
    let known: Vec<T> = values.iter().map(|(value, _)| *value).collect();
    values
        .iter()
        .fold(Segmented::new(id, on), |all, (_, label)| all.option(*label))
        .on_pick(move |at, window, cx| set(known[at], window, cx))
}

/// The nearest value of the list, for a number that the user can also write in the file of the settings.
pub fn nearest(values: &[u32], now: u32) -> u32 {
    values.iter().copied().min_by_key(|value| value.abs_diff(now)).unwrap_or(now)
}

/// A word of a list with a button that removes it.
pub fn chip(
    id: (&'static str, usize),
    text: impl Into<SharedString>,
    remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let text = text.into();
    let name = format!("Remove {text}");
    div()
        .row()
        .gap(px(2.))
        .max_w_full()
        .h(px(size::BUTTON_SMALL))
        .pl(px(8.))
        .rounded(px(size::RADIUS))
        .bg(c.raised)
        .border_1()
        .border_color(c.line)
        .child(div().min_w_0().truncate().type_code().child(text))
        .child(Button::icon(id, Icon::Close, name).small().on_click(remove))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_takes_the_nearest_choice() {
        assert_eq!(nearest(&[60, 300], 90), 60);
        assert_eq!(nearest(&[60, 300], 3_600), 300);
        assert_eq!(nearest(&[], 7), 7);
    }
}
