use crate::document;
use serde_json::{Value, json};

/// A ticket to put on the server. A person is a name, and a link needs the key of a ticket of the server.
#[derive(Debug, Clone)]
pub struct TicketSpec {
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) body: Value,
    pub(crate) kind: String,
    pub(crate) status: String,
    pub(crate) priority: String,
    pub(crate) resolution: Option<String>,
    pub(crate) assignee: Option<String>,
    pub(crate) reporter: Option<String>,
    pub(crate) owners: Vec<String>,
    pub(crate) watchers: Vec<String>,
    pub(crate) labels: Vec<String>,
    pub(crate) versions: Vec<String>,
    pub(crate) points: Option<f64>,
    pub(crate) sprints: Vec<String>,
    pub(crate) due: Option<String>,
    pub(crate) parent: Option<String>,
    pub(crate) blocks: Vec<String>,
    pub(crate) files: Vec<(String, u64)>,
    /// The author, the document and what takes the place of the other fields.
    pub(crate) comments: Vec<(String, Value, Value)>,
    pub(crate) environment: Value,
    pub(crate) spent: Value,
    pub(crate) log: Value,
    pub(crate) components: Vec<String>,
    pub(crate) affects: Vec<String>,
    /// The name, the type and the value of each custom field.
    pub(crate) fields: Vec<(String, String, Value)>,
    /// How it is linked, the title and the address.
    pub(crate) pages: Vec<(String, String, String)>,
    pub(crate) changes: Vec<(String, String, String, String)>,
    pub(crate) age_hours: i64,
    pub(crate) quiet_hours: Option<i64>,
}

impl TicketSpec {
    pub fn new(key: &str, title: &str) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            body: Value::Null,
            kind: "Task".into(),
            status: "To Do".into(),
            priority: "Medium".into(),
            resolution: None,
            assignee: None,
            reporter: None,
            owners: Vec::new(),
            watchers: Vec::new(),
            labels: Vec::new(),
            versions: Vec::new(),
            points: None,
            sprints: Vec::new(),
            due: None,
            parent: None,
            blocks: Vec::new(),
            files: Vec::new(),
            comments: Vec::new(),
            environment: Value::Null,
            spent: Value::Null,
            log: Value::Null,
            components: Vec::new(),
            affects: Vec::new(),
            fields: Vec::new(),
            pages: Vec::new(),
            changes: Vec::new(),
            age_hours: 24,
            quiet_hours: None,
        }
    }

    /// A blank line starts a new paragraph.
    pub fn body(mut self, text: &str) -> Self {
        self.body = document::of(text);
        self
    }

    /// The description as Jira keeps it.
    pub fn document(mut self, document: Value) -> Self {
        self.body = document;
        self
    }

    /// `Bug` has a short workflow. `Sub-task` needs a parent. The tickets with an `Epic` as parent are not sub-tasks.
    pub fn kind(mut self, kind: &str) -> Self {
        self.kind = kind.into();
        self
    }

    /// `To Do`, `In Progress`, `In Review` or `Done`.
    pub fn status(mut self, status: &str) -> Self {
        self.status = status.into();
        self
    }

    pub fn priority(mut self, priority: &str) -> Self {
        self.priority = priority.into();
        self
    }

    pub fn resolution(mut self, resolution: &str) -> Self {
        self.resolution = Some(resolution.into());
        self
    }

    pub fn assignee(mut self, name: &str) -> Self {
        self.assignee = Some(name.into());
        self
    }

    pub fn reporter(mut self, name: &str) -> Self {
        self.reporter = Some(name.into());
        self
    }

    /// Only a server with [`crate::Builder::many_owners`] shows more than one.
    pub fn owner(mut self, name: &str) -> Self {
        self.owners.push(name.into());
        self
    }

    pub fn watcher(mut self, name: &str) -> Self {
        self.watchers.push(name.into());
        self
    }

    pub fn label(mut self, label: &str) -> Self {
        self.labels.push(label.into());
        self
    }

    pub fn version(mut self, version: &str) -> Self {
        self.versions.push(version.into());
        self
    }

    pub fn points(mut self, points: f64) -> Self {
        self.points = Some(points);
        self
    }

    /// The name of a sprint of the server. A ticket that moves from one sprint to the next keeps all of them.
    pub fn sprint(mut self, name: &str) -> Self {
        self.sprints.push(name.into());
        self
    }

    pub fn due(mut self, day: &str) -> Self {
        self.due = Some(day.into());
        self
    }

    pub fn parent(mut self, key: &str) -> Self {
        self.parent = Some(key.into());
        self
    }

    /// The other ticket shows the link too.
    pub fn blocks(mut self, key: &str) -> Self {
        self.blocks.push(key.into());
        self
    }

    pub fn file(mut self, name: &str, bytes: u64) -> Self {
        self.files.push((name.into(), bytes));
        self
    }

    pub fn say(self, author: &str, text: &str) -> Self {
        self.say_with(author, text, Value::Null)
    }

    /// `more` takes the place of the fields of the comment, such as `visibility` or `jsdPublic`.
    pub fn say_with(mut self, author: &str, text: &str, more: Value) -> Self {
        self.comments.push((author.into(), document::of(text), more));
        self
    }

    /// The field `timetracking`, such as `{ "timeSpent": "2h" }`.
    pub fn spent(mut self, value: Value) -> Self {
        self.spent = value;
        self
    }

    /// The field `worklog`, with the entries that Jira gives with the ticket and their total.
    pub fn log(mut self, value: Value) -> Self {
        self.log = value;
        self
    }

    pub fn environment(mut self, text: &str) -> Self {
        self.environment = document::of(text);
        self
    }

    pub fn component(mut self, name: &str) -> Self {
        self.components.push(name.into());
        self
    }

    /// A version that has the problem.
    pub fn affects(mut self, version: &str) -> Self {
        self.affects.push(version.into());
        self
    }

    /// A custom field. The server gives it to each ticket, without a value for the other ones. `kind` is the end of a
    /// type of Jira, such as `textfield`, or a whole type with its `:`. A second call with the name changes the value.
    pub fn field(mut self, name: &str, kind: &str, value: Value) -> Self {
        self.fields.retain(|(known, _, _)| known != name);
        self.fields.push((name.into(), kind.into(), value));
        self
    }

    /// A custom field with a long text.
    pub fn text_field(self, name: &str, text: &str) -> Self {
        self.field(name, "textarea", document::of(text))
    }

    /// A link to a page of another application. `how` is for example `mentioned in`.
    pub fn page(mut self, how: &str, title: &str, url: &str) -> Self {
        self.pages.push((how.into(), title.into(), url.into()));
        self
    }

    /// One line of the history. An empty text is a field without a value.
    pub fn change(mut self, author: &str, field: &str, from: &str, to: &str) -> Self {
        self.changes.push((author.into(), field.into(), from.into(), to.into()));
        self
    }

    pub fn age_hours(mut self, hours: i64) -> Self {
        self.age_hours = hours;
        self
    }

    /// Hours since the last change. The age by default.
    pub fn quiet_hours(mut self, hours: i64) -> Self {
        self.quiet_hours = Some(hours);
        self
    }
}

/// A comment that only the people with this role see, for [`TicketSpec::say_with`].
pub fn only_role(role: &str) -> Value {
    json!({ "visibility": { "type": "role", "value": role, "identifier": role } })
}

#[derive(Debug, Clone)]
pub struct SprintSpec {
    pub(crate) name: String,
    pub(crate) state: &'static str,
    /// The day of the end, from today.
    pub(crate) ends: i64,
}

impl SprintSpec {
    pub fn active(name: &str) -> Self {
        Self { name: name.into(), state: "active", ends: 7 }
    }

    pub fn future(name: &str) -> Self {
        Self { name: name.into(), state: "future", ends: 21 }
    }

    pub fn closed(name: &str, days_ago: i64) -> Self {
        Self { name: name.into(), state: "closed", ends: -days_ago }
    }
}

/// A board of a team.
#[derive(Debug, Clone)]
pub struct BoardSpec {
    pub(crate) name: String,
    /// `scrum` or `kanban`.
    pub(crate) kind: &'static str,
    pub(crate) sprints: Vec<String>,
}

impl BoardSpec {
    pub fn scrum(name: &str) -> Self {
        Self { name: name.into(), kind: "scrum", sprints: Vec::new() }
    }

    /// Jira refuses to give the sprints of this board.
    pub fn kanban(name: &str) -> Self {
        Self { name: name.into(), kind: "kanban", sprints: Vec::new() }
    }

    /// The name of a sprint of the server.
    pub fn sprint(mut self, name: &str) -> Self {
        self.sprints.push(name.into());
        self
    }
}
