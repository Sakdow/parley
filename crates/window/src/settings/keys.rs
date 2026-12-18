//! The shortcuts. Each line is an action and its keys.

use crate::keys::{ALL, Group, Key, Shortcuts};
use ui::prelude::*;

pub fn rows(cx: &App) -> Vec<AnyElement> {
    ALL.iter().map(|group| rows_of(group, cx).into_any_element()).collect()
}

fn rows_of(group: &Group, cx: &App) -> Div {
    let line = cx.colors().line;
    let name = |key: &Key| cx.try_global::<Shortcuts>().and_then(|keys| keys.name(|other| other.id == key.id));
    let column = |keys: &[Key]| {
        div().col().fill().children(keys.iter().map(|key| {
            div()
                .row()
                .justify_between()
                .gap(px(12.))
                .h(px(size::NAV_ROW))
                .child(div().min_w_0().truncate().child(key.label))
                .child(key_hint(name(key).unwrap_or_else(|| "Aucun".into()), cx))
        }))
    };
    let (left, right) = group.keys.split_at(group.keys.len().div_ceil(2));
    div()
        .col()
        .pt(px(7.))
        .border_t_1()
        .border_color(line)
        .when(ALL.len() > 1, |el| el.child(section_title(group.title, div(), cx).pb(px(4.))))
        .child(div().flex().gap(px(48.)).child(column(left)).child(column(right)))
}
