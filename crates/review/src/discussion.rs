use crate::{
    Event, Forge, NewRemark, NewReview, PullAt, RemoteRemark, RemoteReview, RemoteState, forge::Result, limits,
};
use futures_util::{StreamExt, TryStreamExt, stream};
use protocol::{DiffSide, Remark, TalkPlace, Timestamp, Verdict};

/// What people wrote on a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discussion {
    pub talks: Vec<Talk>,
    /// The login of the user on the forge.
    pub me: String,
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

    /// The talks for a window, from the oldest first message.
    pub fn shown(self) -> Vec<protocol::Talk> {
        let me = self.me;
        let mut talks: Vec<_> = self.talks.into_iter().map(|talk| talk.shown(&me)).collect();
        talks.sort_by_key(|talk| talk.remarks.first().map(|remark| (remark.at, remark.id)));
        talks
    }
}

impl Talk {
    fn shown(self, me: &str) -> protocol::Talk {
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
            place: self.place.map(|(path, side, line)| TalkPlace { path, side, line }),
            remarks: self.messages.into_iter().map(remark).collect(),
            resolved: self.resolved,
            waits: self.waits,
        }
    }
}

/// How much of a pull request the app reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The lines where the user wrote. On a pull request of the user, everything.
    Own,
    /// Everything, for a page that shows the discussion.
    All,
}

/// Reads the remarks of a pull request. On a pull request of someone else, only the lines where the user started a
/// discussion count, so the other reviews are not read.
pub async fn discussion(forge: &dyn Forge, at: &PullAt, mine: bool) -> Result<Discussion> {
    let reviews = forge.reviews(at).await?;
    read(forge, at, mine, Reach::Own, reviews).await
}

/// [`discussion`], with the reviews of the pull request already read.
pub async fn discussion_with(
    forge: &dyn Forge,
    at: &PullAt,
    mine: bool,
    reviews: Vec<RemoteReview>,
) -> Result<Discussion> {
    read(forge, at, mine, Reach::Own, reviews).await
}

/// Everything that people wrote on a pull request. Only a talk that the user joined waits for an answer.
pub async fn everything(forge: &dyn Forge, at: &PullAt, mine: bool) -> Result<Discussion> {
    let reviews = forge.reviews(at).await?;
    read(forge, at, mine, Reach::All, reviews).await
}

/// Writes under a talk. On a line, the answer is a review with this one remark: Gitea shows all the remarks of a line
/// in one discussion.
#[tracing::instrument(skip_all, fields(number = at.number, line = place.is_some()))]
pub async fn answer(forge: &dyn Forge, at: &PullAt, place: Option<&TalkPlace>, body: &str, commit: &str) -> Result<()> {
    let Some(place) = place else { return forge.comment(at, body).await.map(drop) };
    let remark = NewRemark { path: place.path.clone(), side: place.side, line: place.line, body: body.into() };
    let review = NewReview { event: Event::Comment, body: String::new(), commit: commit.into(), remarks: vec![remark] };
    forge.submit(at, &review).await.map(drop)
}

#[tracing::instrument(skip_all, fields(number = at.number, reach = ?reach))]
async fn read(
    forge: &dyn Forge,
    at: &PullAt,
    mine: bool,
    reach: Reach,
    reviews: Vec<RemoteReview>,
) -> Result<Discussion> {
    let me = forge.me().await?;
    let all = mine || reach == Reach::All;
    let conversation = if all { forge.conversation(at).await? } else { Vec::new() };
    let wanted = |r: &&RemoteReview| {
        r.remarks > 0 && matches!(r.state, RemoteState::Published(_)) && (all || r.author.eq_ignore_ascii_case(&me))
    };
    // The list exists before the stream, because a closure that borrows makes the future not `Send`.
    let ids: Vec<u64> = reviews.iter().filter(wanted).map(|r| r.id).collect();
    let remarks: Vec<_> =
        stream::iter(ids).map(|id| forge.review_remarks(at, id)).buffered(limits::PARALLEL).try_collect().await?;
    let tops = if all { reviews } else { Vec::new() };
    Ok(arrange(&me, mine, tops, remarks, conversation))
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
    // Gitea shows the remarks of all the reviews on one line as one discussion.
    for remark in remarks.into_iter().flatten() {
        match talks.iter_mut().find(|t| t.place == remark.place) {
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
        talk.resolved = talk.messages.iter().any(|m| m.resolved);
        let joined = mine || talk.messages.iter().any(|m| is_me(&m.author));
        talk.waits = joined && !talk.resolved && talk.messages.last().is_some_and(|m| !is_me(&m.author));
    }

    let mut general: Vec<RemoteRemark> = conversation;
    general.extend(tops.into_iter().filter(|r| !r.dismissed && !r.body.trim().is_empty()).filter_map(|r| {
        let RemoteState::Published(event) = r.state else { return None };
        Some(RemoteRemark {
            id: r.id,
            author: r.author,
            body: r.body,
            at: r.at,
            url: r.url,
            resolved: false,
            place: None,
            verdict: Some(event),
        })
    }));
    general.sort_by_key(|m| (m.at, m.id));
    let answered = general.iter().filter(|m| is_me(&m.author)).map(|m| m.at).max().unwrap_or(Timestamp(i64::MIN));
    talks.extend(general.into_iter().map(|message| {
        let waits = mine && !is_me(&message.author) && message.at > answered;
        Talk { place: None, messages: vec![message], resolved: false, waits }
    }));
    Discussion { talks, me: me.to_string() }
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
            url: String::new(),
            resolved: false,
            place: line.map(|l| ("a.ts".into(), DiffSide::New, l)),
            verdict: None,
        }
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
        let first = RemoteRemark { resolved: true, ..remark(1, "heron", 1, Some(4)) };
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
        let talks = found.shown();
        let waits: Vec<_> = talks.iter().map(|t| (t.remarks[0].id, t.waits)).collect();
        assert_eq!(waits, [(1, false), (2, true), (4, false), (7, false)]);
        assert_eq!(talks[3].remarks[0].verdict, Some(Verdict::Comment));
        assert_eq!(talks[1].place, Some(TalkPlace { path: "a.ts".into(), side: DiffSide::New, line: 9 }));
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
    fn a_review_without_text_or_dismissed_does_not_wait() {
        let dismissed = RemoteReview { dismissed: true, ..review(8, "sorrel", 6, "No") };
        let found = arrange("wren", true, vec![review(7, "sorrel", 2, " "), dismissed], Vec::new(), Vec::new());
        assert!(found.talks.is_empty());
    }
}
