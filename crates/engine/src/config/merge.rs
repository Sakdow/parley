//! From the settings to the file and back. The file has only what is different from the default values.

use protocol::Settings;
use serde_json::{Map, Value};

/// The parts of the settings that the app sets for itself. They never go in the file.
const OWN: [&[&str]; 5] = [
    &["forge", "has_token"],
    &["maintainer", "workspace"],
    &["maintainer", "source"],
    &["maintainer", "repo"],
    &["maintainer", "thread"],
];

/// A line of the file that the app cannot use. `path` is the place of the setting, such as `["review", "short"]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rest {
    pub path: Vec<String>,
    pub value: Value,
    pub reason: String,
}

fn value(settings: &Settings) -> Value {
    serde_json::to_value(settings).unwrap_or_default()
}

/// What the file says about these settings. `rest` keeps the lines that the app does not understand.
pub fn to_file(settings: &Settings, rest: &[Rest]) -> Value {
    let mut file = value(settings);
    OWN.iter().for_each(|path| remove(&mut file, path));
    let mut file = different(&file, &value(&Settings::default())).unwrap_or_else(|| Value::Object(Map::new()));
    for line in rest {
        put(&mut file, &line.path, line.value.clone());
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

/// The settings that the file asks for. One wrong line does not stop the others.
pub fn from_file(file: &Value, current: &Settings) -> (Settings, Vec<Rest>) {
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
    let Some((last, folders)) = path.split_last() else { return };
    let place = folders.iter().try_fold(value, |value, name| value.get_mut(name));
    if let Some(Value::Object(fields)) = place {
        fields.remove(*last);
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
        all.retain(|name| name != "forge.has_token" && name != "maintainer");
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
        assert_eq!(from_file(&file, &changed()), (changed(), Vec::new()));
    }

    #[test]
    fn a_value_that_leaves_the_file_takes_its_default() {
        let (settings, rest) = from_file(&json!({ "theme": "light" }), &changed());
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
        let (settings, rest) = from_file(&file, &Settings::default());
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
        let (settings, rest) = from_file(&json!({ "maintainer": { "per_hour": 9 } }), &current);
        assert_eq!(settings.maintainer, Some(Maintainer { per_hour: 9, ..maintainer }));
        assert!(rest.is_empty());
        let (settings, _) = from_file(&json!({ "maintainer": { "per_hour": 9 } }), &Settings::default());
        assert_eq!(settings.maintainer, None, "a file cannot link a session");
    }

    #[test]
    fn a_number_out_of_range_is_corrected() {
        assert_eq!(from_file(&json!({ "contrast": 40 }), &Settings::default()).0.contrast, 1.3);
    }
}
