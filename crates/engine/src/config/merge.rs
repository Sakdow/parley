//! From the settings to the file and back. The file has only what is different from the default values.

use protocol::Settings;
use serde_json::{Map, Value};

/// The parts of the settings that the app sets for itself. They never go in the file.
const OWN: [&[&str]; 6] = [
    &["forge", "has_token"],
    &["tracker", "has_token"],
    &["maintainer", "workspace"],
    &["maintainer", "source"],
    &["maintainer", "repo"],
    &["maintainer", "thread"],
];

/// A setting with a new name, as `(old, new)`. The release that the user also runs can know only the old name, so the
/// file has both names. An entry leaves when no release reads the old name.
type Rename = (&'static [&'static str], &'static [&'static str]);

const RENAMED: &[Rename] = &[];

/// A line of the file that the app cannot use. `path` is the place of the setting, such as `["review", "short"]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rest {
    pub path: Vec<String>,
    pub value: Value,
    pub reason: String,
}

/// The way through a text keeps 1.15. A direct conversion gives 1.149999976158142.
fn value(settings: &Settings) -> Value {
    serde_json::to_string(settings).and_then(|text| serde_json::from_str(&text)).unwrap_or_default()
}

/// What the file says about these settings. `rest` keeps the lines that the app does not understand.
pub fn to_file(settings: &Settings, rest: &[Rest]) -> Value {
    write(settings, rest, RENAMED)
}

fn write(settings: &Settings, rest: &[Rest], renamed: &[Rename]) -> Value {
    let mut file = value(settings);
    OWN.iter().for_each(|path| remove(&mut file, path));
    let mut file = different(&file, &value(&Settings::default())).unwrap_or_else(|| Value::Object(Map::new()));
    for line in rest {
        put(&mut file, &line.path, line.value.clone());
    }
    for &(old, new) in renamed {
        if let Some(value) = get(&file, new).cloned() {
            put(&mut file, old, value);
        }
    }
    file
}

fn different(now: &Value, default: &Value) -> Option<Value> {
    match (now, default) {
        (Value::Object(now), Value::Object(default)) => {
            let changed = now.iter().filter_map(|(name, value)| {
                let value = different(value, default.get(name).unwrap_or(&Value::Null))?;
                Some((name.clone(), value))
            });
            let changed: Map<String, Value> = changed.collect();
            (!changed.is_empty()).then_some(Value::Object(changed))
        }
        _ => (now != default).then(|| now.clone()),
    }
}

/// The settings that the file asks for. One wrong line does not stop the others. `known` is the file that the app
/// wrote or read last.
pub fn from_file(file: &Value, current: &Settings, known: Option<&Value>) -> (Settings, Vec<Rest>) {
    read(&rename(file, known, RENAMED), current)
}

/// The file with the new names only. The two names differ when an older release changed the old one, so the old one
/// wins, unless the app wrote it last and the user changed the new one.
fn rename(file: &Value, known: Option<&Value>, renamed: &[Rename]) -> Value {
    let mut file = file.clone();
    for &(old, new) in renamed {
        let Some(before) = take(&mut file, old) else { continue };
        let kept = known.and_then(|known| get(known, old)) == Some(&before);
        if !kept || get(&file, new).is_none() {
            put(&mut file, new, before);
        }
    }
    file
}

/// The settings of the file, with what the user changed in the app since the two were equal. `synced` is what they had
/// at this moment, and `now` is what the app has.
pub fn keep(file: &Settings, synced: &Settings, now: &Settings) -> Settings {
    let of_file = value(file);
    let mut wanted = of_file.clone();
    carry(&mut wanted, &value(synced), &value(now));
    if wanted == of_file {
        return file.clone();
    }
    serde_json::from_value(wanted).unwrap_or_else(|_| file.clone())
}

/// Writes in `to` each value that is different between `before` and `now`.
fn carry(to: &mut Value, before: &Value, now: &Value) {
    let (Value::Object(to), Value::Object(before), Value::Object(now)) = (to, before, now) else { return };
    to.retain(|name, _| now.contains_key(name) || !before.contains_key(name));
    for (name, new) in now {
        match (before.get(name), to.get_mut(name)) {
            (Some(old), _) if old == new => {}
            (Some(old @ Value::Object(_)), Some(inside @ Value::Object(_))) if new.is_object() => {
                carry(inside, old, new)
            }
            _ => drop(to.insert(name.clone(), new.clone())),
        }
    }
}

fn read(file: &Value, current: &Settings) -> (Settings, Vec<Rest>) {
    let mut wanted = value(&Settings::default());
    let now = value(current);
    for path in OWN {
        if let Some(own) = get(&now, path) {
            put(&mut wanted, path, own.clone());
        }
    }
    if let Some(maintainer) = &current.maintainer {
        let maintainer = serde_json::to_value(maintainer).unwrap_or_default();
        put(&mut wanted, &["maintainer"], maintainer);
    }
    let mut settings: Settings = serde_json::from_value(wanted.clone()).unwrap_or_else(|_| current.clone());
    let mut rest = Vec::new();
    for (path, leaf) in leaves(file, &wanted) {
        let refuse = |reason: String| Rest { path: path.clone(), value: leaf.clone(), reason };
        let mut next = wanted.clone();
        put(&mut next, &path, leaf.clone());
        match serde_json::from_value::<Settings>(next.clone()) {
            Err(error) => rest.push(refuse(error.to_string())),
            Ok(read) if get(&value(&read), &path).is_none() => rest.push(refuse("no setting has this name".into())),
            Ok(read) => (wanted, settings) = (next, read),
        }
    }
    (settings.bounded(), rest)
}

/// The values of the file with their place. An object that the settings do not have is one value.
fn leaves(file: &Value, known: &Value) -> Vec<(Vec<String>, Value)> {
    let mut found = Vec::new();
    let Value::Object(fields) = file else { return found };
    for (name, value) in fields {
        let inside = match (value, known.get(name)) {
            (Value::Object(_), Some(known @ Value::Object(_))) => leaves(value, known),
            _ => vec![(Vec::new(), value.clone())],
        };
        found.extend(inside.into_iter().map(|(mut path, value)| {
            path.insert(0, name.clone());
            (path, value)
        }));
    }
    found
}

fn get<'a>(value: &'a Value, path: &[impl AsRef<str>]) -> Option<&'a Value> {
    path.iter().try_fold(value, |value, name| value.get(name.as_ref()))
}

fn put(value: &mut Value, path: &[impl AsRef<str>], new: Value) {
    let Some((last, folders)) = path.split_last() else { return };
    let mut place = value;
    for name in folders {
        if !place.is_object() {
            return;
        }
        place = &mut place[name.as_ref()];
        if place.is_null() {
            *place = Value::Object(Map::new());
        }
    }
    if let Value::Object(fields) = place {
        fields.insert(last.as_ref().to_owned(), new);
    }
}

fn remove(value: &mut Value, path: &[&str]) {
    take(value, path);
}

fn take(value: &mut Value, path: &[&str]) -> Option<Value> {
    let (last, folders) = path.split_last()?;
    let place = folders.iter().try_fold(value, |value, name| value.get_mut(name));
    match place {
        Some(Value::Object(fields)) => fields.remove(*last),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Forge, Maintainer, ReviewSettings, ThemeChoice};
    use serde_json::json;

    fn changed() -> Settings {
        Settings {
            theme: ThemeChoice::Light,
            review: ReviewSettings { short: false, ..ReviewSettings::default() },
            forge: Forge { has_token: true, muted: vec!["team/old".into()], ..Forge::default() },
            shortcuts: [("palette".to_string(), "ctrl-p".to_string())].into(),
            ..Settings::default()
        }
    }

    #[test]
    fn the_guide_has_each_setting_and_each_text() {
        fn names(value: &Value, path: &str, all: &mut Vec<String>) {
            match value {
                Value::Object(fields) if !fields.is_empty() => fields.iter().for_each(|(name, value)| {
                    names(value, &format!("{path}{}{name}", if path.is_empty() { "" } else { "." }), all);
                }),
                _ => all.push(path.to_string()),
            }
        }
        let guide = include_str!("../../../../docs/configuration.md");
        let mut all = Vec::new();
        names(&value(&Settings::default()), "", &mut all);
        all.retain(|name| !name.ends_with(".has_token") && name != "maintainer");
        all.extend(prompts::ALL.iter().map(|original| original.key.to_string()));
        let absent: Vec<_> = all.iter().filter(|name| !guide.contains(&format!("`{name}`"))).collect();
        assert!(absent.is_empty(), "docs/configuration.md does not have {absent:?}");
    }

    #[test]
    fn the_file_has_only_the_changes() {
        assert_eq!(to_file(&Settings::default(), &[]), json!({}));
        let file = to_file(&changed(), &[]);
        let expected = json!({
            "theme": "light",
            "review": { "short": false },
            "forge": { "muted": ["team/old"] },
            "shortcuts": { "palette": "ctrl-p" },
        });
        assert_eq!(file, expected);
        assert_eq!(from_file(&file, &changed(), None), (changed(), Vec::new()));
    }

    #[test]
    fn a_number_is_the_one_that_a_person_writes() {
        let settings = Settings { contrast: 1.15, text_size: 0.92, ..Settings::default() };
        assert_eq!(to_file(&settings, &[]), json!({ "contrast": 1.15, "text_size": 0.92 }));
    }

    #[test]
    fn a_change_of_the_app_joins_the_ones_of_the_file() {
        let synced = changed();
        let mut now = Settings { trace: true, shortcuts: Default::default(), ..synced.clone() };
        now.review.hold_secs = 30;
        let mut file = Settings { theme: ThemeChoice::System, ..synced.clone() };
        file.review.short = true;
        let mut both = Settings { trace: true, shortcuts: Default::default(), ..file.clone() };
        both.review.hold_secs = 30;
        assert_eq!(keep(&file, &synced, &now), both);
        assert_eq!(keep(&file, &synced, &synced), file, "the file is right when the app changed nothing");
    }

    #[test]
    fn a_value_that_leaves_the_file_takes_its_default() {
        let (settings, rest) = from_file(&json!({ "theme": "light" }), &changed(), None);
        assert!(settings.review.short && settings.shortcuts.is_empty() && rest.is_empty());
        assert!(settings.forge.has_token, "the app knows if the keyring has a token, not the file");
    }

    #[test]
    fn one_wrong_line_does_not_stop_the_others() {
        let file = json!({
            "theme": "pink",
            "kontrast": 1.1,
            "review": { "short": false, "hold_secs": "five", "colour": 1 },
            "text_size": 1.1,
        });
        let (settings, rest) = from_file(&file, &Settings::default(), None);
        assert!(!settings.review.short && settings.text_size > 1.0);
        assert_eq!((settings.theme, settings.review.hold_secs), (ThemeChoice::Dark, 5));
        let mut names: Vec<String> = rest.iter().map(|line| line.path.join(".")).collect();
        names.sort();
        assert_eq!(names, ["kontrast", "review.colour", "review.hold_secs", "theme"]);
        let written = to_file(&settings, &rest);
        assert_eq!(written["kontrast"], json!(1.1), "the line of the user stays in the file: {written}");
        assert_eq!(written["review"]["colour"], json!(1));
    }

    #[test]
    fn the_file_changes_only_what_the_user_chooses_about_the_maintainer() {
        let maintainer = Maintainer {
            on: true,
            workspace: "ws".into(),
            source: "/src".into(),
            repo: None,
            thread: Some("th".into()),
            per_hour: 4,
        };
        let current = Settings { maintainer: Some(maintainer.clone()), ..Settings::default() };
        assert_eq!(to_file(&current, &[]), json!({ "maintainer": { "on": true, "per_hour": 4 } }));
        let (settings, rest) = from_file(&json!({ "maintainer": { "per_hour": 9 } }), &current, None);
        assert_eq!(settings.maintainer, Some(Maintainer { per_hour: 9, ..maintainer }));
        assert!(rest.is_empty());
        let (settings, _) = from_file(&json!({ "maintainer": { "per_hour": 9 } }), &Settings::default(), None);
        assert_eq!(settings.maintainer, None, "a file cannot link a session");
    }

    /// `review.short` had the name `review.brief` before.
    const RENAMED_SHORT: &[Rename] = &[(&["review", "brief"], &["review", "short"])];

    fn read_renamed(file: &Value, known: Option<&Value>) -> (Settings, Vec<Rest>) {
        read(&rename(file, known, RENAMED_SHORT), &Settings::default())
    }

    #[test]
    fn each_renamed_setting_has_a_new_name_that_exists_and_an_old_one_that_does_not() {
        let names = value(&Settings::default());
        for &(old, new) in RENAMED {
            assert!(get(&names, new).is_some(), "{new:?} is not a setting");
            assert!(get(&names, old).is_none(), "{old:?} is still a setting");
        }
    }

    #[test]
    fn a_renamed_setting_is_read_from_its_old_name_and_written_with_both() {
        let (settings, rest) = read_renamed(&json!({ "review": { "brief": false } }), None);
        assert!(!settings.review.short && rest.is_empty(), "the old name is not an error: {rest:?}");
        let written = write(&settings, &rest, RENAMED_SHORT);
        assert_eq!(written, json!({ "review": { "short": false, "brief": false } }));
    }

    #[test]
    fn an_older_release_that_changes_the_old_name_wins() {
        let file = json!({ "review": { "short": false, "brief": true } });
        assert!(read_renamed(&file, None).0.review.short);
        let known = json!({ "review": { "short": false, "brief": false } });
        assert!(read_renamed(&file, Some(&known)).0.review.short);
    }

    #[test]
    fn the_new_name_changed_by_hand_wins() {
        let known = json!({ "review": { "short": true, "brief": true } });
        let file = json!({ "review": { "short": false, "brief": true } });
        assert!(!read_renamed(&file, Some(&known)).0.review.short);
    }

    #[test]
    fn a_number_out_of_range_is_corrected() {
        assert_eq!(from_file(&json!({ "contrast": 40 }), &Settings::default(), None).0.contrast, 1.3);
    }
}
