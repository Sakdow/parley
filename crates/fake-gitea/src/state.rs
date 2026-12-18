use crate::{Fault, PullSpec, RemarkSpec, diff};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

/// A request that asked the server to change something.
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    pub by: String,
    pub method: String,
    pub path: String,
    pub body: Value,
    /// 0 when the server did not answer.
    pub status: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewState {
    Pending,
    Comment,
    Approved,
    RequestChanges,
}

impl ReviewState {
    pub fn parse(event: &str) -> Self {
        match event {
            "COMMENT" => Self::Comment,
            "APPROVED" => Self::Approved,
            "REQUEST_CHANGES" => Self::RequestChanges,
            _ => Self::Pending,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Comment => "COMMENT",
            Self::Approved => "APPROVED",
            Self::RequestChanges => "REQUEST_CHANGES",
        }
    }

    fn decides(self) -> bool {
        matches!(self, Self::Approved | Self::RequestChanges)
    }
}

pub struct Remark {
    pub id: u64,
    pub author: String,
    pub path: String,
    pub line: i64,
    pub body: String,
    pub resolver: Option<String>,
    pub at: i64,
}

pub struct Review {
    pub id: u64,
    pub author: String,
    pub state: ReviewState,
    pub body: String,
    pub commit: String,
    pub dismissed: bool,
    pub at: i64,
    pub remarks: Vec<Remark>,
}

pub struct Said {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub at: i64,
}

/// A request of review, for a user or for the members of a team.
pub struct Asked {
    pub id: u64,
    pub login: Option<String>,
    pub members: Vec<String>,
    pub at: i64,
}

pub struct Pull {
    pub id: u64,
    pub spec: PullSpec,
    pub head_sha: String,
    pub base_sha: String,
    pub merge_base: String,
    pub size: diff::Size,
    pub closed: bool,
    pub merged: bool,
    pub created: i64,
    pub updated: i64,
    pub asked: Vec<Asked>,
    pub reviews: Vec<Review>,
    pub said: Vec<Said>,
}

impl Pull {
    /// Gitea never lists a pull request of the user here.
    pub fn waits_for(&self, login: &str) -> bool {
        self.spec.author != login
            && self.asked.iter().any(|a| a.login.as_deref() == Some(login) || a.members.iter().any(|m| m == login))
    }

    pub fn remark_mut(&mut self, id: u64) -> Option<&mut Remark> {
        self.reviews.iter_mut().flat_map(|r| &mut r.remarks).find(|r| r.id == id)
    }
}

/// The status and the message of an error.
pub type Refused = (u16, String);

pub struct ReviewInput {
    pub event: ReviewState,
    pub body: String,
    pub commit: String,
    /// The path, the line and the text.
    pub remarks: Vec<(String, i64, String)>,
}

#[derive(Default)]
pub struct State {
    pub base_url: String,
    pub users: Vec<String>,
    pub repos: Vec<String>,
    pub pulls: Vec<Pull>,
    pub faults: Vec<Fault>,
    pub writes: Vec<Write>,
    pub requests: Vec<String>,
    clock: i64,
    last_id: u64,
}

impl State {
    /// Moves at each call, because the dates of Gitea have a precision of one second.
    pub fn tick(&mut self) -> i64 {
        let real = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        self.clock = real.max(self.clock + 1);
        self.clock
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    pub fn pull(&self, slug: &str, number: u32) -> Option<&Pull> {
        self.pulls.iter().find(|p| p.spec.slug.eq_ignore_ascii_case(slug) && p.spec.number == number)
    }

    pub fn pull_mut(&mut self, slug: &str, number: u32) -> Option<&mut Pull> {
        self.pulls.iter_mut().find(|p| p.spec.slug.eq_ignore_ascii_case(slug) && p.spec.number == number)
    }

    pub fn touch(&mut self, slug: &str, number: u32, change: impl FnOnce(&mut Pull, i64)) -> bool {
        let now = self.tick();
        let Some(pull) = self.pull_mut(slug, number) else { return false };
        change(pull, now);
        pull.updated = now;
        true
    }

    pub fn add_user(&mut self, login: &str) {
        if !self.users.iter().any(|u| u == login) {
            self.users.push(login.into());
        }
    }

    pub fn add_repo(&mut self, slug: &str) {
        if !self.repos.iter().any(|r| r == slug) {
            self.repos.push(slug.into());
        }
    }

    pub fn add_pull(&mut self, spec: PullSpec) {
        let now = self.tick();
        let created = now - spec.age_minutes * 60;
        let updated = now - spec.quiet_minutes.unwrap_or(spec.age_minutes) * 60;
        self.add_repo(&spec.slug);
        let people = spec.asked.iter().chain(&spec.team).chain(spec.remarks.iter().map(|r| &r.author));
        for login in people.chain([&spec.author]).cloned().collect::<Vec<_>>() {
            self.add_user(&login);
        }

        let key = format!("{}#{}", spec.slug, spec.number);
        let mut asked: Vec<_> = spec
            .asked
            .iter()
            .map(|login| Asked { id: self.next_id(), login: Some(login.clone()), members: Vec::new(), at: created })
            .collect();
        if !spec.team.is_empty() {
            asked.push(Asked { id: self.next_id(), login: None, members: spec.team.clone(), at: created });
        }
        let said = spec
            .talk
            .iter()
            .map(|(author, body)| Said { id: self.next_id(), author: author.clone(), body: body.clone(), at: updated })
            .collect();

        let (head_sha, base_sha, merge_base) = match &spec.shas {
            Some((head, base)) => (head.clone(), base.clone(), base.clone()),
            None => {
                (sha(&format!("{key} head")), sha(&format!("{} base", spec.slug)), sha(&format!("{key} merge base")))
            }
        };
        let mut pull = Pull {
            id: self.next_id(),
            head_sha,
            base_sha,
            merge_base,
            size: diff::size(&spec.diff),
            closed: false,
            merged: false,
            created,
            updated,
            asked,
            reviews: Vec::new(),
            said,
            spec,
        };
        for remark in pull.spec.remarks.clone() {
            let review = self.review_of(remark, &pull.head_sha, updated);
            pull.reviews.push(review);
        }
        self.pulls.push(pull);
    }

    fn review_of(&mut self, spec: RemarkSpec, commit: &str, at: i64) -> Review {
        let mut remarks = vec![Remark {
            id: self.next_id(),
            author: spec.author.clone(),
            path: spec.path.clone(),
            line: spec.line,
            body: spec.body,
            resolver: spec.resolved_by,
            at,
        }];
        for (author, body) in spec.replies {
            let (id, path) = (self.next_id(), spec.path.clone());
            remarks.push(Remark { id, author, path, line: spec.line, body, resolver: None, at });
        }
        Review {
            id: self.next_id(),
            author: spec.author,
            state: ReviewState::Comment,
            body: String::new(),
            commit: commit.into(),
            dismissed: false,
            at,
            remarks,
        }
    }

    pub fn remark(&mut self, slug: &str, number: u32, spec: RemarkSpec) -> u64 {
        let now = self.tick();
        self.add_user(&spec.author);
        let review = self.review_of(spec, "", now);
        let id = review.remarks[0].id;
        self.touch(slug, number, |pull, _| pull.reviews.push(Review { commit: pull.head_sha.clone(), ..review }));
        id
    }

    pub fn say(&mut self, slug: &str, number: u32, author: &str, body: &str) -> u64 {
        let id = self.next_id();
        self.add_user(author);
        self.touch(slug, number, |pull, at| {
            pull.said.push(Said { id, author: author.into(), body: body.into(), at });
        });
        id
    }

    pub fn ask(&mut self, slug: &str, number: u32, login: &str) {
        let id = self.next_id();
        self.add_user(login);
        self.touch(slug, number, |pull, at| {
            pull.asked.retain(|a| a.login.as_deref() != Some(login));
            pull.asked.push(Asked { id, login: Some(login.into()), members: Vec::new(), at });
        });
    }

    /// `half` stops the work after this number of comments and leaves the review pending.
    pub fn review(
        &mut self,
        slug: &str,
        number: u32,
        me: &str,
        input: &ReviewInput,
        half: Option<usize>,
    ) -> Result<u64, Refused> {
        let pull = self.pull(slug, number).ok_or_else(not_found)?;
        check(input, pull.spec.author == me)?;
        let commit = if input.commit.is_empty() { pull.head_sha.clone() } else { input.commit.clone() };

        for (path, line, body) in input.remarks.iter().take(half.unwrap_or(usize::MAX)) {
            let (id, fresh) = (self.next_id(), self.next_id());
            let (path, line, body, author) = (path.clone(), *line, body.clone(), me.to_string());
            let commit = commit.clone();
            self.touch(slug, number, |pull, at| {
                let remark = Remark { id, author, path, line, body, resolver: None, at };
                match pending(pull, me) {
                    Some(review) => review.remarks.push(remark),
                    None => pull.reviews.push(Review {
                        id: fresh,
                        author: me.into(),
                        state: ReviewState::Pending,
                        body: String::new(),
                        commit,
                        dismissed: false,
                        at,
                        remarks: vec![remark],
                    }),
                }
            });
        }
        if half.is_some() {
            return Err((500, String::new()));
        }
        self.publish(slug, number, me, input, commit)
    }

    /// Turns the pending review of the user into the final one, with all the comments that it holds.
    pub fn publish(
        &mut self,
        slug: &str,
        number: u32,
        me: &str,
        input: &ReviewInput,
        commit: String,
    ) -> Result<u64, Refused> {
        let fresh = self.next_id();
        let pull = self.pull_mut(slug, number).ok_or_else(not_found)?;
        if input.event.decides() && pull.closed {
            return Err((422, "can't submit review for a closed or merged PR".into()));
        }
        let mut id = fresh;
        match pending(pull, me) {
            Some(review) => {
                id = review.id;
                (review.state, review.body, review.commit) = (input.event, input.body.clone(), commit);
            }
            None => {
                pull.asked.retain(|a| a.login.as_deref() != Some(me));
                if input.event.decides() {
                    let mine = pull.reviews.iter_mut().filter(|r| r.author == me && r.state.decides());
                    mine.for_each(|r| r.dismissed = true);
                }
                pull.reviews.push(Review {
                    id,
                    author: me.into(),
                    state: input.event,
                    body: input.body.clone(),
                    commit,
                    dismissed: false,
                    at: 0,
                    remarks: Vec::new(),
                });
            }
        }
        if input.event.decides() {
            pull.asked.retain(|a| a.login.as_deref() != Some(me) && !a.members.iter().any(|m| m == me));
        }
        self.touch(slug, number, |pull, at| {
            if let Some(review) = pull.reviews.iter_mut().find(|r| r.id == id) {
                review.at = at;
            }
        });
        Ok(id)
    }

    pub fn delete_review(&mut self, slug: &str, number: u32, me: &str, id: u64) -> Result<(), Refused> {
        let pull = self.pull_mut(slug, number).ok_or_else(not_found)?;
        let index = pull.reviews.iter().position(|r| r.id == id).ok_or_else(not_found)?;
        if pull.reviews[index].author != me {
            return Err((403, String::new()));
        }
        pull.reviews.remove(index);
        Ok(())
    }

    pub fn open(
        &mut self,
        slug: &str,
        me: &str,
        title: &str,
        body: &str,
        branches: (&str, &str),
    ) -> Result<u32, Refused> {
        let (head, base) = branches;
        if head == base {
            let message = "Invalid PullRequest: There are no changes between the head and the base";
            return Err((422, message.into()));
        }
        let same = |p: &&Pull| p.spec.slug == slug && !p.closed && p.spec.head == head && p.spec.base == base;
        if let Some(old) = self.pulls.iter().find(same) {
            let message = format!(
                "pull request already exists for these targets [id: {}, issue_id: {}, head_branch: {head}, base_branch: {base}]",
                old.id, old.spec.number
            );
            return Err((409, message));
        }
        let number = self.pulls.iter().filter(|p| p.spec.slug == slug).map(|p| p.spec.number).max().unwrap_or(0) + 1;
        self.add_pull(PullSpec::new(slug, number, title, me).body(body).branches(head, base).age_minutes(0));
        Ok(number)
    }
}

fn pending<'a>(pull: &'a mut Pull, me: &str) -> Option<&'a mut Review> {
    pull.reviews.iter_mut().find(|r| r.author == me && r.state == ReviewState::Pending)
}

fn check(input: &ReviewInput, own: bool) -> Result<(), Refused> {
    let has_body = !input.body.trim().is_empty();
    let word = input.event.word();
    let refused = |message: String| Err((422, message));
    match input.event {
        ReviewState::Approved if own => refused("approve your own pull is not allowed".into()),
        ReviewState::RequestChanges if own => refused("reject your own pull is not allowed".into()),
        ReviewState::Comment if !has_body && input.remarks.is_empty() => {
            refused(format!("review event {word} requires a body or a comment"))
        }
        ReviewState::RequestChanges if !has_body => refused(format!("review event {word} requires a body")),
        _ => Ok(()),
    }
}

pub fn not_found() -> Refused {
    (404, "The target couldn't be found.".into())
}

pub fn sha(seed: &str) -> String {
    let mut out = String::new();
    for round in 0..3u64 {
        let hash =
            seed.bytes().fold(0xcbf2_9ce4_8422_2325 ^ round, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        out += &format!("{hash:016x}");
    }
    out.truncate(40);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let mut state = State::default();
        state.add_pull(PullSpec::new("team/app", 1, "A change", "heron").ask("wren"));
        state
    }

    fn input(event: ReviewState, body: &str, remarks: &[&str]) -> ReviewInput {
        let remarks = remarks.iter().map(|r| ("a.ts".to_string(), 3, r.to_string())).collect();
        ReviewInput { event, body: body.into(), commit: String::new(), remarks }
    }

    #[test]
    fn a_comment_on_a_line_keeps_the_request_of_review() {
        let mut state = state();
        state.review("team/app", 1, "wren", &input(ReviewState::Comment, "", &["why?"]), None).unwrap();
        assert!(state.pulls[0].waits_for("wren"));
        state.review("team/app", 1, "wren", &input(ReviewState::Comment, "done", &[]), None).unwrap();
        assert!(!state.pulls[0].waits_for("wren"));
    }

    #[test]
    fn a_half_finished_review_joins_the_next_one() {
        let mut state = state();
        let review = input(ReviewState::Comment, "", &["one", "two"]);
        assert_eq!(state.review("team/app", 1, "wren", &review, Some(1)).unwrap_err().0, 500);
        assert_eq!(state.pulls[0].reviews[0].state, ReviewState::Pending);
        state.review("team/app", 1, "wren", &review, None).unwrap();
        let texts: Vec<_> = state.pulls[0].reviews[0].remarks.iter().map(|r| r.body.as_str()).collect();
        assert_eq!(texts, ["one", "one", "two"]);
    }

    #[test]
    fn the_author_can_only_comment() {
        let mut state = state();
        for event in [ReviewState::Approved, ReviewState::RequestChanges] {
            assert_eq!(state.review("team/app", 1, "heron", &input(event, "x", &[]), None).unwrap_err().0, 422);
        }
        assert!(state.review("team/app", 1, "heron", &input(ReviewState::Comment, "x", &[]), None).is_ok());
    }

    #[test]
    fn an_approval_ends_the_request_of_the_team() {
        let mut state = State::default();
        state.add_pull(PullSpec::new("team/app", 1, "A change", "heron").ask_team(&["wren", "sorrel"]));
        assert!(state.pulls[0].waits_for("wren"));
        state.review("team/app", 1, "sorrel", &input(ReviewState::Approved, "", &[]), None).unwrap();
        assert!(!state.pulls[0].waits_for("wren"));
    }

    #[test]
    fn a_sha_has_40_characters_and_depends_on_the_seed() {
        assert_eq!(sha("a").len(), 40);
        assert_ne!(sha("a"), sha("b"));
    }
}
