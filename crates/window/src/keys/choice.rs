//! What each key does after the choices of the user.

use super::{Group, Key, terminal};
use gpui_kit::{
    Action, App, Global, KeyBinding, KeyBindingContextPredicate, Keystroke, NoAction, OperatingSystem, SharedString,
    Unbind,
};
use std::{collections::BTreeMap, rc::Rc};

/// The keys with a name of more than one letter, in the words of the toolkit, and how the screen writes them.
const NAMED: [(&str, &str); 15] = [
    ("escape", "Échap"),
    ("enter", "Entrée"),
    ("tab", "Tab"),
    ("space", "Espace"),
    ("backspace", "⌫"),
    ("delete", "Suppr"),
    ("insert", "Inser"),
    ("home", "Début"),
    ("end", "Fin"),
    ("pageup", "Page ↑"),
    ("pagedown", "Page ↓"),
    ("left", "←"),
    ("right", "→"),
    ("up", "↑"),
    ("down", "↓"),
];

pub struct Shortcuts {
    /// The actions that have keys.
    slots: Vec<Slot>,
    pub problems: Vec<Problem>,
}

/// Why a choice does not apply. The text of `keys` is the one of the settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// No action has this name.
    Unknown { id: String },
    /// The action keeps its default keys.
    Invalid { id: &'static str, keys: String },
    /// Two actions want these keys in the same place. The action `without` has no keys.
    Conflict { keys: String, with: &'static str, without: &'static str },
}

struct Slot {
    key: &'static Key,
    /// The place of its group in the list.
    group: usize,
    context: Option<&'static str>,
    chosen: bool,
    text: String,
    strokes: Vec<Keystroke>,
    name: SharedString,
}

impl Global for Shortcuts {}

impl Shortcuts {
    /// `chosen` goes from the name of an action to its keys. An empty text leaves the action without keys.
    pub fn new(groups: &'static [Group], chosen: &BTreeMap<String, String>, os: OperatingSystem) -> Self {
        let keys =
            || groups.iter().enumerate().flat_map(|(at, group)| group.keys.iter().map(move |key| (at, group, key)));
        let unknown = chosen.keys().filter(|id| !keys().any(|(.., key)| key.id == id.as_str()));
        let mut problems: Vec<_> = unknown.map(|id| Problem::Unknown { id: id.clone() }).collect();
        let mut wanted = Vec::new();
        for (at, group, key) in keys() {
            let choice = chosen.get(key.id).map(|text| text.trim());
            if choice == Some("") {
                continue;
            }
            let valid = choice.and_then(|text| Some((text, usable(text, os)?)));
            if let (Some(text), None) = (choice, &valid) {
                problems.push(Problem::Invalid { id: key.id, keys: text.into() });
            }
            let chosen = valid.is_some();
            let Some((text, strokes)) = valid.or_else(|| default_of(key, os)) else {
                continue;
            };
            let name = name(&strokes, os).into();
            wanted.push(Slot { key, group: at, context: group.context, chosen, text: text.into(), strokes, name });
        }
        // The choice of the user has its keys first, so a default never takes them.
        wanted.sort_by_key(|slot| !slot.chosen);
        let mut slots: Vec<Slot> = Vec::new();
        for slot in wanted {
            match slots.iter().find(|taken| taken.hides(&slot)) {
                Some(taken) => {
                    problems.push(Problem::Conflict { keys: slot.text, with: taken.key.id, without: slot.key.id });
                }
                None => slots.push(slot),
            }
        }
        // Two bindings with the same keys at the same place: the toolkit takes the last one.
        slots.sort_by_key(|slot| slot.group);
        Self { slots, problems }
    }

    pub fn bindings(&self, cx: &App) -> Vec<KeyBinding> {
        let (shell, app): (Vec<_>, Vec<_>) =
            self.slots.iter().partition(|slot| slot.context == Some(terminal::CONTEXT));
        let bind = |slot: &&Slot| slot.binding((slot.key.action)(), cx);
        let for_the_shell = app.iter().filter(|slot| slot.context.is_none() && slot.is_for_the_shell());
        let left = for_the_shell.filter_map(|slot| slot.binding_in(Some(terminal::CONTEXT), Box::new(NoAction {}), cx));
        app.iter().filter_map(bind).chain(left).chain(shell.iter().filter_map(bind)).collect()
    }

    /// The bindings that take the keys away from their actions.
    pub fn removed(&self, cx: &App) -> Vec<KeyBinding> {
        let unbind = |slot: &Slot| Box::new(Unbind((slot.key.action)().name().into()));
        self.slots.iter().filter_map(|slot| slot.binding(unbind(slot), cx)).collect()
    }

    /// How the screen writes the keys of the first action that matches.
    pub fn name(&self, find: impl Fn(&Key) -> bool) -> Option<SharedString> {
        self.slots.iter().find(|slot| find(slot.key)).map(|slot| slot.name.clone())
    }
}

impl Slot {
    fn binding(&self, action: Box<dyn Action>, cx: &App) -> Option<KeyBinding> {
        self.binding_in(self.context, action, cx)
    }

    fn binding_in(&self, context: Option<&str>, action: Box<dyn Action>, cx: &App) -> Option<KeyBinding> {
        let context = context.and_then(|context| KeyBindingContextPredicate::parse(context).ok()).map(Rc::new);
        KeyBinding::load(&self.text, action, context, false, None, cx).ok()
    }

    /// Keys that the programs of a terminal use. `Ctrl ,`, `Ctrl Maj …` and the keys with Cmd stay with the app.
    fn is_for_the_shell(&self) -> bool {
        self.strokes.first().is_some_and(|stroke| {
            let held = stroke.modifiers;
            let is_letter =
                stroke.key.len() == 1 && stroke.key.starts_with(|letter: char| letter.is_ascii_alphabetic());
            !held.platform && (!held.control || (is_letter && !held.shift))
        })
    }

    /// The same keys, or the start of the other ones: `ctrl-k` never lets `ctrl-k ctrl-s` finish.
    fn hides(&self, other: &Slot) -> bool {
        let (mine, yours) = (&self.strokes, &other.strokes);
        self.context == other.context && (mine.starts_with(yours) || yours.starts_with(mine))
    }
}

fn default_of(key: &'static Key, os: OperatingSystem) -> Option<(&'static str, Vec<Keystroke>)> {
    let text = key.mac.filter(|_| os == OperatingSystem::Mac).unwrap_or(key.default);
    Some((text, parse(text, os)?))
}

fn parse(text: &str, os: OperatingSystem) -> Option<Vec<Keystroke>> {
    let strokes = text.split_whitespace().map(|stroke| Keystroke::parse_with_os(stroke, os).ok());
    strokes.collect::<Option<Vec<_>>>().filter(|strokes| !strokes.is_empty())
}

/// The toolkit reads `ctrl+k` as the name of a key and accepts it. A letter alone makes this letter impossible to write.
fn usable(text: &str, os: OperatingSystem) -> Option<Vec<Keystroke>> {
    let strokes = parse(text, os)?;
    let exists = |stroke: &Keystroke| {
        let key = stroke.key.as_str();
        stroke.key_char.is_none() && (key.chars().count() == 1 || label(key).is_some() || is_function(key))
    };
    let first = strokes.first()?;
    let held = first.modifiers.control || first.modifiers.alt || first.modifiers.platform;
    let free = held || first.key == "escape" || is_function(&first.key);
    (free && strokes.iter().all(exists)).then_some(strokes)
}

fn is_function(key: &str) -> bool {
    key.strip_prefix('f').and_then(|number| number.parse().ok()).is_some_and(|number: u8| (1..=24).contains(&number))
}

fn label(key: &str) -> Option<&'static str> {
    NAMED.iter().find(|(name, _)| *name == key).map(|(_, label)| *label)
}

pub fn name_of(keys: &str, os: OperatingSystem) -> String {
    parse(keys, os).map(|strokes| name(&strokes, os)).unwrap_or_default()
}

fn name(strokes: &[Keystroke], os: OperatingSystem) -> String {
    let mac = os == OperatingSystem::Mac;
    let one = |stroke: &Keystroke| {
        let held = stroke.modifiers;
        let parts = [
            (held.control, if mac { "⌃" } else { "Ctrl" }),
            (held.alt, if mac { "⌥" } else { "Alt" }),
            (held.platform, if mac { "⌘" } else { "Super" }),
            (held.shift, "⇧"),
        ];
        let mut parts: Vec<_> = parts.into_iter().filter(|(held, _)| *held).map(|(_, name)| name.to_string()).collect();
        parts.push(label(&stroke.key).map_or_else(|| stroke.key.to_uppercase(), str::to_string));
        parts.join(" ")
    };
    strokes.iter().map(one).collect::<Vec<_>>().join(" puis ")
}

#[cfg(test)]
mod tests {
    use super::{super::ALL, *};
    use std::collections::HashSet;

    fn with(chosen: &[(&str, &str)]) -> Shortcuts {
        let chosen = chosen.iter().map(|(id, keys)| (id.to_string(), keys.to_string())).collect();
        Shortcuts::new(ALL, &chosen, OperatingSystem::Linux)
    }

    fn keys_of(shortcuts: &Shortcuts, id: &str) -> Option<String> {
        shortcuts.name(|key| key.id == id).map(|name| name.to_string())
    }

    #[test]
    fn each_action_has_one_name_and_its_own_keys() {
        let all: Vec<_> = ALL.iter().flat_map(|group| group.keys).collect();
        assert_eq!(all.iter().map(|key| key.id).collect::<HashSet<_>>().len(), all.len());
        for os in [OperatingSystem::Linux, OperatingSystem::Mac] {
            let shortcuts = Shortcuts::new(ALL, &BTreeMap::new(), os);
            assert_eq!((shortcuts.slots.len(), shortcuts.problems), (all.len(), vec![]));
        }
    }

    #[test]
    fn the_user_changes_and_removes_keys() {
        let shortcuts = with(&[("thread.new", "ctrl-alt-t"), ("search.all", "")]);
        assert_eq!(keys_of(&shortcuts, "thread.new").as_deref(), Some("Ctrl Alt T"));
        assert_eq!(keys_of(&shortcuts, "search.all"), None);
        assert_eq!(keys_of(&shortcuts, "search.file").as_deref(), Some("Ctrl P"));
        assert_eq!(shortcuts.problems, []);
    }

    #[test]
    fn the_choice_of_the_user_wins_over_a_default() {
        let shortcuts = with(&[("thread.new", "ctrl-k")]);
        assert_eq!(keys_of(&shortcuts, "thread.new").as_deref(), Some("Ctrl K"));
        assert_eq!(keys_of(&shortcuts, "search.all"), None);
        let conflict = Problem::Conflict { keys: "secondary-k".into(), with: "thread.new", without: "search.all" };
        assert_eq!(shortcuts.problems, [conflict]);
    }

    #[test]
    fn two_actions_can_exchange_their_keys() {
        let shortcuts = with(&[("search.all", "ctrl-p"), ("search.file", "ctrl-k")]);
        assert_eq!(keys_of(&shortcuts, "search.all").as_deref(), Some("Ctrl P"));
        assert_eq!(keys_of(&shortcuts, "search.file").as_deref(), Some("Ctrl K"));
        assert_eq!(shortcuts.problems, []);
    }

    #[test]
    fn keys_that_start_like_other_keys_are_a_conflict() {
        let shortcuts = with(&[("search.text", "ctrl-k ctrl-s")]);
        assert_eq!(keys_of(&shortcuts, "search.text").as_deref(), Some("Ctrl K puis Ctrl S"));
        assert!(matches!(&shortcuts.problems[..], [Problem::Conflict { without: "search.all", .. }]));
    }

    #[test]
    fn the_shell_keeps_the_keys_that_its_programs_use() {
        let shortcuts = with(&[("thread.new", "ctrl-alt-t"), ("search.all", "ctrl-y")]);
        let left: Vec<_> =
            shortcuts.slots.iter().filter(|slot| slot.is_for_the_shell()).map(|slot| &*slot.text).collect();
        for keys in ["ctrl-y", "ctrl-alt-t", "secondary-p", "alt-left", "escape"] {
            assert!(left.contains(&keys), "{keys}");
        }
        for keys in ["secondary-shift-f", "secondary-,", "secondary-.", "secondary-n"] {
            assert!(!left.contains(&keys), "{keys}");
        }
    }

    #[test]
    fn keys_that_cannot_work_leave_the_default() {
        for keys in ["ctrl+k", "ctrl-", "t", "shift-t", "enter", "ctrl", "ctrl-shift", "ctrl-esc", "ctrl-a-b", "f25"] {
            let shortcuts = with(&[("thread.new", keys)]);
            assert_eq!(shortcuts.problems, [Problem::Invalid { id: "thread.new", keys: keys.into() }], "{keys}");
            assert_eq!(keys_of(&shortcuts, "thread.new").as_deref(), Some("Ctrl N"), "{keys}");
        }
        for keys in ["f12", "shift-f5", "ctrl-enter", "alt-up", "ctrl--", " Ctrl-T "] {
            assert_eq!(with(&[("thread.new", keys)]).problems, [], "{keys}");
        }
    }

    #[test]
    fn a_name_without_action_is_a_problem() {
        assert_eq!(with(&[("palette", "ctrl-p")]).problems, [Problem::Unknown { id: "palette".into() }]);
    }

    #[test]
    fn the_screen_writes_the_keys_of_the_keyboard() {
        let linux = with(&[]);
        let names = ["search.text", "settings.open", "page.back", "overlay.close"].map(|id| keys_of(&linux, id));
        assert_eq!(names.map(Option::unwrap), ["Ctrl ⇧ F", "Ctrl ,", "Alt ←", "Échap"]);
        let mac = Shortcuts::new(ALL, &BTreeMap::new(), OperatingSystem::Mac);
        assert_eq!(keys_of(&mac, "search.text").as_deref(), Some("⌘ ⇧ F"));
    }
}
