//! What changed on a pull request since a conversation read it.

use crate::{Talk, about, pass::Known, prompt::place};
use prompts::Values;
use protocol::{Anchor, MessageState, Pull, ReviewMessage, Timestamp};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    hash::{DefaultHasher, Hash, Hasher},
};

/// What a conversation knows of its pull request. A part that the app could not read stays as Claude knows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub head: String,
    base: String,
    words: String,
    facts: String,
    checks: String,
    /// Each talk by its first remark.
    talks: BTreeMap<String, String>,
    /// What Claude does not know alone of each point. Empty for a point that is as Claude wrote it.
    points: BTreeMap<String, String>,
    unread: String,
    /// The last change of each ticket that Claude read, by key.
    tickets: BTreeMap<String, Timestamp>,
}

fn hash(value: impl Hash) -> String {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

/// The facts without what a new commit or a new remark changes too.
fn steady(pull: &Pull) -> Pull {
    Pull {
        updated_at: Timestamp(0),
        created_at: Timestamp(0),
        added: 0,
        removed: 0,
        files: 0,
        commits: 0,
        conflict_unknown: false,
        ..pull.clone()
    }
}

/// The forge can give the same number to a remark of the page and to the text of a review.
fn id_of(talk: &Talk) -> Option<String> {
    let first = talk.messages.first()?;
    let kind = if first.verdict.is_some() { "review" } else { "remark" };
    Some(format!("{kind} {}", first.id))
}

/// Claude knows its own points. It does not know what the user or a new commit did with them.
fn unknown_of(point: &ReviewMessage) -> String {
    let is_draft = matches!(point.state, MessageState::Draft | MessageState::Failed { .. });
    match about::changed(point) {
        _ if point.original.is_none() => hash(about::points([point])),
        changed if changed.is_empty() && is_draft => String::new(),
        changed => hash((about::state_of(point), changed, &point.text)),
    }
}

/// The remark of the forge that a point of this review became.
fn is_sent(talk: &Talk, point: &ReviewMessage, me: &str) -> bool {
    let Anchor { path, side, line, .. } = &point.anchor;
    let [remark] = talk.messages.as_slice() else { return false };
    matches!(point.state, MessageState::Sent { .. })
        && remark.author.eq_ignore_ascii_case(me)
        && talk.place.as_ref().is_some_and(|at| (&at.0, &at.1, &at.2) == (path, side, line))
        && remark.body.contains(point.text.trim())
}

fn is_silent(unread: &str) -> bool {
    unread.is_empty() || unread == hash("")
}

impl Mark {
    /// The keys of the tickets that Claude read.
    pub fn tickets(&self) -> impl Iterator<Item = &str> {
        self.tickets.keys().map(String::as_str)
    }

    pub fn of(known: &Known) -> Self {
        let pull = known.pull;
        let talks = known.discussion.iter().flat_map(|discussion| &discussion.talks);
        let points = known.points.iter().map(|point| (point.id.to_string(), unknown_of(point)));
        Self {
            head: pull.head.sha.clone(),
            base: format!("{} {}", pull.base.branch, pull.base.sha),
            words: hash((&pull.title, &pull.body)),
            facts: hash(about::lines_of(&steady(pull), "")),
            checks: hash(about::check_list(pull.checks.as_ref(), None)),
            talks: talks.filter_map(|talk| Some((id_of(talk)?, hash(about::talks([talk], "", None))))).collect(),
            points: points.collect(),
            unread: hash(known.missing()),
            tickets: known.dates.iter().cloned().collect(),
        }
    }

    /// What Claude knows after it read `now`. When a part of the discussion did not come, it still knows the talks of
    /// before.
    #[must_use]
    pub fn then(self, now: &Known) -> Self {
        let next = Self::of(now);
        let mut talks = if is_whole(now) { BTreeMap::new() } else { self.talks };
        talks.extend(next.talks);
        let mut tickets = self.tickets;
        for (key, at) in next.tickets {
            let known = tickets.entry(key).or_insert(at);
            *known = at.max(*known);
        }
        Self { talks, tickets, ..next }
    }

    /// The values of what Claude must learn. `None` when it knows all of it.
    pub fn news(&self, now: &Known) -> Option<Values> {
        let next = self.clone().then(now);
        let pull = now.pull;
        let me = now.me();
        let show = |changed: bool, text: &dyn Fn() -> String| if changed { text() } else { String::new() };
        let is_new = |id: &String| next.talks.get(id) != self.talks.get(id);
        let points: Vec<&ReviewMessage> = now.points.iter().filter(|point| self.is_news(point)).collect();
        let talks = now.discussion.iter().flat_map(|discussion| &discussion.talks);
        let talks = talks.filter(|talk| id_of(talk).as_ref().is_some_and(is_new));
        let talks = talks.filter(|talk| !points.iter().any(|point| is_sent(talk, point, me)));
        let gone = self.talks.keys().filter(|id| !next.talks.contains_key(*id)).count();
        let deleted: Vec<&str> =
            self.points.keys().filter(|id| !next.points.contains_key(*id)).map(String::as_str).collect();
        let tickets = next.tickets.iter().filter(|(key, at)| self.tickets.get(*key).is_some_and(|known| known < at));
        let tickets: Vec<&str> = tickets.map(|(key, _)| key.as_str()).collect();
        let values = Values::default()
            .with("before", if self.head == next.head { "" } else { &self.head })
            .with("into", show(self.base != next.base, &|| prompts::name(&pull.base.branch)))
            .with("facts", show(self.facts != next.facts, &|| about::lines_of(pull, me)))
            .with("words", show(self.words != next.words, &|| about::words(pull)))
            .with("checks", show(self.checks != next.checks, &|| about::checks(pull, now.disk)))
            .with("talks", about::talks(talks, me, Some(&now.now())))
            .with("gone", if gone == 0 { String::new() } else { gone.to_string() })
            .with("points", about::points(points))
            .with("deleted", deleted.join(", "));
        let has_text =
            |values: &Values| values.names().any(|name| values.get(name).is_some_and(|text| !text.is_empty()));
        let is_changed = has_text(&values);
        let values = values
            .with("unread", show(self.unread != next.unread, &|| now.missing()))
            .with("tickets", tickets.join(", "))
            .flag("back", !is_silent(&self.unread) && is_silent(&next.unread));
        has_text(&values).then(|| values.flag("changed", is_changed))
    }

    fn is_news(&self, point: &ReviewMessage) -> bool {
        let known = self.points.get(point.id.as_str()).map(String::as_str);
        known.unwrap_or_default() != unknown_of(point)
    }

    /// One line for each part that changed, for a message that has the whole pull request again.
    pub fn since(&self, now: &Known) -> String {
        let next = self.clone().then(now);
        let mut lines: Vec<String> = [
            (self.head != next.head, "The code: the pull request has new commits"),
            (self.words != next.words, "The title or the description"),
            (self.base != next.base, "The target branch: it has new commits, or it is another branch"),
            (self.facts != next.facts, "The facts, such as the state, the labels or the reviewers"),
            (self.checks != next.checks, "The checks"),
        ]
        .into_iter()
        .filter(|(is_changed, _)| *is_changed)
        .map(|(_, line)| format!("- {line}"))
        .collect();
        for talk in now.discussion.iter().flat_map(|discussion| &discussion.talks) {
            let Some(id) = id_of(talk) else { continue };
            if next.talks.get(&id) == self.talks.get(&id) {
                continue;
            }
            let last = talk.messages.last().map(|last| prompts::name(&last.author)).unwrap_or_default();
            let at = talk.place.as_ref().map(|(path, side, line)| place(path, *side, *line));
            let at = at.map(|at| format!(" on {at}")).unwrap_or_default();
            lines.push(format!("- The discussion{at}. {last} wrote last"));
        }
        let points = now.points.iter().filter(|point| self.is_news(point));
        lines.extend(points.map(|point| format!("- The point `{}`: {}", point.id, about::state_of(point))));
        for (key, at) in &next.tickets {
            if self.tickets.get(key).is_some_and(|known| known < at) {
                lines.push(format!("- The ticket {key}"));
            }
        }
        lines.join("\n")
    }
}

fn is_whole(now: &Known) -> bool {
    now.discussion.is_some_and(|discussion| discussion.unread.is_empty())
}

/// The values of [`Mark::news`] when the message has the whole pull request.
pub fn nothing() -> Values {
    let names = [
        "before", "into", "facts", "words", "checks", "talks", "gone", "points", "deleted", "unread", "tickets",
        "back", "changed",
    ];
    names.into_iter().fold(Values::default(), |values, name| values.with(name, ""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Discussion, RemoteRemark, message::tests::message, pass::Place};
    use protocol::{Check, CheckState, Checks, DiffSide, MessageKind, PullRef, Wrote, fixtures};

    fn talk(id: u64, body: &str) -> Talk {
        let remark = RemoteRemark {
            id,
            author: "juniper".into(),
            body: body.into(),
            place: Some(("src/a.ts".into(), DiffSide::New, 4)),
            ..RemoteRemark::default()
        };
        Talk { place: remark.place.clone(), messages: vec![remark], resolved: false, waits: false }
    }

    struct World {
        pull: Pull,
        discussion: Discussion,
        points: Vec<ReviewMessage>,
        unread: Vec<(String, String)>,
        dates: Vec<(String, Timestamp)>,
    }

    impl World {
        fn new() -> Self {
            let discussion = Discussion {
                me: "wren".into(),
                talks: vec![talk(1, "Rename it"), talk(2, "Why?")],
                ..Discussion::default()
            };
            Self { pull: fixtures::pull("p"), discussion, points: Vec::new(), unread: Vec::new(), dates: Vec::new() }
        }

        fn known(&self) -> Known<'_> {
            Known {
                pull: &self.pull,
                files: None,
                commits: None,
                map: None,
                discussion: Some(&self.discussion),
                tickets: &[],
                points: &self.points,
                before: None,
                place: Place::Here,
                submodules: &[],
                dates: &self.dates,
                unread: &self.unread,
                disk: None,
            }
        }

        /// The values with a text.
        fn news(&self, mark: &Mark) -> Vec<(&'static str, String)> {
            let Some(values) = mark.news(&self.known()) else { return Vec::new() };
            assert!(values.names().eq(nothing().names()));
            let texts = values.names().map(|name| (name, values.get(name).unwrap_or_default().to_string()));
            texts.filter(|(name, text)| !text.is_empty() && *name != "changed").collect()
        }
    }

    #[test]
    fn a_conversation_learns_only_what_changed() {
        let mut world = World::new();
        let mark = Mark::of(&world.known());
        assert_eq!(world.news(&mark), []);
        world.pull.updated_at = Timestamp(99);
        assert_eq!(world.news(&mark), [], "the date alone says nothing");

        let only = |world: &World, name: &str, part: &str| {
            let news = world.news(&mark);
            assert!(news.len() == 1 && news[0].0 == name && news[0].1.contains(part), "{news:?}");
        };
        world.discussion.talks[1].messages.push(RemoteRemark {
            id: 3,
            body: "Because".into(),
            ..RemoteRemark::default()
        });
        only(&world, "talks", "Because");
        world.discussion.talks[1].messages.pop();
        world.discussion.talks[0].messages[0].body = "Rename it to total".into();
        only(&world, "talks", "Rename it to total");
        assert!(!world.news(&mark)[0].1.contains("Why?"), "the other talk did not change");
        world.discussion.talks = vec![talk(2, "Why?")];
        only(&world, "gone", "1");
        world.discussion.talks = World::new().discussion.talks;

        world.pull.body = "Another plan".into();
        only(&world, "words", "Another plan");
        world.pull.body = World::new().pull.body;
        world.pull.draft = true;
        only(&world, "facts", "still a draft");
        world.pull.draft = false;
        let check =
            Check { name: "tests".into(), state: CheckState::Failure, detail: "2 fail".into(), url: String::new() };
        world.pull.checks = Some(Checks { state: Some(CheckState::Failure), all: vec![check] });
        only(&world, "checks", "2 fail");
        world.pull.checks = World::new().pull.checks;
        world.pull.base = PullRef { branch: "next".into(), sha: world.pull.base.sha.clone() };
        assert_eq!(world.news(&mark).iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["facts", "into"]);
        world.pull.base = World::new().pull.base;
        world.pull.head.sha = "f".repeat(40);
        only(&world, "before", &mark.head);
    }

    #[test]
    fn a_conversation_learns_what_the_user_did_with_the_points() {
        let mut world = World::new();
        let mark = Mark::of(&world.known());
        let mut mine = message("own", MessageKind::Issue, "It fails", "It fails with 0");
        mine.original = Some(mine.text.clone());
        world.points = vec![mine.clone()];
        assert_eq!(world.news(&mark), [], "Claude wrote this point itself");
        world.points[0].text = "It fails with -1".into();
        assert!(world.news(&mark)[0].1.contains("It fails with -1"));
        world.points[0] = ReviewMessage { state: MessageState::Discarded, ..mine };
        assert!(world.news(&mark)[0].1.contains("the user discarded it"));
        let mark = mark.then(&world.known());
        assert_eq!(world.news(&mark), []);
        world.points.clear();
        assert_eq!(world.news(&mark), [("deleted", "own".to_string())]);
    }

    #[test]
    fn a_conversation_learns_each_change_of_a_point_of_claude() {
        let mut world = World::new();
        let own = message("own", MessageKind::Blocking, "It fails", "It fails with 0");
        let wrote = Some(Wrote { kind: own.kind, anchor: own.anchor.clone() });
        let own = ReviewMessage { original: Some(own.text.clone()), wrote, ..own };
        let first = Mark::of(&world.known());
        world.points = vec![own.clone()];
        let told = |world: &World, mark: &Mark| world.news(mark).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        assert!(told(&world, &first).is_empty(), "Claude wrote this point itself");

        let discarded = ReviewMessage { state: MessageState::Discarded, ..own.clone() };
        world.points = vec![discarded];
        let left_out = first.clone().then(&world.known());
        world.points = vec![own.clone()];
        let news = world.news(&left_out);
        assert!(news.len() == 1 && news[0].0 == "points" && news[0].1.contains("state=\"not sent\""), "{news:?}");

        world.points = vec![ReviewMessage { kind: MessageKind::Nitpick, ..own.clone() }];
        assert!(world.news(&first)[0].1.contains("the user changed the kind, it was issue (blocking)"));
        world.points = vec![ReviewMessage { anchor: Anchor { line: 9, ..own.anchor.clone() }, ..own.clone() }];
        assert!(world.news(&first)[0].1.contains("a new commit moved it, it was on src/a.ts, line 4"));
        world.points = vec![ReviewMessage { state: MessageState::Lost, ..own.clone() }];
        assert!(world.news(&first)[0].1.contains("its line is gone"));
        world.points = vec![ReviewMessage { text: "It never fails".into(), ..own }];
        assert!(world.news(&first)[0].1.contains("changed=\"the user changed the text\""));
    }

    #[test]
    fn a_comment_that_left_is_one_time_in_the_news() {
        let mut world = World::new();
        let mark = Mark::of(&world.known());
        let sent = MessageState::Sent { at: Timestamp(5), remote: 7 };
        world.points = vec![ReviewMessage { state: sent, ..message("own", MessageKind::Issue, "", "It fails with 0") }];
        let mut left = talk(9, "issue (non-blocking): It fails with 0");
        left.messages[0].author = "wren".into();
        world.discussion.talks.push(left);
        let news = world.news(&mark);
        assert!(news.len() == 1 && news[0].0 == "points", "{news:?}");
        let answer = RemoteRemark { id: 10, body: "It does not".into(), ..RemoteRemark::default() };
        world.discussion.talks[2].messages.push(answer);
        assert_eq!(world.news(&mark).len(), 2, "the author answered");
    }

    #[test]
    fn a_second_pass_says_what_changed() {
        let mut world = World::new();
        let mark = Mark::of(&world.known());
        assert_eq!(mark.since(&world.known()), "");
        world.pull.body = "Another plan".into();
        world.discussion.talks[1].messages[0].body = "Why not?".into();
        let mine = message("own", MessageKind::Issue, "", "It fails");
        world.points = vec![mine];
        assert_eq!(
            mark.since(&world.known()),
            "- The title or the description\n- The discussion on `src/a.ts`, line 4. juniper wrote last\n\
             - The point `own`: not sent"
        );
    }

    #[test]
    fn a_talk_that_did_not_come_is_not_a_deleted_one() {
        let mut world = World::new();
        let mark = Mark::of(&world.known());
        world.discussion.talks.pop();
        world.discussion.unread = vec![("The remarks of juniper".into(), "The forge does not answer.".into())];
        let news = world.news(&mark);
        assert!(news.len() == 1 && news[0].1.contains("- The remarks of juniper: "), "{news:?}");
        let mark = mark.then(&world.known());
        world.discussion = World::new().discussion;
        let news = world.news(&mark);
        assert!(news.len() == 1 && news[0].0 == "back", "Claude still knows the talk: {news:?}");
    }

    #[test]
    fn a_new_commit_alone_changes_no_talk_and_no_conflict() {
        let mut world = World::new();
        for talk in &mut world.discussion.talks {
            talk.messages[0].seen_on = world.pull.head.sha.clone();
        }
        let mark = Mark::of(&world.known());
        world.pull.head.sha = "f".repeat(40);
        world.pull.conflict_unknown = true;
        world.discussion.talks[0].messages[0].changed_at = Some(Timestamp(9_000));
        assert_eq!(world.news(&mark).iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["before"]);
        world.discussion.talks[0].messages[0].body = "Rename it now".into();
        let news = world.news(&mark);
        let talks = &news.iter().find(|(name, _)| *name == "talks").unwrap().1;
        assert!(
            talks.contains("on the commit bbbbbbbbbbbb, before the last one") && !talks.contains("Why?"),
            "{talks}"
        );
    }

    #[test]
    fn a_part_that_the_app_cannot_read_is_said_once_and_changes_nothing_that_claude_knows() {
        let mut world = World::new();
        let mark = Mark::of(&world.known());
        world.unread = vec![("The comments and the reviews".into(), "The forge does not answer.".into())];
        let known = Known { discussion: None, ..world.known() };
        let news = mark.news(&known).unwrap();
        assert!(news.get("unread").unwrap().contains("does not answer"));
        assert_eq!((news.get("talks"), news.get("gone")), (Some(""), Some("")));
        let mark = mark.then(&known);
        assert!(mark.news(&known).is_none());
        assert_eq!(news.get("changed"), Some(""), "a silent forge is not a change");
        world.unread.clear();
        let back = world.news(&mark);
        assert!(back.len() == 1 && back[0].0 == "back", "the comments did not change: {back:?}");
        assert_eq!(world.news(&mark.then(&world.known())), []);
    }

    #[test]
    fn a_ticket_that_moved_since_claude_read_it_has_its_key() {
        let mut world = World::new();
        world.dates = vec![("SHOP-12".into(), Timestamp(5)), ("SHOP-9".into(), Timestamp(5))];
        let mark = Mark::of(&world.known());
        assert_eq!(mark.tickets().collect::<Vec<_>>(), ["SHOP-12", "SHOP-9"]);
        world.dates = vec![("SHOP-12".into(), Timestamp(7))];
        assert_eq!(world.news(&mark), [("tickets", "SHOP-12".to_string())]);
        let mark = mark.then(&world.known());
        assert_eq!(world.news(&mark), []);
        world.dates = vec![("SHOP-12".into(), Timestamp(6)), ("SHOP-7".into(), Timestamp(9))];
        assert_eq!(world.news(&mark), [], "the last poll can be late, and Claude never read SHOP-7");
    }
}
