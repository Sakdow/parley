//! Sends the messages of a review one time only.
//!
//! Gitea does not write a review in one transaction. It saves the comments in a pending review, then publishes it. A
//! send that stops in the middle leaves this pending review, and the next one would publish the same comments again.

use crate::{Forge, ForgeError, NewRemark, NewReview, PullAt, RemoteRemark, RemoteReview, RemoteState, forge, message};
use protocol::{DiffSide, MessageId, MessageState, Pull, PullState, ReviewMessage, ReviewSettings, Timestamp, Verdict};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// One review, ready to send. The engine stores it before the send, so a retry after a crash sends the same thing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payload {
    pub at: PullAt,
    pub review: NewReview,
    /// The message of each remark, in the same order.
    pub messages: Vec<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("The forge does not let you approve or refuse your own pull request. Send a comment.")]
    OwnPull,
    #[error("This pull request is closed. Send a comment.")]
    NotOpen,
    #[error("A request for changes needs a general message. Write one.")]
    NoGeneral,
    #[error("There is nothing to send. Add a message or write a general message.")]
    Nothing,
    #[error("The message {0} is empty. Write a text or discard it.")]
    Empty(MessageId),
    #[error("The message {0} cannot leave in its current state. Remove it from the send.")]
    NotReady(MessageId),
}

/// The messages that leave with "send all". A message that is not related to an objective stays until the user adds it.
pub fn ready(messages: &[ReviewMessage]) -> Vec<&ReviewMessage> {
    let waits = |m: &&ReviewMessage| matches!(m.state, MessageState::Draft | MessageState::Failed { .. });
    messages.iter().filter(waits).filter(|m| !m.aside).collect()
}

/// Checks the rules of the forge and writes the review. One message alone leaves with [`Verdict::Comment`] and an empty
/// `general`.
pub fn plan<'a>(
    pull: &Pull,
    messages: impl IntoIterator<Item = &'a ReviewMessage>,
    verdict: Verdict,
    general: &str,
    settings: &ReviewSettings,
) -> Result<Payload, PlanError> {
    let (mut remarks, mut ids) = (Vec::new(), Vec::new());
    for message in messages {
        let sendable = matches!(
            message.state,
            MessageState::Draft | MessageState::Held { .. } | MessageState::Sending | MessageState::Failed { .. }
        );
        if !sendable || message.pull != pull.id {
            return Err(PlanError::NotReady(message.id.clone()));
        }
        let body = message::format(message, settings);
        if body.is_empty() {
            return Err(PlanError::Empty(message.id.clone()));
        }
        let anchor = &message.anchor;
        remarks.push(NewRemark { path: anchor.path.clone(), side: anchor.side, line: anchor.line, body });
        ids.push(message.id.clone());
    }

    let body = general.trim().to_string();
    let judges = verdict != Verdict::Comment;
    match verdict {
        _ if judges && pull.mine => return Err(PlanError::OwnPull),
        _ if judges && pull.state != PullState::Open => return Err(PlanError::NotOpen),
        Verdict::RequestChanges if body.is_empty() => return Err(PlanError::NoGeneral),
        Verdict::Comment if body.is_empty() && remarks.is_empty() => return Err(PlanError::Nothing),
        _ => {}
    }
    let review = NewReview { event: verdict.into(), body, commit: pull.head.sha.clone(), remarks };
    Ok(Payload { at: pull.into(), review, messages: ids })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    First,
    /// The engine stopped during the send, or the send before this one failed. The review can be on the forge already.
    Again,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    /// The id that [`Forge::delete_review`] needs.
    pub review: u64,
    pub url: String,
    pub at: Timestamp,
    /// The id of the comment of each message. `None` if the forge published the message but did not give its id.
    pub remarks: Vec<(MessageId, Option<u64>)>,
    /// The review was on the forge before this call, or the forge did not confirm it.
    pub recovered: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    /// The forge has nothing of this review. The messages are drafts again.
    #[error("{0}")]
    NotSent(ForgeError),
    /// The forge did not confirm the review and the app does not find it. Send it with [`Attempt::Again`].
    #[error("The forge did not confirm the review ({0}). Nothing shows on the pull request. Try again in a minute.")]
    Unsure(String),
    /// The user started a review on the site of the forge. The next review would publish it.
    #[error("You have an unfinished review on the forge. Publish it or delete it there, then send again. {url}")]
    Unfinished { url: String },
}

/// The pauses between two looks at the forge when an answer is missing.
#[derive(Debug, Clone, Copy)]
pub struct Pace(pub [Duration; 5]);

impl Default for Pace {
    fn default() -> Self {
        Self([500, 1000, 2000, 4000, 8000].map(Duration::from_millis))
    }
}

pub async fn submit(forge: &dyn Forge, payload: &Payload, attempt: Attempt) -> Result<Receipt, SendError> {
    submit_with(forge, payload, attempt, Pace::default()).await
}

#[tracing::instrument(skip_all, fields(number = payload.at.number, remarks = payload.messages.len(), ?attempt))]
pub async fn submit_with(
    forge: &dyn Forge,
    payload: &Payload,
    attempt: Attempt,
    pace: Pace,
) -> Result<Receipt, SendError> {
    let mut sender = Sender { forge, payload, me: forge.me().await.map_err(SendError::NotSent)?, before: Vec::new() };
    let reviews = sender.reviews().await.map_err(SendError::NotSent)?;
    if attempt == Attempt::First {
        sender.before = published(&reviews);
    } else if let Some(receipt) = sender.twin(&reviews).await.map_err(SendError::NotSent)? {
        return Ok(receipt);
    }
    if let Some(receipt) = sender.clear_pending(reviews, pace).await? {
        return Ok(receipt);
    }

    match forge.submit(&payload.at, &payload.review).await {
        Ok(review) => Ok(sender.receipt(&review, false).await),
        Err(ForgeError::Unsure(reason)) => sender.look_for(pace, reason).await,
        Err(error) => {
            if let ForgeError::Broken(_) = error {
                let reviews = sender.reviews().await.unwrap_or_default();
                if let Ok(Some(receipt)) = sender.twin(&reviews).await {
                    return Ok(receipt);
                }
            }
            sender.drop_leftover().await;
            Err(SendError::NotSent(error))
        }
    }
}

/// Deletes the review that holds this comment, with all its messages. Returns the ids of the comments that are gone, or
/// nothing if the comment is not on the forge.
#[tracing::instrument(skip_all, fields(number = at.number))]
pub async fn take_back(forge: &dyn Forge, at: &PullAt, remark: u64) -> forge::Result<Vec<u64>> {
    let me = forge.me().await?;
    let reviews = forge.reviews(at).await?;
    for review in reviews.iter().rev().filter(|r| r.remarks > 0 && is(&r.author, &me)) {
        let remarks = forge.review_remarks(at, review.id).await?;
        if remarks.iter().any(|r| r.id == remark) {
            forge.delete_review(at, review.id).await?;
            return Ok(remarks.into_iter().filter(|r| is(&r.author, &me)).map(|r| r.id).collect());
        }
    }
    Ok(Vec::new())
}

struct Sender<'a> {
    forge: &'a dyn Forge,
    payload: &'a Payload,
    me: String,
    /// The reviews that cannot be the answer to this send.
    before: Vec<u64>,
}

impl Sender<'_> {
    async fn reviews(&self) -> forge::Result<Vec<RemoteReview>> {
        let mut reviews = self.forge.reviews(&self.payload.at).await?;
        reviews.retain(|r| is(&r.author, &self.me));
        Ok(reviews)
    }

    async fn remarks(&self, review: &RemoteReview) -> forge::Result<Vec<RemoteRemark>> {
        if review.remarks == 0 { Ok(Vec::new()) } else { self.forge.review_remarks(&self.payload.at, review.id).await }
    }

    /// The published review with the same content.
    async fn twin(&self, reviews: &[RemoteReview]) -> forge::Result<Option<Receipt>> {
        let wanted = &self.payload.review;
        let can_be = |r: &&RemoteReview| {
            r.state == RemoteState::Published(wanted.event)
                && !r.dismissed
                && !self.before.contains(&r.id)
                && r.remarks as usize >= wanted.remarks.len()
                && clean(&r.body) == clean(&wanted.body)
                // Without a remark, two approvals differ only by their commit.
                && (!wanted.remarks.is_empty() || r.commit == wanted.commit)
        };
        for review in reviews.iter().rev().filter(can_be) {
            let remarks = self.remarks(review).await?;
            let ids = pair(&wanted.remarks, &remarks);
            if ids.iter().all(Option::is_some) {
                return Ok(Some(self.receipt_of(review, ids, true)));
            }
        }
        Ok(None)
    }

    /// Removes what a send that stopped left behind. It waits first, because the forge can still be at work.
    async fn clear_pending(&self, mut reviews: Vec<RemoteReview>, pace: Pace) -> Result<Option<Receipt>, SendError> {
        let mut last = None;
        for pause in pace.0 {
            let Some(pending) = reviews.iter().find(|r| r.state == RemoteState::Pending && r.remarks > 0) else {
                return Ok(None);
            };
            let remarks = self.remarks(pending).await.map_err(SendError::NotSent)?;
            if !self.ours(&remarks) {
                return Err(SendError::Unfinished { url: pending.url.clone() });
            }
            if last == Some((pending.id, pending.remarks)) {
                self.forge.delete_review(&self.payload.at, pending.id).await.map_err(SendError::NotSent)?;
                tracing::info!("removed an unfinished review");
                return Ok(None);
            }
            last = Some((pending.id, pending.remarks));
            tokio::time::sleep(pause).await;
            reviews = self.reviews().await.map_err(SendError::NotSent)?;
            if let Some(receipt) = self.twin(&reviews).await.map_err(SendError::NotSent)? {
                return Ok(Some(receipt));
            }
        }
        Err(SendError::Unsure("it still works on the review before this one".into()))
    }

    async fn look_for(&self, pace: Pace, reason: String) -> Result<Receipt, SendError> {
        for pause in pace.0 {
            tokio::time::sleep(pause).await;
            let Ok(reviews) = self.reviews().await else { continue };
            if let Ok(Some(receipt)) = self.twin(&reviews).await {
                return Ok(receipt);
            }
        }
        Err(SendError::Unsure(reason))
    }

    /// After a clear refusal the forge does not work on the review, so there is nothing to wait for.
    async fn drop_leftover(&self) {
        let Ok(reviews) = self.reviews().await else { return };
        for review in reviews.iter().filter(|r| r.state == RemoteState::Pending && r.remarks > 0) {
            let ours = self.remarks(review).await.is_ok_and(|remarks| self.ours(&remarks));
            if ours && let Err(error) = self.forge.delete_review(&self.payload.at, review.id).await {
                tracing::warn!(%error, "an unfinished review stays on the forge");
            }
        }
    }

    fn ours(&self, remarks: &[RemoteRemark]) -> bool {
        let wanted = &self.payload.review.remarks;
        remarks.iter().all(|r| wanted.iter().any(|w| is_same(w, r)))
    }

    async fn receipt(&self, review: &RemoteReview, recovered: bool) -> Receipt {
        let wanted = &self.payload.review.remarks;
        let ids = match wanted.is_empty() {
            true => Vec::new(),
            false => match self.forge.review_remarks(&self.payload.at, review.id).await {
                Ok(remarks) => pair(wanted, &remarks),
                Err(error) => {
                    tracing::warn!(%error, "the review is sent without the ids of its comments");
                    vec![None; wanted.len()]
                }
            },
        };
        self.receipt_of(review, ids, recovered)
    }

    fn receipt_of(&self, review: &RemoteReview, ids: Vec<Option<u64>>, recovered: bool) -> Receipt {
        let at = if review.at.0 > 0 { review.at } else { Timestamp::now() };
        let remarks = self.payload.messages.iter().cloned().zip(ids).collect();
        Receipt { review: review.id, url: review.url.clone(), at, remarks, recovered }
    }
}

fn published(reviews: &[RemoteReview]) -> Vec<u64> {
    reviews.iter().filter(|r| matches!(r.state, RemoteState::Published(_))).map(|r| r.id).collect()
}

/// Gives each remark its comment on the forge. Two equal remarks get two different comments.
fn pair(wanted: &[NewRemark], remote: &[RemoteRemark]) -> Vec<Option<u64>> {
    let mut left: Vec<&RemoteRemark> = remote.iter().collect();
    left.sort_by_key(|r| r.id);
    let find = |w: &NewRemark| left.iter().position(|r| is_same(w, r)).map(|i| left.remove(i).id);
    wanted.iter().map(find).collect()
}

fn is_same(wanted: &NewRemark, remote: &RemoteRemark) -> bool {
    let place: Option<(&str, DiffSide, u32)> = remote.place.as_ref().map(|(p, s, l)| (p.as_str(), *s, *l));
    place == Some((&wanted.path, wanted.side, wanted.line)) && clean(&wanted.body) == clean(&remote.body)
}

fn clean(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_string()
}

fn is(author: &str, me: &str) -> bool {
    author.eq_ignore_ascii_case(me)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, message::tests::message};
    use protocol::{MessageKind, fixtures};

    fn note(id: &str) -> ReviewMessage {
        message(id, MessageKind::Question, "", "Why?")
    }

    fn planned(pull: &Pull, messages: &[ReviewMessage], verdict: Verdict, general: &str) -> Result<Payload, PlanError> {
        plan(pull, messages, verdict, general, &ReviewSettings::default())
    }

    #[test]
    fn the_payload_holds_the_messages_the_verdict_and_the_commit() {
        let pull = fixtures::pull("pr_1");
        let mut old = note("m2");
        old.anchor.side = DiffSide::Old;
        let payload = planned(&pull, &[note("m1"), old], Verdict::RequestChanges, " Two points. ").unwrap();
        assert_eq!(payload.at, PullAt::new("team/repo", 7));
        assert_eq!((payload.review.event, payload.review.body.as_str()), (Event::RequestChanges, "Two points."));
        assert_eq!(payload.review.commit, pull.head.sha);
        assert_eq!(payload.messages, ["m1".into(), "m2".into()]);
        assert_eq!(payload.review.remarks[0].body, "question: Why?");
        assert_eq!(payload.review.remarks[1].side, DiffSide::Old);
    }

    #[test]
    fn the_author_can_only_comment() {
        let own = Pull { mine: true, ..fixtures::pull("pr_1") };
        assert_eq!(planned(&own, &[note("m")], Verdict::Approve, "Good"), Err(PlanError::OwnPull));
        assert_eq!(planned(&own, &[note("m")], Verdict::RequestChanges, "No"), Err(PlanError::OwnPull));
        assert!(planned(&own, &[note("m")], Verdict::Comment, "").is_ok());
    }

    #[test]
    fn each_verdict_has_its_minimum() {
        let pull = fixtures::pull("pr_1");
        assert_eq!(planned(&pull, &[], Verdict::Comment, "  "), Err(PlanError::Nothing));
        assert_eq!(planned(&pull, &[note("m")], Verdict::RequestChanges, ""), Err(PlanError::NoGeneral));
        assert!(planned(&pull, &[], Verdict::Approve, "").is_ok());
        let merged = Pull { state: PullState::Merged, ..pull };
        assert_eq!(planned(&merged, &[], Verdict::Approve, ""), Err(PlanError::NotOpen));
        assert!(planned(&merged, &[note("m")], Verdict::Comment, "").is_ok());
    }

    #[test]
    fn a_message_that_cannot_leave_stops_the_send() {
        let pull = fixtures::pull("pr_1");
        let with = |state| ReviewMessage { state, ..note("m") };
        for state in [MessageState::Lost, MessageState::Discarded, MessageState::Sent { at: Timestamp(0), remote: 3 }] {
            assert_eq!(planned(&pull, &[with(state)], Verdict::Comment, ""), Err(PlanError::NotReady("m".into())));
        }
        for state in [MessageState::Sending, MessageState::Held { at: Timestamp(0) }] {
            assert!(planned(&pull, &[with(state)], Verdict::Comment, "").is_ok());
        }
        let other = ReviewMessage { pull: "pr_2".into(), ..note("m") };
        assert_eq!(planned(&pull, &[other], Verdict::Comment, ""), Err(PlanError::NotReady("m".into())));
        let empty = ReviewMessage { text: "  ".into(), ..note("m") };
        assert_eq!(planned(&pull, &[empty], Verdict::Comment, ""), Err(PlanError::Empty("m".into())));
    }

    #[test]
    fn a_remark_out_of_the_objective_waits_for_the_user() {
        let aside = ReviewMessage { aside: true, ..note("m1") };
        let lost = ReviewMessage { state: MessageState::Lost, ..note("m2") };
        let failed = ReviewMessage { state: MessageState::Failed { reason: "x".into() }, ..note("m3") };
        let all = [aside, lost, failed, note("m4")];
        assert_eq!(ready(&all).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m3", "m4"]);
        assert!(plan(&fixtures::pull("pr_1"), ready(&all), Verdict::Comment, "", &ReviewSettings::default()).is_ok());
    }

    #[test]
    fn two_equal_remarks_get_two_comments() {
        let wanted = NewRemark { path: "a".into(), side: DiffSide::New, line: 3, body: "Why?".into() };
        let remote = |id, line, body: &str| RemoteRemark {
            id,
            author: "wren".into(),
            body: body.into(),
            at: Timestamp(0),
            url: String::new(),
            resolved: false,
            place: Some(("a".into(), DiffSide::New, line)),
            verdict: None,
        };
        let all = [remote(9, 3, "Why?\r\n"), remote(4, 3, "Why?"), remote(1, 4, "Why?"), remote(2, 3, "Other")];
        assert_eq!(pair(&[wanted.clone(), wanted.clone(), wanted], &all), [Some(4), Some(9), None]);
    }

    #[test]
    fn a_payload_survives_the_database() {
        let payload = planned(&fixtures::pull("pr_1"), &[note("m1")], Verdict::Comment, "").unwrap();
        let text = serde_json::to_string(&payload).unwrap();
        assert_eq!(serde_json::from_str::<Payload>(&text).unwrap(), payload);
    }
}
