//! What a section of the settings is made of: groups of rows, and the controls that a row can have.

use super::find;
use ui::prelude::*;

pub use ui::SettingRow as Line;

/// Rows with the same subject.
pub struct Group {
    pub name: &'static str,
    pub rows: Vec<Row>,
}

/// A row, and what the search reads in it.
pub struct Row {
    /// A sample has no words, so the search never shows it.
    pub said: Option<String>,
    pub element: AnyElement,
}

impl Row {
    pub fn sample(element: impl IntoElement) -> Self {
        Self { said: None, element: element.into_any_element() }
    }

    /// A row that is not a [`Line`], with what the search reads in it.
    pub fn said(words: &str, element: impl IntoElement) -> Self {
        Self { said: Some(words.to_lowercase()), element: element.into_any_element() }
    }
}

impl From<Line> for Row {
    fn from(line: Line) -> Self {
        Self { said: Some(find::text_of(&line)), element: line.into_any_element() }
    }
}

/// The search finds it only by the name of its group and of its page.
impl From<AnyElement> for Row {
    fn from(element: AnyElement) -> Self {
        Self::said("", element)
    }
}

/// The only group of a section has an empty name.
pub fn group<R: Into<Row>>(name: &'static str, rows: impl IntoIterator<Item = R>) -> Group {
    Group { name, rows: rows.into_iter().map(Into::into).collect() }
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
    Line::new(title, detail)
        .control(Switch::new(id, title, on).on_toggle(set))
        .click(line_id(id), move |_, window, cx| toggle(!on, window, cx))
}

/// The id of the row around a control.
pub fn line_id(id: impl Into<ElementId>) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id.into()), "line".into())
}

/// Values where one is on, in a menu. The file of the settings can have a value that is not in the list: `other` names
/// it, and it stays until the user picks one of the list.
pub fn choice<T: Copy + PartialEq + 'static>(
    id: &'static str,
    values: &[(T, &'static str)],
    now: T,
    other: impl Fn(T) -> String,
    set: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Pick {
    let set = std::rc::Rc::new(set);
    let name = values.iter().find(|(value, _)| *value == now).map_or_else(|| other(now), |(_, name)| (*name).into());
    Pick::new(id, name, |menu| {
        values.iter().fold(menu, |menu, (value, name)| {
            let (set, value) = (set.clone(), *value);
            menu.item(*name, move |_, window, cx| set(value, window, cx)).checked(value == now)
        })
    })
}

/// Values side by side. None of them is on when the settings have another one.
pub fn segments<T: Copy + PartialEq + 'static>(
    id: &'static str,
    values: &[(T, &'static str)],
    now: T,
    set: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Segmented {
    let on = values.iter().position(|(value, _)| *value == now).unwrap_or(values.len());
    let all: Vec<T> = values.iter().map(|(value, _)| *value).collect();
    values.iter().fold(Segmented::new(id, on), |segments, (_, name)| segments.option(*name)).on_pick(
        move |at, window, cx| {
            if let Some(value) = all.get(at).filter(|value| **value != now) {
                set(*value, window, cx);
            }
        },
    )
}

/// A number, with the usual ones side by side. The file of the settings can have another one: it stays, and the row
/// says it, until the user picks one of the others.
pub fn number(
    id: &'static str,
    (title, detail): (&'static str, &'static str),
    values: &[(u32, &'static str)],
    now: u32,
    said: impl Fn(u32) -> String,
    set: impl Fn(u32, &mut Window, &mut App) + 'static,
) -> Line {
    let detail = match values.iter().any(|(value, _)| *value == now) {
        true => detail.to_string(),
        false => format!("Now {}, from the settings file", said(now)),
    };
    Line::new(title, detail).control(segments(id, values, now, set))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_out_of_the_choices_says_what_it_is() {
        let detail = |now: u32| {
            let line =
                number("hold", ("Time to undo", ""), &[(5, "5 s")], now, |secs| format!("{secs} s"), |_, _, _| {});
            line.said()[1].to_string()
        };
        assert_eq!([5, 7].map(detail), ["", "Now 7 s, from the settings file"]);
    }
}
