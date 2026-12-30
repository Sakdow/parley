use serde::Deserialize;

const SPRINT: &str = "com.pyxis.greenhopper.jira:gh-sprint";
const POINTS: &str = "com.pyxis.greenhopper.jira:jsw-story-points";
/// The names of the estimate. Its type is the one of any number, so only the name tells it.
const POINT_NAMES: [&str; 2] = ["story points", "story point estimate"];

/// A line of `/field`.
#[derive(Deserialize)]
pub struct Field {
    id: String,
    #[serde(default)]
    name: String,
    /// The names in a search. They stay in English when Jira translates `name`.
    #[serde(default, rename = "clauseNames")]
    clauses: Vec<String>,
    schema: Option<Schema>,
}

#[derive(Deserialize)]
struct Schema {
    #[serde(default, rename = "type")]
    kind: String,
    items: Option<String>,
    custom: Option<String>,
}

/// The fields whose id changes from one site to another.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub sprint: Vec<String>,
    pub points: Vec<String>,
    pub owner: Option<OwnerField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerField {
    pub id: String,
    /// The field holds a list of people.
    pub many: bool,
}

impl Field {
    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name) || self.clauses.iter().any(|c| c.eq_ignore_ascii_case(name))
    }

    fn is_of(&self, custom: &str) -> bool {
        self.schema.as_ref().is_some_and(|s| s.custom.as_deref() == Some(custom))
    }

    fn is_points(&self) -> bool {
        let number = self.schema.as_ref().is_some_and(|s| s.kind == "number");
        self.is_of(POINTS) || number && POINT_NAMES.iter().any(|name| self.is(name))
    }

    fn owner(&self) -> Option<OwnerField> {
        let schema = self.schema.as_ref()?;
        let many = schema.kind == "array" && schema.items.as_deref() == Some("user");
        (many || schema.kind == "user").then(|| OwnerField { id: self.id.clone(), many })
    }
}

impl Fields {
    /// `owner` is what the user wrote in the settings: the id of a field, or its name.
    pub fn find(all: &[Field], owner: Option<&str>) -> Self {
        let ids = |test: &dyn Fn(&Field) -> bool| all.iter().filter(|f| test(f)).map(|f| f.id.clone()).collect();
        let owner = owner.map(str::trim).filter(|name| !name.is_empty()).and_then(|name| {
            let by_id = all.iter().filter(|f| f.id == name);
            by_id.chain(all.iter().filter(|f| f.is(name))).find_map(Field::owner)
        });
        Self { sprint: ids(&|f| f.is_of(SPRINT)), points: ids(&Field::is_points), owner }
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.sprint.iter().chain(&self.points).chain(self.owner.iter().map(|o| &o.id)).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn all() -> Vec<Field> {
        let user = |kind: &str| json!({ "type": kind, "custom": "types:userpicker" });
        serde_json::from_value(json!([
            { "id": "summary", "name": "Summary", "schema": { "type": "string", "system": "summary" } },
            { "id": "issuekey", "name": "Key" },
            { "id": "customfield_1", "name": "Sprint", "schema": { "type": "array", "items": "json", "custom": SPRINT } },
            { "id": "customfield_2", "name": "Story Points", "schema": { "type": "number", "custom": "types:float" } },
            { "id": "customfield_3", "name": "Estimation", "schema": { "type": "number", "custom": POINTS } },
            { "id": "customfield_4", "name": "Story points", "schema": { "type": "string", "custom": "types:text" } },
            { "id": "customfield_5", "name": "Owner", "schema": { "type": "string", "custom": "types:text" } },
            { "id": "customfield_6", "name": "Owner", "schema": user("user") },
            { "id": "customfield_7", "name": "Propriétaires", "clauseNames": ["cf[7]", "Owners"],
              "schema": { "type": "array", "items": "user", "custom": "types:people" } },
            { "id": "Owner", "name": "Another", "schema": user("user") },
        ]))
        .unwrap()
    }

    fn owner(text: &str) -> Option<(String, bool)> {
        Fields::find(&all(), Some(text)).owner.map(|o| (o.id, o.many))
    }

    #[test]
    fn the_sprint_and_the_points_are_found_by_their_type() {
        let fields = Fields::find(&all(), None);
        assert_eq!(fields.sprint, ["customfield_1"]);
        assert_eq!(fields.points, ["customfield_2", "customfield_3"]);
        assert_eq!(fields.owner, None);
    }

    #[test]
    fn the_owner_is_a_field_of_people_with_this_id_or_this_name() {
        assert_eq!(owner("customfield_7"), Some(("customfield_7".into(), true)));
        assert_eq!(owner(" owners "), Some(("customfield_7".into(), true)));
        assert_eq!(owner("Owner"), Some(("Owner".into(), false)), "the id comes before the name");
        assert_eq!(owner("owner"), Some(("customfield_6".into(), false)), "a text is not a person");
        assert_eq!((owner("Summary"), owner("Nothing"), owner("  ")), (None, None, None));
    }
}
