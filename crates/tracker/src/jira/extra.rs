//! The fields that [`protocol::Ticket`] has no place for, as a person reads them.

use super::json::Batch;
use crate::adf;
use serde_json::{Map, Value};

/// The other fields of Jira itself are its own numbers, such as the votes and the time of the last view.
const SYSTEM: [&str; 6] = ["environment", "components", "versions", "security", "timetracking", "worklog"];
const TIME: usize = 4;
const LOG: usize = 5;
/// A part of the type of the custom fields that Jira and its apps keep for themselves.
const TECHNICAL: [&str; 11] = [
    "gh-lexo-rank",
    "gh-global-rank",
    "gh-epic-color",
    "gh-epic-status",
    "jsw-issue-color",
    "devsummary",
    "timeinstatus",
    "firstresponsedate",
    "sd-sla-field",
    "sd-approvals",
    "vp-origin",
];

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Extra {
    /// The name of each field that has a value, and its Markdown.
    pub fields: Vec<(String, String)>,
    /// The names of the fields whose value has a shape that nobody knows here.
    pub strange: Vec<String>,
    /// The texts of the work log that did not come with the ticket.
    pub logs_left: usize,
}

struct Strange;

/// `names` and `schema` are the ones that Jira gives with the ticket.
pub fn read<'a>(
    fields: impl Iterator<Item = (&'a String, &'a Value)>,
    names: &Map<String, Value>,
    schema: &Map<String, Value>,
) -> Extra {
    let mut found: Vec<(usize, String, &Value)> = Vec::new();
    for (id, value) in fields {
        let place = match SYSTEM.iter().position(|name| name == id) {
            Some(place) => place,
            None if is_for_people(id, schema) => SYSTEM.len(),
            None => continue,
        };
        let name = names.get(id).and_then(Value::as_str).unwrap_or(id);
        found.push((place, name.trim().into(), value));
    }
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut extra = Extra::default();
    for (place, name, value) in found {
        let found = match place {
            LOG => log(value, &mut extra.logs_left),
            TIME => time(value),
            _ => text(value),
        };
        match found {
            Ok(text) if text.is_empty() => {}
            Ok(text) => extra.fields.push((name, text)),
            Err(Strange) => extra.strange.push(name),
        }
    }
    extra
}

fn is_for_people(id: &str, schema: &Map<String, Value>) -> bool {
    let kind = schema.get(id).and_then(|schema| schema["custom"].as_str()).unwrap_or_default();
    id.starts_with("customfield_") && !TECHNICAL.iter().any(|word| kind.contains(word))
}

/// The estimate and the time that people spent.
fn time(value: &Value) -> Result<String, Strange> {
    let part = |name: &str, what: &str| {
        let time = value[name].as_str().filter(|time| !time.is_empty() && *time != "0m");
        time.map(|time| format!("{time} {what}"))
    };
    let parts = [part("originalEstimate", "estimated"), part("timeSpent", "spent"), part("remainingEstimate", "left")];
    Ok(parts.into_iter().flatten().collect::<Vec<_>>().join(", "))
}

/// The texts that people wrote with the time of their work. A time alone is in the total.
fn log(value: &Value, left: &mut usize) -> Result<String, Strange> {
    if value.is_null() {
        return Ok(String::new());
    }
    let batch: Batch = serde_json::from_value(value.clone()).map_err(|_| Strange)?;
    *left = batch.total.saturating_sub(batch.items.len());
    let one = |item: &Value| {
        let text = adf::to_markdown(&item["comment"]).trim().to_string();
        let name = item["author"]["displayName"].as_str().unwrap_or("Someone");
        let day = item["started"].as_str().and_then(|at| at.split('T').next()).unwrap_or_default();
        let time = item["timeSpent"].as_str().unwrap_or_default();
        (!text.is_empty()).then(|| format!("{name}, {day}, {time}: {text}"))
    };
    Ok(batch.items.iter().filter_map(one).collect::<Vec<_>>().join("\n\n"))
}

/// Empty for a value that says nothing.
fn text(value: &Value) -> Result<String, Strange> {
    Ok(match value {
        Value::Null => String::new(),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.into(),
        // `3.0` shows as `3`.
        Value::Number(number) => {
            number.as_i64().map(|n| n.to_string()).or(number.as_f64().map(|n| n.to_string())).unwrap_or_default()
        }
        Value::String(text) => text.trim().into(),
        Value::Array(items) => {
            let mut texts = items.iter().map(text).collect::<Result<Vec<_>, _>>()?;
            texts.retain(|text| !text.is_empty());
            texts.join(if texts.iter().any(|text| text.contains('\n')) { "\n\n" } else { ", " })
        }
        Value::Object(map) if map.is_empty() => String::new(),
        Value::Object(map) if map.get("type").is_some_and(|kind| kind == "doc") => {
            adf::to_markdown(value).trim().into()
        }
        Value::Object(map) => of_object(map)?,
    })
}

/// A choice, a person, a group, a version, another ticket or a period.
fn of_object(map: &Map<String, Value>) -> Result<String, Strange> {
    let word = |name: &str| map.get(name).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty());
    let part = |name: &str| map.get(name).map_or_else(|| Ok(String::new()), text);
    if map.contains_key("value") {
        // A choice in a list that depends on another list has a child.
        let parts = [part("value")?, part("child")?];
        return Ok(parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" / "));
    }
    if let Some(name) = ["displayName", "name", "title", "key"].into_iter().find_map(word) {
        return Ok(name.into());
    }
    if !map.contains_key("start") && !map.contains_key("end") {
        return Err(Strange);
    }
    match (part("start")?, part("end")?) {
        (start, end) if start.is_empty() && end.is_empty() => Ok(String::new()),
        (start, end) if end.is_empty() => Ok(format!("from {start}")),
        (start, end) => Ok(format!("{start} to {end}").trim().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn written(value: &Value) -> Option<String> {
        text(value).ok()
    }

    #[test]
    fn each_shape_of_a_value_gives_its_text() {
        let doc = json!({ "type": "doc", "version": 1, "content": [
            { "type": "paragraph", "content": [{ "type": "text", "text": "One" }] },
            { "type": "rule" },
        ] });
        let person =
            json!({ "accountId": "712020:heron", "emailAddress": "heron@tracker.test", "displayName": "Heron" });
        for (value, expected) in [
            (json!("  A text "), "A text"),
            (json!(3.0), "3"),
            (json!(0.5), "0.5"),
            (json!(true), "yes"),
            (doc, "One\n\n---"),
            (json!({ "self": "x", "value": "Europe", "id": "1" }), "Europe"),
            (json!({ "value": "Europe", "child": { "value": "France" } }), "Europe / France"),
            (person, "Heron"),
            (json!([{ "name": "Cart" }, { "name": "Payment" }]), "Cart, Payment"),
            (json!(["one", "two\nlines"]), "one\n\ntwo\nlines"),
            (json!({ "id": "7", "key": "SHOP-7" }), "SHOP-7"),
            (json!({ "start": "2027-01-01", "end": "2027-01-08" }), "2027-01-01 to 2027-01-08"),
            (json!({ "start": "2027-01-01", "end": null }), "from 2027-01-01"),
        ] {
            assert_eq!(written(&value).as_deref(), Some(expected), "{value}");
        }
        for nothing in [json!(null), json!(""), json!([]), json!({}), json!([null, " "]), json!({ "start": null })] {
            assert_eq!(written(&nothing).as_deref(), Some(""), "{nothing}");
        }
        assert_eq!(written(&json!({ "workspaceId": "1", "objectId": "2" })), None);
    }

    #[test]
    fn only_the_fields_that_a_person_reads_come_in_a_fixed_order() {
        let custom = |kind: &str| json!({ "type": "any", "custom": kind });
        let fields = json!({
            "customfield_1": "Given a cart, then a total",
            "customfield_2": "0|i0003z:",
            "customfield_3": "{}",
            "customfield_4": null,
            "customfield_5": [{ "objectId": "9" }],
            "customfield_6": "Before the rest",
            "components": [{ "name": "Cart" }],
            "environment": "Production",
            "votes": { "votes": 3 },
            "workratio": -1,
        });
        let names = json!({
            "customfield_1": "Steps", "customfield_2": "Rank", "customfield_3": "Development", "customfield_4": "Empty",
            "customfield_5": "Assets", "components": "Components", "environment": "Environment", "votes": "Votes",
        });
        let schema = json!({
            "customfield_1": custom("com.atlassian.jira.plugin.system.customfieldtypes:textarea"),
            "customfield_2": custom("com.pyxis.greenhopper.jira:gh-lexo-rank"),
            "customfield_3": custom("com.atlassian.jira.plugins.jira-development-integration-plugin:devsummarycf"),
        });
        let [fields, names, schema] = [fields, names, schema].map(|value| value.as_object().cloned().unwrap());
        let extra = read(fields.iter(), &names, &schema);
        let pairs: Vec<_> = extra.fields.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
        let expected = [
            ("Environment", "Production"),
            ("Components", "Cart"),
            ("Steps", "Given a cart, then a total"),
            ("customfield_6", "Before the rest"),
        ];
        assert_eq!((pairs.as_slice(), extra.strange), (expected.as_slice(), vec!["Assets".to_string()]));
    }
}
