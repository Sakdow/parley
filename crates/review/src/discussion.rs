use crate::{
    Event, Forge, ForgeError, NewRemark, NewReview, PullAt, RemoteRemark, RemoteReview, RemoteState, forge::Result,
    limits,
};
use futures_util::{StreamExt, stream};
use protocol::{DiffSide, Remark, TalkPlace, Timestamp, Verdict};
use std::future::Future;
use tokio::time::Instant;

/// What people wrote on a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discussion {
    pub talks: Vec<Talk>,
    /// The login of the user on the forge.
    pub me: String,
    /// Each part that did not come, and why.
    pub unread: Vec<(String, String)>,
    /// What the user wrote in a review of the forge and did not publish. Only the user sees it.
    pub unsent: Vec<Talk>,
}

/// The messages on one line of code, or one message outside the code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Talk {
    /// `None` outside the code.
    pub place: Option<(String, DiffSide, u32)>,
    pub messages: Vec<RemoteRemark>,
    pub resolved: bool,
    /// Someone else wrote last, and the user did not answer.
    pub waits: bool,
}

impl Discussion {
    /// The value of `Pull::remarks`.
    pub fn waiting(&self) -> u32 {
        self.talks.iter().filter(|t| t.waits).count() as u32
    }

    /// The talks for a window, from the oldest first message. `head` is the last commit of the pull request.
    pub fn shown(self, head: &str) -> Vec<protocol::Talk> {
        let me = self.me;
        let is_shown = |talk: &Talk| talk.messages.iter().any(|message| !message.dismissed);
        let mut talks: Vec<_> = self.talks.into_iter().filter(is_shown).map(|talk| talk.shown(&me, head)).collect();
        talks.sort_by_key(|talk| talk.remarks.first().map(|remark| (remark.at, remark.id)));
        talks
    }
}

impl Talk {
    /// The commit that the people read, when none of them wrote on the last one.
    pub fn old_commit(&self, head: &str) -> Option<&str> {
        let is_old = |message: &RemoteRemark| !message.seen_on.is_empty() && message.seen_on != head;
        let is_known = !head.is_empty() && self.messages.iter().all(is_old);
        self.messages.first().filter(|_| is_known).map(|message| message.seen_on.as_str())
    }

    fn shown(self, me: &str, head: &str) -> protocol::Talk {
        let commit = self.old_commit(head).map(String::from);
        let remark = |m: RemoteRemark| Remark {
            id: m.id,
            mine: m.author.eq_ignore_ascii_case(me),
            author: m.author,
            body: m.body,
            at: m.at,
            url: m.url,
            verdict: m.verdict.map(Verdict::from),
        };
        protocol::Talk {
            place: self.place.map(|(path, side, line)| TalkPlace { path, side, line, commit }),
            remarks: self.messages.into_iter().map(remark).collect(),
            resolved: self.resolved,
            waits: self.waits,
        }
    }
}

/// How much of a pull request the app reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The lines where the user wrote, with the answers. On a pull request of the user, everything.
    Own,
    /// Everything, for a page that shows the discussion.
    All,
}

/// Reads the remarks of a pull request. On a pull request of someone else, only the lines where the user wrote count, so
/// the reviews before the first one of the user are not read.
pub async fn discussion(forge: &dyn Forge, at: &PullAt, mine: bool) -> Result<Discussion> {
    read(forge, at, mine, Reach::Own, None).await
}

/// [`discussion`], with the reviews of the pull request already read.
pub async fn discussion_with(
    forge: &dyn Forge,
    at: &PullAt,
    mine: bool,
    reviews: Vec<RemoteReview>,
) -> Result<Discussion> {
    read(forge, at, mine, Reach::Own, Some(reviews)).await
}

/// Everything that people wrote on a pull request. Only a talk that the user joined waits for an answer.
pub async fn everything(forge: &dyn Forge, at: &PullAt, mine: bool) -> Result<Discussion> {
    read(forge, at, mine, Reach::All, None).await
}

/// Writes under a talk. On a line, the answer is a review with this one remark: Gitea shows all the remarks of a line
/// in one discussion. `commit` is the last one, and an answer to an older discussion takes the commit of this
/// discussion.
#[tracing::instrument(skip_all, fields(number = at.number, line = place.is_some()))]
pub async fn answer(forge: &dyn Forge, at: &PullAt, place: Option<&TalkPlace>, body: &str, commit: &str) -> Result<()> {
    let Some(place) = place else { return forge.comment(at, body).await.map(drop) };
    let remark = NewRemark { path: place.path.clone(), side: place.side, line: place.line, body: body.into() };
    let commit = place.commit.clone().unwrap_or_else(|| commit.into());
    let review = NewReview { event: Event::Comment, body: String::new(), commit, remarks: vec![remark] };
    forge.submit(at, &review).await.map(drop)
}

#[tracing::instrument(skip_all, fields(number = at.number, reach = ?reach))]
async fn read(
    forge: &dyn Forge,
    at: &PullAt,
    mine: bool,
    reach: Reach,
    reviews: Option<Vec<RemoteReview>>,
) -> Result<Discussion> {
    let end = Instant::now() + limits::DISCUSSION;
    let me = forge.me().await?;
    let all = mine || reach == Reach::All;
    let (reviews, conversation) = tokio::join!(
        async {
            match reviews {
                Some(reviews) => Ok(reviews),
                None => before(end, forge.reviews(at)).await,
            }
        },
        async { if all { before(end, forge.conversation(at)).await } else { Ok(Vec::new()) } },
    );
    let mut unread = Vec::new();
    let mut miss = |part: String, error: &ForgeError| unread.push((part, error.to_string()));
    let (reviews, conversation) = match (reviews, conversation) {
        (Err(error), Ok(_)) if !all => return Err(error),
        (Err(error), Err(_)) => return Err(error),
        (Err(error), Ok(said)) => {
            miss("The reviews and the remarks on the code".into(), &error);
            (Vec::new(), said)
        }
        (Ok(reviews), Err(error)) => {
            miss("The messages of the conversation".into(), &error);
            (reviews, Vec::new())
        }
        (Ok(reviews), Ok(said)) => (reviews, said),
    };
    let is_mine = |r: &&RemoteReview| r.author.eq_ignore_ascii_case(&me) && r.remarks > 0;
    // The answer to a line can be a review of its own, as the ones that this app writes.
    let first = reviews.iter().filter(is_mine).map(|r| r.at).min();
    let is_unsent = |r: &RemoteReview| r.state == RemoteState::Pending && r.author.eq_ignore_ascii_case(&me);
    let wanted = |r: &&RemoteReview| {
        let is_near = || is_mine(r) || first.is_some_and(|first| r.at >= first);
        let is_published = matches!(r.state, RemoteState::Published(_)) && (all || is_near());
        r.remarks > 0 && (is_published || reach == Reach::All && is_unsent(r))
    };
    // The list exists before the stream, because a closure that borrows makes the future not `Send`.
    let wanted: Vec<_> =
        reviews.iter().filter(wanted).map(|r| (r.id, r.author.clone(), r.at, r.commit.clone())).collect();
    let reads: Vec<_> = stream::iter(wanted)
        .map(|(id, author, date, commit)| async move {
            (before(end, forge.review_remarks(at, id)).await, id, author, date, commit)
        })
        .buffered(limits::PARALLEL)
        .collect()
        .await;
    let (mut remarks, mut unsent) = (Vec::new(), Vec::new());
    let alone = |message: RemoteRemark| {
        let place = message.place.clone();
        Talk { place, messages: vec![message], resolved: false, waits: false }
    };
    if reach == Reach::All {
        let texts = reviews.iter().filter(|r| is_unsent(r) && !r.body.trim().is_empty());
        unsent.extend(texts.map(|r| alone(text_of(r.clone(), None))));
    }
    let drafts: Vec<u64> = reviews.iter().filter(|r| is_unsent(r)).map(|r| r.id).collect();
    for (read, id, author, date, commit) in reads {
        match read {
            Ok(read) => {
                let read = read.into_iter().map(|one| RemoteRemark { seen_on: commit.clone(), ..one });
                if drafts.contains(&id) { unsent.extend(read.map(alone)) } else { remarks.push(read.collect()) }
            }
            Err(error) => {
                let author = prompts::name(&author);
                miss(format!("The remarks on the code of the review of {author}, {}", date.utc()), &error);
            }
        }
    }
    let tops = if all { reviews } else { Vec::new() };
    let mut found = arrange(&me, mine, tops, remarks, conversation);
    if !all {
        found.talks.retain(|talk| talk.messages.iter().any(|message| message.author.eq_ignore_ascii_case(&me)));
    }
    Ok(Discussion { unread, unsent, ..found })
}

async fn before<T>(end: Instant, read: impl Future<Output = Result<T>>) -> Result<T> {
    let late = |_| ForgeError::Offline("the other parts took all the time".into());
    tokio::time::timeout_at(end, read).await.map_err(late)?
}

/// The code of the line that a remark is about.
pub(crate) fn code(remark: &RemoteRemark) -> Option<&str> {
    let last = remark.hunk.lines().rfind(|line| !line.starts_with('\\'))?;
    if last.starts_with("@@") { None } else { last.get(1..).or(Some("")) }
}

/// Two remarks on the same line of the same code. A line number alone means nothing after a new commit. The people read
/// the same commit, or no commit changed the line between the two.
fn is_one_talk(one: &RemoteRemark, other: &RemoteRemark) -> bool {
    one.place == other.place
        && (one.seen_on == other.seen_on || (one.commit == other.commit && code(one) == code(other)))
}

/// `tops` are the reviews whose text counts as a message of the conversation.
fn arrange(
    me: &str,
    mine: bool,
    tops: Vec<RemoteReview>,
    remarks: Vec<Vec<RemoteRemark>>,
    conversation: Vec<RemoteRemark>,
) -> Discussion {
    let is_me = |author: &str| author.eq_ignore_ascii_case(me);
    let mut talks: Vec<Talk> = Vec::new();
    for remark in remarks.into_iter().flatten() {
        match talks.iter_mut().find(|talk| talk.messages.iter().any(|known| is_one_talk(known, &remark))) {
            Some(talk) => talk.messages.push(remark),
            None => {
                let place = remark.place.clone();
                talks.push(Talk { place, messages: vec![remark], resolved: false, waits: false });
            }
        }
    }
    for talk in &mut talks {
        talk.messages.sort_by_key(|m| (m.at, m.id));
        // Gitea puts the mark on one comment of the line only.
        talk.resolved = talk.messages.iter().any(|m| m.resolved_by.is_some());
        let joined = mine || talk.messages.iter().any(|m| is_me(&m.author));
        talk.waits = joined && !talk.resolved && talk.messages.last().is_some_and(|m| !is_me(&m.author));
    }

    let mut general: Vec<RemoteRemark> = conversation;
    general.extend(tops.into_iter().filter(|r| !r.body.trim().is_empty()).filter_map(|r| {
        let RemoteState::Published(event) = r.state else { return None };
        Some(text_of(r, Some(event)))
    }));
    general.sort_by_key(|m| (m.at, m.id));
    let answered = general.iter().filter(|m| is_me(&m.author)).map(|m| m.at).max().unwrap_or(Timestamp(i64::MIN));
    talks.extend(general.into_iter().map(|message| {
        let waits = mine && !message.dismissed && !is_me(&message.author) && message.at > answered;
        Talk { place: None, messages: vec![message], resolved: false, waits }
    }));
    Discussion { talks, me: me.to_string(), ..Discussion::default() }
}

/// The text of a review, as a message of the conversation.
fn text_of(review: RemoteReview, verdict: Option<Event>) -> RemoteRemark {
    RemoteRemark {
        id: review.id,
        author: review.author,
        body: review.body,
        at: review.at,
        url: review.url,
        verdict,
        dismissed: review.dismissed,
        files: review.files,
        ..RemoteRemark::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Event;

    fn remark(id: u64, author: &str, at: i64, line: Option<u32>) -> RemoteRemark {
        RemoteRemark {
            id,
            author: author.into(),
            body: "text".into(),
            at: Timestamp(at),
            place: line.map(|l| ("a.ts".into(), DiffSide::New, l)),
            ..RemoteRemark::default()
        }
    }

    /// A remark of a reader of the commit `seen_on`, on a line that `commit` wrote.
    fn read(id: u64, seen_on: &str, commit: &str, code: &str) -> RemoteRemark {
        let hunk = format!("@@ -1,2 +1,2 @@\n let a;\n+{code}");
        RemoteRemark { seen_on: seen_on.into(), commit: commit.into(), hunk, ..remark(id, "heron", id as i64, Some(4)) }
    }

    fn review(id: u64, author: &str, at: i64, body: &str) -> RemoteReview {
        RemoteReview {
            id,
            author: author.into(),
            state: RemoteState::Published(Event::Comment),
            body: body.into(),
            commit: String::new(),
            dismissed: false,
            remarks: 0,
            at: Timestamp(at),
            url: String::new(),
            files: Vec::new(),
        }
    }

    #[test]
    fn a_line_waits_until_the_user_answers() {
        let lines = vec![remark(1, "heron", 1, Some(4)), remark(2, "wren", 2, Some(4)), remark(3, "heron", 1, Some(9))];
        let found = arrange("wren", true, Vec::new(), vec![lines], Vec::new());
        let waits: Vec<_> = found.talks.iter().map(|t| (t.messages.len(), t.waits)).collect();
        assert_eq!(waits, [(2, false), (1, true)]);
        assert_eq!(found.waiting(), 1);
    }

    #[test]
    fn one_resolved_comment_closes_its_line() {
        let first = RemoteRemark { resolved_by: Some("heron".into()), ..remark(1, "heron", 1, Some(4)) };
        let found = arrange("wren", true, Vec::new(), vec![vec![first, remark(2, "heron", 2, Some(4))]], Vec::new());
        assert!(found.talks[0].resolved);
        assert_eq!(found.waiting(), 0);
    }

    #[test]
    fn two_reviews_on_one_line_are_one_discussion() {
        let reviews = vec![vec![remark(1, "heron", 1, Some(4))], vec![remark(2, "sorrel", 2, Some(4))]];
        let found = arrange("wren", true, Vec::new(), reviews, Vec::new());
        assert_eq!((found.talks.len(), found.waiting()), (1, 1));
    }

    #[test]
    fn on_a_pull_request_of_someone_else_only_a_joined_talk_waits() {
        let reviews = vec![
            vec![remark(1, "heron", 1, Some(4))],
            vec![remark(2, "wren", 2, Some(9)), remark(3, "heron", 3, Some(9))],
        ];
        let said = vec![remark(4, "heron", 4, None)];
        let found = arrange("wren", false, vec![review(7, "sorrel", 5, "Fine")], reviews, said);
        let talks = found.shown("head");
        let waits: Vec<_> = talks.iter().map(|t| (t.remarks[0].id, t.waits)).collect();
        assert_eq!(waits, [(1, false), (2, true), (4, false), (7, false)]);
        assert_eq!(talks[3].remarks[0].verdict, Some(Verdict::Comment));
        assert_eq!(talks[1].place, Some(TalkPlace { path: "a.ts".into(), side: DiffSide::New, line: 9, commit: None }));
        let mine: Vec<_> = talks[1].remarks.iter().map(|remark| remark.mine).collect();
        assert_eq!(mine, [true, false], "the login of the user marks its remarks");
    }

    #[test]
    fn a_general_message_of_the_user_answers_the_ones_before_it() {
        let said = vec![remark(1, "heron", 1, None), remark(2, "wren", 3, None), remark(3, "heron", 5, None)];
        let reviews = vec![review(7, "sorrel", 2, "Looks good"), review(8, "sorrel", 6, "One more thing")];
        let found = arrange("wren", true, reviews, Vec::new(), said);
        let waiting: Vec<_> = found.talks.iter().filter(|t| t.waits).map(|t| t.messages[0].id).collect();
        assert_eq!(waiting, [3, 8]);
    }

    #[test]
    fn a_dismissed_review_keeps_its_text_and_never_waits() {
        let dismissed = RemoteReview { dismissed: true, ..review(8, "sorrel", 6, "No") };
        let found = arrange("wren", true, vec![review(7, "sorrel", 2, " "), dismissed], Vec::new(), Vec::new());
        assert_eq!((found.talks.len(), found.waiting()), (1, 0));
        assert!(found.talks[0].messages[0].dismissed);
        assert!(found.shown("head").is_empty(), "the window does not show it");
    }

    #[test]
    fn a_resolved_remark_of_an_old_commit_does_not_close_a_new_one_on_the_same_line() {
        let old = RemoteRemark { resolved_by: Some("heron".into()), ..read(1, "c1", "b1", "total = 1") };
        let new = read(2, "c2", "b2", "total = 2");
        let found = arrange("wren", true, Vec::new(), vec![vec![old], vec![new]], Vec::new());
        let talks: Vec<_> = found.talks.iter().map(|talk| (talk.resolved, talk.waits)).collect();
        assert_eq!(talks, [(true, false), (false, true)]);
        assert_eq!((found.talks[0].old_commit("c2"), found.talks[1].old_commit("c2")), (Some("c1"), None));
        let places: Vec<_> = found.shown("c2").into_iter().map(|talk| talk.place.unwrap().commit).collect();
        assert_eq!(places, [Some("c1".into()), None]);
    }

    #[test]
    fn a_line_that_no_commit_changed_keeps_one_discussion() {
        let reviews = vec![vec![read(1, "c1", "b1", "total = 1")], vec![read(2, "c2", "b1", "total = 1")]];
        let found = arrange("wren", true, Vec::new(), reviews, Vec::new());
        assert_eq!(
            (found.talks.len(), found.talks[0].old_commit("c2")),
            (1, None),
            "the last remark is on this commit"
        );
        // The same commit wrote both lines, and the first one moved away.
        let moved = vec![vec![read(1, "c1", "b1", "total = 1")], vec![read(2, "c2", "b1", "tax = 1")]];
        assert_eq!(arrange("wren", true, Vec::new(), moved, Vec::new()).talks.len(), 2);
        let answer = RemoteRemark { hunk: String::new(), commit: "b9".into(), ..read(2, "c1", "", "") };
        let answered = arrange("wren", true, Vec::new(), vec![vec![read(1, "c1", "b1", "x"), answer]], Vec::new());
        assert_eq!(answered.talks.len(), 1, "an answer on the same commit stays in the discussion");
    }

    #[test]
    fn the_code_of_a_remark_is_the_last_line_of_its_hunk() {
        let of = |hunk: &str| code(&RemoteRemark { hunk: hunk.into(), ..RemoteRemark::default() }).map(String::from);
        assert_eq!(of("@@ -1 +1 @@\n-a\n+  b\n\\ No newline at end of file\n"), Some("  b".into()));
        assert_eq!((of(""), of("@@ -1 +1 @@")), (None, None));
    }
}
