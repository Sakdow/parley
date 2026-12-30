//! What a section of the settings is made of: groups of rows, and the controls that a row can have.

use ui::prelude::*;

pub use ui::SettingRow as Line;

/// Rows with the same subject.
pub struct Group {
    pub name: &'static str,
    pub rows: Vec<AnyElement>,
}

/// The only group of a section has an empty name.
pub fn group<E: IntoElement>(name: &'static str, rows: impl IntoIterator<Item = E>) -> Group {
    Group { name, rows: rows.into_iter().map(IntoElement::into_any_element).collect() }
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
    let line = ElementId::NamedChild(std::sync::Arc::new(id.into()), "line".into());
    Line::new(title, detail)
        .control(Switch::new(id, title, on).on_toggle(set))
        .click(line, move |_, window, cx| toggle(!on, window, cx))
}

/// Values where one is on. The file of the settings can have a value that is not in the list.
pub fn choice<T: Copy + PartialEq + 'static>(
    id: &'static str,
    values: &[(T, &'static str)],
    now: T,
    set: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Pick {
    let set = std::rc::Rc::new(set);
    let name = values.iter().find(|(value, _)| *value == now).map_or("Other", |(_, name)| *name);
    Pick::new(id, name, |menu| {
        values.iter().fold(menu, |menu, (value, name)| {
            let (set, value) = (set.clone(), *value);
            menu.item(*name, move |_, window, cx| set(value, window, cx)).checked(value == now)
        })
    })
}

/// The nearest value of the list, for a number that the user can also write in the file of the settings.
pub fn nearest(values: &[u32], now: u32) -> u32 {
    values.iter().copied().min_by_key(|value| value.abs_diff(now)).unwrap_or(now)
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
