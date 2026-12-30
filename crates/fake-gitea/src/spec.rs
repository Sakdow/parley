/// A check of the last commit. With a job, Gitea Actions ran it and has its log.
#[derive(Debug, Clone)]
pub(crate) struct CheckSpec {
    pub name: String,
    pub state: String,
    pub detail: String,
    pub url: String,
    pub job: Option<JobSpec>,
}

#[derive(Debug, Clone)]
pub(crate) struct JobSpec {
    /// `None` when the forge deleted it.
    pub log: Option<String>,
    /// The event `pull_request_target` gives the commit of the base to the run.
    pub on_base: bool,
}

/// A pull request to put on the server.
#[derive(Debug, Clone)]
pub struct PullSpec {
    pub(crate) slug: String,
    pub(crate) number: u32,
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) author: String,
    pub(crate) head: String,
    pub(crate) base: String,
    pub(crate) diff: String,
    pub(crate) commits: u32,
    pub(crate) draft: bool,
    pub(crate) conflict: bool,
    pub(crate) labels: Vec<String>,
    pub(crate) asked: Vec<String>,
    pub(crate) team: Vec<String>,
    pub(crate) age_minutes: i64,
    pub(crate) quiet_minutes: Option<i64>,
    pub(crate) remarks: Vec<RemarkSpec>,
    pub(crate) talk: Vec<(String, String)>,
    pub(crate) checks: Vec<CheckSpec>,
    pub(crate) shas: Option<(String, String)>,
    pub(crate) fork: Option<String>,
}

impl PullSpec {
    pub fn new(slug: &str, number: u32, title: &str, author: &str) -> Self {
        Self {
            slug: slug.into(),
            number,
            title: title.into(),
            body: String::new(),
            author: author.into(),
            head: format!("topic-{number}"),
            base: "main".into(),
            diff: String::new(),
            commits: 1,
            draft: false,
            conflict: false,
            labels: Vec::new(),
            asked: Vec::new(),
            team: Vec::new(),
            age_minutes: 60,
            quiet_minutes: None,
            remarks: Vec::new(),
            talk: Vec::new(),
            checks: Vec::new(),
            shas: None,
            fork: None,
        }
    }

    pub fn body(mut self, body: &str) -> Self {
        self.body = body.into();
        self
    }

    pub fn branches(mut self, head: &str, base: &str) -> Self {
        (self.head, self.base) = (head.into(), base.into());
        self
    }

    /// The repository that has the branch, if it is not the one of the pull request.
    pub fn fork(mut self, slug: &str) -> Self {
        self.fork = Some(slug.into());
        self
    }

    /// The last commits of the two branches, for a test with a real repository.
    pub fn shas(mut self, head: &str, base: &str) -> Self {
        self.shas = Some((head.into(), base.into()));
        self
    }

    pub fn diff(mut self, diff: impl Into<String>) -> Self {
        self.diff = diff.into();
        self
    }

    pub fn commits(mut self, commits: u32) -> Self {
        self.commits = commits;
        self
    }

    pub fn draft(mut self) -> Self {
        self.draft = true;
        self
    }

    pub fn conflict(mut self) -> Self {
        self.conflict = true;
        self
    }

    pub fn label(mut self, label: &str) -> Self {
        self.labels.push(label.into());
        self
    }

    /// Asks this user for a review.
    pub fn ask(mut self, login: &str) -> Self {
        self.asked.push(login.into());
        self
    }

    /// Asks a team for a review. The members see the pull request in their search, but not in `requested_reviewers`.
    pub fn ask_team(mut self, members: &[&str]) -> Self {
        self.team = members.iter().map(|m| m.to_string()).collect();
        self
    }

    pub fn age_minutes(mut self, minutes: i64) -> Self {
        self.age_minutes = minutes;
        self
    }

    /// Minutes since the last change. The age by default.
    pub fn quiet_minutes(mut self, minutes: i64) -> Self {
        self.quiet_minutes = Some(minutes);
        self
    }

    pub fn remark(mut self, remark: RemarkSpec) -> Self {
        self.remarks.push(remark);
        self
    }

    /// A message in the conversation of the pull request, outside the code.
    pub fn say(mut self, author: &str, body: &str) -> Self {
        self.talk.push((author.into(), body.into()));
        self
    }

    /// `state` is one of the words of Gitea: `pending`, `success`, `failure`, `error`, `warning`, `skipped`.
    pub fn check(mut self, name: &str, state: &str, detail: &str) -> Self {
        let (name, state, detail) = (name.into(), state.into(), detail.into());
        self.checks.push(CheckSpec { name, state, detail, url: String::new(), job: None });
        self
    }

    /// Gitea Actions ran the last check. `None` when its log is not there any more.
    pub fn job(mut self, log: Option<&str>) -> Self {
        if let Some(check) = self.checks.last_mut() {
            check.job = Some(JobSpec { log: log.map(String::from), on_base: false });
        }
        self
    }

    /// The run of the last check has the commit of the base, as for the event `pull_request_target`.
    pub fn on_base(mut self) -> Self {
        if let Some(job) = self.checks.last_mut().and_then(|check| check.job.as_mut()) {
            job.on_base = true;
        }
        self
    }

    /// The address of the log of the last check.
    pub fn log(mut self, url: &str) -> Self {
        if let Some(check) = self.checks.last_mut() {
            check.url = url.into();
        }
        self
    }
}

/// A comment on a line of code.
#[derive(Debug, Clone)]
pub struct RemarkSpec {
    pub(crate) author: String,
    pub(crate) path: String,
    /// Less than 0 for a line of the old file, as in the database of Gitea.
    pub(crate) line: i64,
    pub(crate) body: String,
    pub(crate) replies: Vec<(String, String)>,
    pub(crate) resolved_by: Option<String>,
}

impl RemarkSpec {
    pub fn new(author: &str, path: &str, line: u32, body: &str) -> Self {
        Self {
            author: author.into(),
            path: path.into(),
            line: line.into(),
            body: body.into(),
            replies: Vec::new(),
            resolved_by: None,
        }
    }

    pub fn on_old_line(mut self) -> Self {
        self.line = -self.line.abs();
        self
    }

    pub fn reply(mut self, author: &str, body: &str) -> Self {
        self.replies.push((author.into(), body.into()));
        self
    }

    pub fn resolved_by(mut self, login: &str) -> Self {
        self.resolved_by = Some(login.into());
        self
    }
}
