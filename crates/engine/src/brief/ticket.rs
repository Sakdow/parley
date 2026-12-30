//! A ticket for Claude: all that the tracker says about it, its files on the disk, and where the work on it is.

mod done;
mod mark;

use super::{Brief, Moment, Unread, reads};
use crate::{Engine, Shared, tracker};
use ::tracker::{FULL_READ, FullTicket, TicketAt, named_in, parse_link};
use mark::{Mark, Moved, News};
use prompts::{Values, name, quote};
use protocol::*;
use std::{collections::BTreeSet, fmt::Write as _};
use tokio::{task::JoinSet, time::Instant};

/// The tickets of one pull request that go to Claude. The text names the others.
const LINKED: usize = 5;
/// A larger file stays in the tracker, and the text gives its link.
const FILE_BYTES: u64 = 10 * 1024 * 1024;
const FILES: usize = 20;

/// A longer field has its own tags after the description.
const SHORT: usize = 200;

/// A ticket as the tracker has it now, and its files.
struct Page {
    full: FullTicket,
    copies: Vec<Copy>,
}

/// A file of a ticket.
struct Copy {
    /// Where the file is, or why it is not there.
    line: String,
    url: String,
    here: bool,
}

impl Page {
    fn text(&self) -> String {
        written(&self.full, &self.copies)
    }

    /// `new` has the ids of the comments that get a mark.
    fn text_with(&self, new: &BTreeSet<String>) -> String {
        written_with(&self.full, &self.copies, new)
    }

    fn mark(&self) -> Mark {
        Mark::of(&self.full, &self.copies)
    }
}

async fn page(engine: &Shared, thread: &ThreadId, key: &str, by: Instant) -> Result<Page, Refusal> {
    let full = tracker::full(engine, key, by).await?;
    let copies = files(engine, thread, &full.ticket, by).await;
    Ok(Page { full, copies })
}

impl Unread {
    fn missing(&mut self, full: &FullTicket) {
        let parts = full.missing.iter();
        self.0.extend(parts.map(|(part, why)| (part.clone(), format!("{}.", why.trim_end_matches('.')))));
    }
}

fn person(full: &FullTicket, person: &Person) -> String {
    let is_me = Some(&person.id) == full.me.as_ref();
    if is_me { format!("{} (the user)", name(&person.name)) } else { name(&person.name) }
}

fn said<'a>(full: &FullTicket, comments: impl Iterator<Item = &'a TicketComment>, new: &BTreeSet<String>) -> String {
    let one = |comment: &TicketComment| {
        let (by, on) = (person(full, &comment.author), comment.at.utc());
        let only_for = comment.only_for.as_deref().unwrap_or_default();
        let is_new = if new.contains(&comment.id) { "yes" } else { "" };
        quote("comment", &[("by", &by), ("on", &on), ("only_for", only_for), ("new", is_new)], &comment.body)
    };
    comments.map(one).collect::<Vec<_>>().join("\n")
}

/// What Claude must know before it reads a comment that only some people can read.
fn limits<'a>(mut comments: impl Iterator<Item = &'a TicketComment>) -> &'static str {
    match comments.any(|comment| comment.only_for.is_some()) {
        true => {
            "Only some people can read a comment with `only_for`. Use it for your work. Never repeat it in a text that other people read, such as a commit, a pull request or a comment.\n\n"
        }
        false => "",
    }
}

fn written(full: &FullTicket, copies: &[Copy]) -> String {
    written_with(full, copies, &BTreeSet::new())
}

fn written_with(full: &FullTicket, copies: &[Copy], new: &BTreeSet<String>) -> String {
    let ticket = &full.ticket;
    let mut text = String::new();
    let mut fact = |title: &str, value: &str| {
        if !value.is_empty() {
            let _ = writeln!(text, "- {}: {value}", name(title));
        }
    };
    let maybe = |one: &Option<Person>| one.as_ref().map(|one| person(full, one)).unwrap_or_default();
    let word = |one: &Option<String>| one.as_deref().map(name).unwrap_or_default();
    fact("Ticket", &name(&ticket.key));
    fact("Link", &name(&ticket.url));
    fact("Type", &name(&ticket.kind));
    fact("Status", &name(&ticket.status.name));
    fact("Resolution", &word(&ticket.resolution));
    fact("Priority", &word(&ticket.priority));
    fact("Owner", &maybe(&ticket.owner));
    fact("Assignee", &maybe(&ticket.assignee));
    fact("Reporter", &maybe(&ticket.reporter));
    fact("Labels", &name(&ticket.labels.join(", ")));
    fact("Versions", &name(&ticket.versions.join(", ")));
    fact("Estimate", &word(&ticket.points));
    let sprint = |sprint: &Sprint| {
        let state = match sprint.state {
            SprintState::Active => "active",
            SprintState::Next => "not started",
            SprintState::Closed => "closed",
        };
        format!("{} ({state})", name(&sprint.name))
    };
    fact("Sprint", &ticket.sprint.as_ref().map(sprint).unwrap_or_default());
    fact("Due", &word(&ticket.due));
    fact("Created", &format!("{}, last change {}", ticket.created_at.utc(), ticket.updated_at.utc()));
    let is_short = |text: &str| !text.contains('\n') && text.chars().count() <= SHORT;
    let (short, long): (Vec<_>, Vec<_>) = full.fields.iter().flatten().partition(|(_, text)| is_short(text));
    for (title, value) in short {
        fact(title, &name(value));
    }
    let parent = ticket.parent.iter().map(|parent| ("Parent", parent));
    let children = ticket.children.iter().chain(full.under.iter().flatten()).map(|child| ("Child", child));
    let links = ticket.links.iter().map(|link| (link.how.as_str(), &link.ticket));
    for (how, other) in parent.chain(children).chain(links) {
        fact(how, &name(&format!("{} {} ({})", other.key, other.title, other.status.name)));
    }
    for page in full.pages.iter().flatten() {
        let parts = [&page.title, &page.url, &page.how, &page.about].map(|part| name(part));
        fact("Linked page", &parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", "));
    }
    let body = ticket.body.trim();
    let body = if body.is_empty() { "(no description)" } else { body };
    let words = quote("ticket", &[("key", &ticket.key)], &format!("Title: {}\n\n{body}", ticket.title));
    let _ = write!(text, "\n{words}\n");
    for (title, value) in long {
        let _ = writeln!(text, "{}", quote("ticket", &[("key", &ticket.key), ("field", title)], value));
    }
    match full.comments.as_deref() {
        Some([]) if ticket.comments == 0 => text.push_str("\nNobody wrote a comment on the ticket.\n"),
        Some(comments) => {
            let (here, all) = (comments.len(), (ticket.comments as usize).max(comments.len()));
            let count = if here == all { format!("{all} in all") } else { format!("{here} of {all}") };
            let _ = writeln!(text, "\nThe comments of the ticket, {count}, from the oldest:\n");
            text.push_str(limits(comments.iter()));
            let _ = writeln!(text, "{}", said(full, comments.iter(), new));
        }
        None => {}
    }
    if !copies.is_empty() {
        let lines = copies.iter().map(|copy| copy.line.as_str()).collect::<Vec<_>>().join("\n");
        let _ = writeln!(text, "\nThe files of the ticket. Read the ones that say what to do:\n\n{lines}");
    }
    text.trim_end().into()
}

/// Puts the files of the ticket where Claude can read them. A file that did not come has the reason in its line.
async fn files(engine: &Shared, thread: &ThreadId, ticket: &Ticket, by: Instant) -> Vec<Copy> {
    let folder = reads::attached(engine, thread).join(plain(&ticket.key));
    let mut tasks = JoinSet::new();
    let of = |file: &TicketFile, line: String| Copy { line, url: file.url.clone(), here: false };
    let mut copies: Vec<Copy> = Vec::with_capacity(ticket.files.len());
    for (at, file) in ticket.files.iter().enumerate() {
        let what = format!("{} ({})", name(&file.name), size(file.bytes));
        if at >= FILES || file.bytes > FILE_BYTES {
            let why = if at >= FILES { "too many files".into() } else { format!("larger than {}", size(FILE_BYTES)) };
            copies.push(of(file, format!("- {what}: not on this computer, {why}. Its link: {}", name(&file.url))));
            continue;
        }
        copies.push(of(file, format!("- {what}: the app could not get it.")));
        let (engine, file) = (engine.clone(), file.clone());
        let place = folder.join(name_of(&file));
        tasks.spawn(async move {
            match tracker::file(&engine, &file, &place, by).await {
                Ok(()) => (at, true, format!("- `{}`: {what}", place.display())),
                Err(refusal) => {
                    let link = name(&file.url);
                    (at, false, format!("- {what}: the app could not get it. {} Its link: {link}", refusal.detail))
                }
            }
        });
    }
    while let Some(done) = tasks.join_next().await {
        let Ok((at, here, line)) = done else { continue };
        if let Some(copy) = copies.get_mut(at) {
            (copy.line, copy.here) = (line, here);
        }
    }
    copies
}

/// The number of the file is first, so two files with one name stay apart and no file is a file of instructions.
fn name_of(file: &TicketFile) -> String {
    let id = file.url.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    format!("{}-{}", plain(id), plain(&file.name))
}

/// One word for a file name.
fn plain(text: &str) -> String {
    let word = |c: char| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' };
    let text: String = text.chars().map(word).collect();
    let from = text.char_indices().rev().nth(79).map_or(0, |(at, _)| at);
    text[from..].to_string()
}

fn size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        _ => format!("{} MB", bytes / 1_048_576),
    }
}

/// Where a pull request names a ticket. The title and the branch say what it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Named {
    Title,
    Branch,
    Description,
    Commit,
}

impl Named {
    fn is_the_subject(self) -> bool {
        matches!(self, Self::Title | Self::Branch)
    }

    fn word(self) -> &'static str {
        match self {
            Self::Title => "its title",
            Self::Branch => "its branch",
            Self::Description => "its description",
            Self::Commit => "a commit message",
        }
    }
}

type Places = BTreeSet<Named>;

/// The tickets that these texts name, with the places of each one. The ones of the title and of the branch come first.
fn found(named: &[(Named, String)], is_wanted: impl Fn(Named, &TicketAt) -> bool) -> Vec<(String, Places)> {
    let mut all: Vec<(String, Places)> = Vec::new();
    for (place, text) in named {
        // A branch often has the key in small letters.
        let text = if *place == Named::Branch { text.to_uppercase() } else { text.clone() };
        for at in named_in(&text).into_iter().filter(|at| is_wanted(*place, at)) {
            match all.iter_mut().find(|(key, _)| *key == at.key) {
                Some((_, places)) => drop(places.insert(*place)),
                None => all.push((at.key, Places::from([*place]))),
            }
        }
    }
    all.sort_by_key(|(_, places)| !places.iter().any(|place| place.is_the_subject()));
    all
}

/// The line before a ticket that a pull request names.
fn heading(places: &Places) -> String {
    let words = listed(&places.iter().map(|place| place.word().to_string()).collect::<Vec<_>>());
    match places.iter().any(|place| place.is_the_subject()) {
        true => format!("The ticket of the pull request. It is named in {words}."),
        false => format!("Also named, in {words}. The pull request can be about something else."),
    }
}

/// A ticket that a pull request names, as Claude reads it.
pub(super) struct Linked {
    pub key: String,
    /// Its last change.
    pub at: Timestamp,
    pub text: String,
}

pub(super) async fn linked(
    engine: &Shared,
    thread: &ThreadId,
    named: &[(Named, String)],
    unread: &mut Unread,
) -> Vec<Linked> {
    let (projects, url) = {
        let state = engine.state();
        let settings = &state.settings.tracker;
        let known = state.tickets.values().filter_map(|ticket| ticket.key.rsplit_once('-')).map(|(project, _)| project);
        let all = known.chain(settings.projects.iter().map(String::as_str)).map(str::to_uppercase);
        (all.collect::<BTreeSet<String>>(), settings.url.clone().filter(|_| settings.has_token))
    };
    let is_link = |at: &TicketAt| at.base.is_some();
    let Some(url) = url else {
        let none = crate::not_found("no tracker is connected to the app");
        for (key, _) in found(named, |place, at| is_link(at) || place == Named::Title) {
            unread.add(format!("The ticket {key}, if it is one"), &none);
        }
        return Vec::new();
    };
    let away = crate::not_found("it is not on the tracker of the settings");
    for (key, _) in found(named, |_, at| !at.is_on(&url)) {
        unread.add(format!("The ticket {key}"), &away);
    }
    let is_mine =
        |at: &TicketAt| is_link(at) || at.key.rsplit_once('-').is_some_and(|(project, _)| projects.contains(project));
    let mut all = found(named, |_, at| at.is_on(&url) && is_mine(at));
    // A word such as `UTF-8` looks like a key. For a project that the app does not know, only the tracker can say it.
    let guesses = found(named, |place, at| at.is_on(&url) && !is_mine(at) && place.is_the_subject());
    let sure: BTreeSet<String> = all.iter().map(|(key, _)| key.clone()).collect();
    all.extend(guesses);
    if all.len() > LINKED {
        let more = all.split_off(LINKED).into_iter().map(|(key, _)| key).collect::<Vec<_>>().join(", ");
        let why =
            Refusal::new(RefusalCode::Invalid, format!("the app reads at most {LINKED} tickets of a pull request"));
        unread.add(format!("The tickets {more}"), &why);
    }
    let by = Instant::now() + FULL_READ;
    let read = |key: &String| {
        let (engine, key) = (engine.clone(), key.clone());
        async move { tracker::full(&engine, &key, by).await }
    };
    let reads = all_of(all.iter().map(|(key, _)| read(key)).collect()).await;
    let mut pages = Vec::new();
    for ((key, places), read) in all.into_iter().zip(reads) {
        match read {
            Ok(full) => {
                unread.missing(&full);
                let copies = files(engine, thread, &full.ticket, by).await;
                let text = format!("{}\n\n{}", heading(&places), written(&full, &copies));
                pages.push(Linked { key: full.ticket.key.clone(), at: full.ticket.updated_at, text });
            }
            Err(refusal) if sure.contains(&key) => unread.add(format!("The ticket {key}"), &refusal),
            Err(refusal) if places.contains(&Named::Title) => {
                unread.add(format!("The ticket {key}, if it is one"), &refusal);
            }
            Err(refusal) => tracing::info!(%refusal, key, "a word of the branch is not a ticket"),
        }
    }
    pages
}

/// The last change of each of these tickets. The last poll knows the ones that the app follows. The tracker says the
/// others, in the time that the message can wait.
pub(super) async fn dates(
    engine: &Shared,
    keys: impl Iterator<Item = &str>,
    moment: &Moment,
    unread: &mut Unread,
) -> Vec<(String, Timestamp)> {
    let (mut dates, mut others) = (Vec::new(), Vec::new());
    for key in keys.map(str::to_string) {
        let at = engine.state().tickets.values().find(|ticket| ticket.key == key).map(|ticket| ticket.updated_at);
        match at {
            Some(at) => dates.push((key, at)),
            None => others.push(key),
        }
    }
    let read = |key: &String| {
        let (engine, key) = (engine.clone(), key.clone());
        async move { tracker::changed_at(&engine, &key).await }
    };
    let reads = others.iter().map(read).collect();
    let reads = moment.soon(async { Ok(all_of(reads).await) }).await;
    let reads = reads.unwrap_or_else(|refusal| others.iter().map(|_| Err(refusal.clone())).collect());
    for (key, read) in others.into_iter().zip(reads) {
        if let Some(at) = unread.keep(&format!("The ticket {key} of now"), read) {
            dates.push((key, at));
        }
    }
    dates
}

/// Reads at the same time. The first read without an answer stops the ones that did not come yet.
async fn all_of<T: Send + 'static>(
    reads: Vec<impl Future<Output = Result<T, Refusal>> + Send + 'static>,
) -> Vec<Result<T, Refusal>> {
    let mut tasks = JoinSet::new();
    let mut came: Vec<Option<Result<T, Refusal>>> = reads.iter().map(|_| None).collect();
    for (at, read) in reads.into_iter().enumerate() {
        tasks.spawn(async move { (at, read.await) });
    }
    let mut silence = Refusal::new(RefusalCode::Failed, "The app stopped the read.");
    while let Some(done) = tasks.join_next().await {
        let Ok((at, read)) = done else { continue };
        if let Err(refusal) = &read
            && refusal.code == RefusalCode::Offline
        {
            silence = refusal.clone();
            tasks.abort_all();
        }
        if let Some(place) = came.get_mut(at) {
            *place = Some(read);
        }
    }
    came.into_iter().map(|read| read.unwrap_or_else(|| Err(silence.clone()))).collect()
}

fn work_of(engine: &Engine, thread: &Thread) -> Option<Work> {
    engine.state().works.get(thread.worked()?).cloned()
}

/// What goes before a message in the conversation of a work.
pub(super) async fn before(
    engine: &Shared,
    thread: &Thread,
    turn: &Turn,
    fresh: bool,
    moment: &Moment,
) -> Result<Brief, Refusal> {
    let Some(work) = work_of(engine, thread) else { return Ok(Brief::default()) };
    let last = if fresh { None } else { reads::last(engine, thread, turn.index, moment) };
    let Some(last) = last.and_then(|last| Mark::read(&last)) else {
        let lost = reads::lost(engine, thread, turn.index).and_then(|lost| Mark::read(&lost));
        return whole(engine, thread, &work, Reader::Message(lost.map(Box::new))).await;
    };
    // The start of a step is the moment to look at the ticket again. In between, Claude has `read_ticket`. A copy of the
    // conversation has no step.
    if turn.step.is_none() && thread.work.is_some() {
        return Ok(Brief::default());
    }
    let Some(ticket) = engine.state().tickets.get(&work.ticket).cloned() else { return Ok(Brief::default()) };
    let mut unread = Unread::default();
    let by = Instant::now() + FULL_READ;
    let (values, read) = match page(engine, &thread.id, &ticket.key, by).await {
        Ok(page) => {
            let now = page.mark();
            let news = last.news(&now);
            let (moved, is_over) = moved(engine, &page.full, &news, by).await;
            let values = again(&page, &news, moved).map(|values| values.flag("over", is_over));
            (values, Some(last.then(now).text()))
        }
        Err(refusal) => {
            unread.add(format!("The ticket {}", ticket.key), &refusal);
            (Some(values(&ticket.key, String::new(), &unread).flag("failed", true)), None)
        }
    };
    let Some(values) = values else { return Ok(Brief { text: String::new(), read }) };
    let values = values.flag("again", true);
    Ok(Brief { text: engine.write(&prompts::WORK, engine.scope(thread).as_deref(), &values)?, read })
}

/// The values of what is new on a ticket that Claude read. `None` when nothing is.
fn again(page: &Page, news: &News, moved: String) -> Option<Values> {
    let is_text = !news.changed.is_empty() || !news.came.is_empty();
    if !is_text && moved.is_empty() && !(news.unread && !page.full.missing.is_empty()) {
        return None;
    }
    let mut unread = Unread::default();
    if is_text || news.unread {
        unread.missing(&page.full);
    }
    let is_new = |comment: &&TicketComment| news.comments.contains(&comment.id);
    let new: Vec<&TicketComment> = page.full.comments.iter().flatten().filter(is_new).collect();
    // A new comment comes alone when Claude has the rest of the ticket. Else it has a mark in the whole text.
    let is_whole = news.whole || !news.came.is_empty();
    let text = if is_whole { page.text_with(&news.comments) } else { String::new() };
    let comments = match is_whole {
        true => String::new(),
        false => {
            format!("{}{}", limits(new.iter().copied()), said(&page.full, new.into_iter(), &BTreeSet::new()))
        }
    };
    let values = values(&page.full.ticket.key, text, &unread)
        .with("moved", moved)
        .with("changed", listed(&news.changed))
        .with("came", listed(&news.came))
        .with("old", if news.unread { listed(&news.old) } else { String::new() })
        .with("comments", comments);
    Some(values)
}

/// `one, two and three`.
fn listed(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// One line for each status, priority or person that someone else changed. The app writes with the account of the user,
/// so a change of this account is already known. Claude always learns that its ticket is closed or not of the user: the
/// second value is then `true`.
async fn moved(engine: &Shared, full: &FullTicket, news: &News, by: Instant) -> (String, bool) {
    if news.moved.is_empty() {
        return (String::new(), false);
    }
    let events = tracker::history(engine, &full.ticket.key, by).await.unwrap_or_else(|refusal| {
        tracing::info!(%refusal, "nobody knows who moved the ticket");
        Vec::new()
    });
    let end = engine.state().settings.tracker.moves.merged.clone();
    let lines = news.moved.iter().filter_map(|one| line_of(one, full, &events, (news.left, end.as_deref())));
    let (lines, ends): (Vec<String>, Vec<bool>) = lines.unzip();
    (lines.join("\n"), ends.contains(&true))
}

/// The line, and `true` if the work can have lost its reason. `left`: the user had the ticket. `end` is the status that
/// the app gives to a ticket after the merge.
fn line_of(
    one: &Moved,
    full: &FullTicket,
    events: &[TicketEvent],
    (left, end): (bool, Option<&str>),
) -> Option<(String, bool)> {
    let Moved { name: title, from, to } = one;
    let ticket = &full.ticket;
    // The field of the owner has the name that the tracker gives it.
    let is_field = |event: &&TicketEvent| match event.field.to_lowercase().as_str() {
        field @ ("status" | "priority" | "assignee" | "reporter") => field == title.to_lowercase(),
        _ => title == "Owner",
    };
    let is_change = |event: &&TicketEvent| event.to == *to && (!to.is_empty() || event.from == *from);
    let event = events.iter().rev().filter(is_field).find(is_change);
    let is_mine = event.is_some_and(|event| Some(&event.author.id) == full.me.as_ref());
    let is_closed = title == "Status" && ticket.status.stage == TicketStage::Done;
    let is_left = title == "Assignee" && left;
    if is_mine && !(is_closed && end != Some(to)) && !is_left {
        return None;
    }
    let now = match (title.as_str(), &ticket.assignee, &ticket.owner) {
        ("Assignee", Some(one), _) | ("Owner", _, Some(one)) => person(full, one),
        _ if to.is_empty() => "nobody".into(),
        _ => name(to),
    };
    let before = if from.is_empty() { "nothing".into() } else { name(from) };
    let who = event
        .map(|event| format!(", set by {} on {}", person(full, &event.author), event.at.utc()))
        .unwrap_or_default();
    let resolution = ticket.resolution.as_deref().map(|text| format!(", with the resolution {}", name(text)));
    let note = match (is_closed, is_left) {
        (true, _) => format!(" The ticket is closed now{}.", resolution.unwrap_or_default()),
        (_, true) => " The ticket does not belong to the user any more.".into(),
        _ => String::new(),
    };
    Some((format!("- {title}: {now}{who}. Before: {before}.{note}"), is_closed || is_left))
}

/// The answer of `read_ticket`, for the leader and for each agent. `asked` is the key or the link of another ticket. A
/// conversation without a work always names one. What the conversation knows of its own ticket does not change.
pub async fn read_ticket(engine: &Shared, thread: &ThreadId, asked: Option<&str>) -> Result<String, Refusal> {
    let thread = engine.thread(thread)?;
    let work = work_of(engine, &thread);
    let of_work = |work: &Work| engine.state().tickets.get(&work.ticket).map(|ticket| ticket.key.clone());
    let own = work.as_ref().and_then(of_work);
    let url = engine.state().settings.tracker.url.clone().unwrap_or_default();
    let asked = asked.map(str::trim).filter(|asked| !asked.is_empty());
    let key = asked.map(|asked| key_of(asked, &url)).transpose()?;
    match (work, key) {
        (Some(work), key) if key.is_none() || key == own => Ok(whole(engine, &thread, &work, Reader::Tool).await?.text),
        (_, Some(key)) => other(engine, &thread, &key).await,
        (_, None) => Err(crate::not_found("this conversation has no ticket of its own. Give the `key` of a ticket")),
    }
}

/// The key of a ticket of the tracker at `url`.
fn key_of(asked: &str, url: &str) -> Result<String, Refusal> {
    let invalid = |detail: String| Refusal::new(RefusalCode::Invalid, detail);
    let is_link = asked.contains("://");
    let at = parse_link(&if is_link { asked.to_string() } else { asked.to_uppercase() });
    let at =
        at.ok_or_else(|| invalid(format!("`{asked}` is not the key of a ticket. Give a key such as `SHOP-12`")))?;
    if !at.is_on(url) {
        return Err(invalid(format!("`{asked}` is not on the tracker of the settings")));
    }
    Ok(at.key)
}

/// A ticket that is not the one of the work: the parent, a child or a link.
async fn other(engine: &Shared, thread: &Thread, key: &str) -> Result<String, Refusal> {
    let page = page(engine, &thread.id, key, Instant::now() + FULL_READ).await?;
    let mut unread = Unread::default();
    unread.missing(&page.full);
    let values = Values::default()
        .with("key", &page.full.ticket.key)
        .with("ticket", page.text())
        .with("unread", unread.lines())
        .flag("work", work_of(engine, thread).is_some());
    engine.write(&prompts::TICKET, engine.scope(thread).as_deref(), &values)
}

/// The ticket alone. The other values are empty.
fn values(key: &str, ticket: String, unread: &Unread) -> Values {
    let values = Values::default().with("key", key).with("ticket", ticket).with("unread", unread.lines());
    let empty = [
        "again", "failed", "moved", "over", "changed", "came", "old", "comments", "note", "answers", "said", "steps",
        "pulls", "folders",
    ];
    empty.into_iter().fold(values, |values, name| values.with(name, ""))
}

enum Reader {
    /// The message of a conversation that does not have the ticket, with what it knew before it lost the ticket.
    Message(Option<Box<Mark>>),
    /// The answer of a tool. An agent can be the reader.
    Tool,
}

/// The ticket, then all that the work already has.
async fn whole(engine: &Shared, thread: &Thread, work: &Work, reader: Reader) -> Result<Brief, Refusal> {
    let known = engine.state().tickets.get(&work.ticket).cloned();
    let mut unread = Unread::default();
    let (key, page) = match known {
        None => {
            let gone = crate::not_found("the tracker does not have it any more, or its address changed");
            unread.add("The ticket", &gone);
            (String::new(), None)
        }
        Some(ticket) => {
            let key = ticket.key.clone();
            let page = match page(engine, &thread.id, &key, Instant::now() + FULL_READ).await {
                Ok(page) => {
                    unread.missing(&page.full);
                    page
                }
                Err(refusal) => {
                    unread.add("The ticket of now, with its comments and its files. The text above is the last one that the app read, and some of its fields are not there", &refusal);
                    Page { full: FullTicket::known(ticket), copies: Vec::new() }
                }
            };
            (key, Some(page))
        }
    };
    let text = page.as_ref().map(Page::text).unwrap_or_default();
    // Only a tool has the messages of the user: the conversation has them, or its last exchanges are in the same message.
    let (asked, lost) = match reader {
        Reader::Tool => (true, None),
        Reader::Message(lost) => (false, lost.map(|mark| *mark)),
    };
    let (moved, is_over) = match (&page, &lost) {
        (Some(page), Some(lost)) => {
            moved(engine, &page.full, &lost.news(&page.mark()), Instant::now() + FULL_READ).await
        }
        _ => (String::new(), false),
    };
    let values = values(&key, text, &unread)
        .with("moved", moved)
        .flag("over", is_over)
        .with("note", work.note.trim())
        .with("answers", done::answers(engine, &thread.workspace, &work.thread)?)
        .with("said", if asked { done::said(engine, work)? } else { String::new() })
        .with("steps", done::steps(engine, work, asked))
        .with("pulls", done::pulls(engine, work, &key, asked))
        .with("folders", done::folders(engine, thread).await);
    let text = engine.write(&prompts::WORK, engine.scope(thread).as_deref(), &values)?;
    Ok(Brief { text, read: Some(page.map(|page| page.mark().text()).unwrap_or_default()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    fn who(id: &str, name: &str) -> Person {
        Person { id: id.into(), name: name.into() }
    }

    fn comment(id: &str, body: &str) -> TicketComment {
        TicketComment {
            id: id.into(),
            author: who("juniper", "Juniper"),
            at: Timestamp(0),
            body: body.into(),
            mine: false,
            only_for: None,
        }
    }

    fn full(ticket: Ticket) -> FullTicket {
        FullTicket { me: Some("wren".into()), comments: Some(Vec::new()), ..FullTicket::known(ticket) }
    }

    #[test]
    fn a_ticket_is_written_to_the_last_word_of_its_comments() {
        let long = format!("{}THE END", "word ".repeat(20_000));
        let ticket = Ticket { body: String::new(), comments: 1, ..fixtures::ticket("t") };
        let with = |comments| FullTicket { comments, ..full(ticket.clone()) };
        let text = written(&with(Some(vec![comment("1", &long)])), &[]);
        assert!(text.contains("THE END") && text.contains("(no description)") && text.contains("1 in all"));
        assert!(!text.contains("only_for"), "a comment that everyone reads has no mark");
        let none = FullTicket { ticket: Ticket { comments: 0, ..ticket.clone() }, ..with(Some(Vec::new())) };
        assert!(written(&none, &[]).contains("Nobody wrote a comment"));
        assert!(!written(&with(None), &[]).contains("comment"), "the unread part has its own line");
        let some =
            FullTicket { ticket: Ticket { comments: 9, ..ticket.clone() }, ..with(Some(vec![comment("1", "One")])) };
        assert!(written(&some, &[]).contains("1 of 9"), "{}", written(&some, &[]));
    }

    #[test]
    fn a_comment_for_some_people_says_who_can_read_it() {
        let secret = TicketComment { only_for: Some("the role Developers".into()), ..comment("1", "The key is old.") };
        let text = written(&FullTicket { comments: Some(vec![secret]), ..full(fixtures::ticket("t")) }, &[]);
        assert!(text.contains("only_for=\"the role Developers\"") && text.contains("Never repeat it"), "{text}");
    }

    #[test]
    fn a_long_field_has_its_own_tags_and_a_short_one_its_line() {
        let fields = vec![("Team".into(), "Checkout".into()), ("Criteria".into(), "- One\n- Two".into())];
        let text = written(&FullTicket { fields: Some(fields), ..full(fixtures::ticket("t")) }, &[]);
        assert!(text.contains("- Team: Checkout\n"), "{text}");
        assert!(text.contains("field=\"Criteria\"") && text.contains("- One\n- Two"), "{text}");
    }

    #[test]
    fn a_ticket_that_a_pull_request_names_says_where_and_the_subject_comes_first() {
        let named = [
            (Named::Title, "Correct the total".to_string()),
            (Named::Branch, "fix/shop-12-total".into()),
            (Named::Description, "After SHOP-9, see SHOP-12".into()),
            (Named::Commit, "SHOP-7 and SHOP-9".into()),
        ];
        let found = found(&named, |_, _| true);
        let keys: Vec<_> = found.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["SHOP-12", "SHOP-9", "SHOP-7"]);
        let lines: Vec<_> = found.iter().map(|(_, places)| heading(places)).collect();
        assert_eq!(lines[0], "The ticket of the pull request. It is named in its branch and its description.");
        assert!(lines[1].starts_with("Also named, in its description and a commit message."), "{lines:?}");
        assert!(lines[2].starts_with("Also named, in a commit message."), "{lines:?}");
    }

    #[tokio::test]
    async fn the_first_read_without_an_answer_stops_the_others() {
        let read = |answer: Option<Result<u32, Refusal>>| async move {
            match answer {
                Some(answer) => answer,
                None => std::future::pending().await,
            }
        };
        let missing = || Refusal::new(RefusalCode::NotFound, "No such ticket");
        let offline = || Refusal::new(RefusalCode::Offline, "No network");
        let some = all_of(vec![read(Some(Ok(1))), read(Some(Err(missing()))), read(Some(Ok(2)))]).await;
        assert_eq!(some, [Ok(1), Err(missing()), Ok(2)], "a ticket that does not exist stops nothing");
        let reads = all_of(vec![read(None), read(Some(Ok(1))), read(Some(Err(offline()))), read(None)]);
        let reads = tokio::time::timeout(std::time::Duration::from_secs(10), reads).await;
        let reads = reads.expect("a silent tracker costs one wait");
        assert_eq!(reads, [Err(offline()), Ok(1), Err(offline()), Err(offline())]);
    }

    #[test]
    fn a_ticket_that_an_agent_asks_for_is_a_key_or_a_link_of_the_tracker() {
        let key = |asked: &str| key_of(asked, "https://tracker.test").map_err(|refusal| refusal.detail);
        assert_eq!(key("shop-15").as_deref(), Ok("SHOP-15"));
        assert_eq!(key("https://tracker.test/browse/SHOP-15").as_deref(), Ok("SHOP-15"));
        assert!(key("https://other.test/browse/SHOP-15").unwrap_err().contains("is not on the tracker"));
        assert!(key("the parent").unwrap_err().contains("is not the key of a ticket"));
    }

    #[test]
    fn a_change_of_the_user_is_silent_and_one_of_another_person_is_told() {
        let mut now = full(fixtures::ticket("t"));
        let event = |field: &str, by: Person, from: &str, to: &str| TicketEvent {
            author: by,
            at: Timestamp(0),
            field: field.to_lowercase(),
            from: from.into(),
            to: to.into(),
        };
        let one = Moved { name: "Status".into(), from: "To do".into(), to: "In review".into() };
        let line = |now: &FullTicket, one: &Moved, by: Person, left| {
            let other = event("resolution", who("heron", "Heron"), &one.from, &one.to);
            line_of(one, now, &[event(&one.name, by, &one.from, &one.to), other], (left, Some("Merged")))
        };
        let (wren, juniper) = (|| who("wren", "Wren"), || who("juniper", "Juniper"));
        assert_eq!(line(&now, &one, wren(), false), None);
        let (text, is_end) = line(&now, &one, juniper(), false).expect("another person moved it");
        assert!(text.starts_with("- Status: In review, set by Juniper on ") && !is_end, "{text}");
        assert!(text.ends_with(". Before: To do."), "{text}");
        let unsigned = line_of(&one, &now, &[], (false, None));
        assert_eq!(unsigned, Some(("- Status: In review. Before: To do.".into(), false)));

        now.ticket.status = TicketStatus { name: "Dropped".into(), stage: TicketStage::Done, ..now.ticket.status };
        let closed = Moved { to: "Dropped".into(), ..one.clone() };
        let (text, is_end) = line(&now, &closed, wren(), false).expect("the work can stop");
        assert!(text.contains("The ticket is closed now") && is_end, "{text}");
        let merged = Moved { to: "Merged".into(), ..one };
        assert_eq!(line(&now, &merged, wren(), false), None, "the app closes the ticket after the merge");

        now.ticket.assignee = Some(juniper());
        let given = Moved { name: "Assignee".into(), from: "Wren".into(), to: "Juniper".into() };
        let (text, is_end) = line(&now, &given, wren(), true).expect("the ticket has another owner");
        assert!(text.contains("Assignee: Juniper, set by Wren (the user) on ") && is_end, "{text}");
        assert!(text.contains("does not belong to the user any more"), "{text}");
    }

    #[test]
    fn a_file_of_a_ticket_cannot_leave_its_folder_or_take_a_name_that_claude_code_obeys() {
        let url = || "https://tracker.test/content/42".to_string();
        let file = |name: &str| TicketFile { name: name.into(), bytes: 1, url: url() };
        assert_eq!(name_of(&file("../../CLAUDE.md")), "42-.._.._CLAUDE.md");
        assert_eq!(name_of(&file("CLAUDE.md")), "42-CLAUDE.md");
        assert_eq!(name_of(&file("a b\n.png")), "42-a_b_.png");
        let long = name_of(&file(&format!("{}.png", "é".repeat(300))));
        assert!(long.chars().count() < 100 && long.ends_with(".png"), "{long}");
    }
}
