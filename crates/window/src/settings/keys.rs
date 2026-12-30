//! The shortcuts. Each row is an action and its keys.

use super::row::{Group, Line, group};
use crate::keys::{ALL, Key, Shortcuts};
use ui::prelude::*;

pub fn groups(cx: &App) -> Vec<Group> {
    let name = |key: &Key| cx.try_global::<Shortcuts>().and_then(|keys| keys.name(|other| other.id == key.id));
    let row = |key: &Key| Line::new(key.label, "").control(key_hint(name(key).unwrap_or_else(|| "None".into()), cx));
    ALL.iter().map(|known| group(known.title, known.keys.iter().map(row))).collect()
}
