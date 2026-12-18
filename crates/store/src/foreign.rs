//! The fields of a row that another program wrote and this one does not know. The app of the releases and the app of
//! development share the database, so a program that writes an object again keeps them for the other one.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

/// A place in a JSON value: a field name, or a position in a list of `of` items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Field(String),
    Item { index: usize, of: usize },
}

pub(crate) type Unknown = Vec<(Vec<Step>, Value)>;

/// The parts of `stored` that `T` does not read. Empty if `T` reads nothing of it.
pub(crate) fn unknown<T: Serialize + DeserializeOwned>(stored: &[u8]) -> Unknown {
    let Ok(stored) = serde_json::from_slice::<Value>(stored) else { return Vec::new() };
    let Ok(read) = T::deserialize(&stored) else { return Vec::new() };
    let Ok(known) = serde_json::to_value(read) else { return Vec::new() };
    let mut found = Vec::new();
    missing(&stored, &known, &mut Vec::new(), &mut found);
    found
}

fn missing(stored: &Value, known: &Value, place: &mut Vec<Step>, found: &mut Unknown) {
    match (stored, known) {
        (Value::Object(stored), Value::Object(known)) => {
            for (name, value) in stored {
                place.push(Step::Field(name.clone()));
                match known.get(name) {
                    Some(known) => missing(value, known, place, found),
                    None if !value.is_null() => found.push((place.clone(), value.clone())),
                    None => {}
                }
                place.pop();
            }
        }
        (Value::Array(stored), Value::Array(known)) if stored.len() == known.len() => {
            for (index, (value, known)) in stored.iter().zip(known).enumerate() {
                place.push(Step::Item { index, of: stored.len() });
                missing(value, known, place, found);
                place.pop();
            }
        }
        _ => {}
    }
}

/// `new` with the `unknown` parts, where `new` still has their place and not their field. A list that changed its
/// length gives no place, because its items can have moved.
pub(crate) fn with(new: &impl Serialize, unknown: Unknown) -> serde_json::Result<Vec<u8>> {
    let mut value = serde_json::to_value(new)?;
    for (place, part) in unknown {
        let Some((Step::Field(name), parents)) = place.split_last() else { continue };
        let parent = parents.iter().try_fold(&mut value, |value, step| match step {
            Step::Field(name) => value.get_mut(name),
            Step::Item { index, of } => value.as_array_mut().filter(|items| items.len() == *of)?.get_mut(*index),
        });
        if let Some(Value::Object(fields)) = parent {
            fields.entry(name.clone()).or_insert(part);
        }
    }
    serde_json::to_vec(&value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::json;

    #[derive(Debug, Serialize, Deserialize)]
    struct Thread {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        parts: Vec<Part>,
    }

    #[derive(Debug, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Part {
        Text { text: String },
    }

    fn stored(value: Value) -> Vec<u8> {
        serde_json::to_vec(&value).unwrap()
    }

    #[test]
    fn the_fields_of_another_program_stay_at_their_place() {
        let row = stored(json!({
            "title": "old", "effort": "high",
            "parts": [{ "kind": "text", "text": "a", "lang": "fr" }],
        }));
        let unknown = unknown::<Thread>(&row);
        assert_eq!(unknown.len(), 2, "{unknown:?}");
        let new = Thread { title: "new".into(), note: None, parts: vec![Part::Text { text: "b".into() }] };
        let written: Value = serde_json::from_slice(&with(&new, unknown).unwrap()).unwrap();
        let expected = json!({
            "title": "new", "effort": "high",
            "parts": [{ "kind": "text", "text": "b", "lang": "fr" }],
        });
        assert_eq!(written, expected);
    }

    #[test]
    fn a_list_of_another_length_keeps_no_field_of_its_items() {
        let row = stored(json!({ "title": "old", "parts": [{ "kind": "text", "text": "a", "lang": "fr" }] }));
        let text = |text: &str| Part::Text { text: text.into() };
        let new = Thread { title: "new".into(), note: None, parts: vec![text("b"), text("a")] };
        let written: Value = serde_json::from_slice(&with(&new, unknown::<Thread>(&row)).unwrap()).unwrap();
        assert_eq!(written["parts"], json!([{ "kind": "text", "text": "b" }, { "kind": "text", "text": "a" }]));
    }

    #[test]
    fn a_known_field_that_the_program_empties_stays_empty() {
        let row = stored(json!({ "title": "old", "note": "gone", "parts": [] }));
        assert!(unknown::<Thread>(&row).is_empty(), "this program knows `note`");
    }

    #[test]
    fn a_row_that_this_program_cannot_read_gives_nothing() {
        let row = stored(json!({ "title": "old", "parts": [{ "kind": "image" }] }));
        assert!(unknown::<Thread>(&row).is_empty());
    }
}
