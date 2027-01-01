//! The shortcuts. Each row is an action and its keys.

use super::row::{Group, Line, group};
use crate::keys::{ALL, Key, Shortcuts};
use ui::prelude::*;

pub fn groups(cx: &App) -> Vec<Group> {
    let name = |key: &Key| cx.try_global::<Shortcuts>().and_then(|keys| keys.name(|other| other.id == key.id));
    let row = |key: &Key| {
        let keys = name(key).unwrap_or_else(|| "None".into());
        Line::new(key.label, "").slim().words(keys.clone()).control(key_hint(keys, cx))
    };
    ALL.iter().map(|known| group(known.title, known.keys.iter().map(row))).collect()
}
