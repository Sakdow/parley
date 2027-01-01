mod extra;
mod fields;
mod http;
mod json;

use crate::{
    Address, Followed, FullTicket, LinkedPage, Token, Tracker, TrackerError, adf, limits, link, tracker::Result,
    watch::Search,
};
use async_trait::async_trait;
use fields::Fields;
use http::Http;
use protocol::{
    Person, Sprint, SprintState, Ticket, TicketComment, TicketEdit, TicketEvent, TicketMove, TicketPage, TicketRef,
    TicketStatus, TrackerBoard,
};
use reqwest::{Method, Url};
use serde::de::DeserializeOwned;
use serde_json::{Value, json as object};
use std::{collections::HashSet, time::Duration};
use tokio::{sync::OnceCell, time::Instant};

/// The REST API of Jira Cloud, version 3.
pub struct Jira {
    base: String,
    http: Http,
    owner_field: Option<String>,
    me: OnceCell<Person>,
    fields: OnceCell<Fields>,
}

impl std::fmt::Debug for Jira {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jira").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    pub read: Duration,
    pub write: Duration,
    /// The pauses before the second and the third try of a read.
    pub retries: [Duration; 2],
}

impl Default for Timeouts {
    fn default() -> Self {
        Self { connect: limits::CONNECT, read: limits::READ, write: limits::WRITE, retries: limits::RETRIES }
    }
}

impl Jira {
    pub fn new(address: &Address, token: &Token) -> Result<Self> {
        Self::with_timeouts(address, token, Timeouts::default())
    }

    pub fn with_timeouts(address: &Address, token: &Token, timeouts: Timeouts) -> Result<Self> {
        Ok(Self {
            base: link::trimmed(&link::parse_base(&address.url)?),
            http: Http::new(address, token, timeouts)?,
            owner_field: address.owner_field.clone(),
            me: OnceCell::new(),
            fields: OnceCell::new(),
        })
    }

    fn api(&self, parts: &[&str]) -> Result<Url> {
        self.rest(["api", "3"], parts)
    }

    /// The boards have an API of their own.
    fn agile(&self, parts: &[&str]) -> Result<Url> {
        self.rest(["agile", "1.0"], parts)
    }

    fn rest(&self, api: [&str; 2], parts: &[&str]) -> Result<Url> {
        let mut url = link::parse_base(&self.base)?;
        url.path_segments_mut()
            .map_err(|()| TrackerError::Invalid("The address of the tracker is not complete.".into()))?
            .pop_if_empty()
            .push("rest")
            .extend(api)
            .extend(parts);
        Ok(url)
    }

    fn on_ticket(&self, key: &str, parts: &[&str]) -> Result<Url> {
        self.api(&[&["issue", key], parts].concat())
    }

    /// The ids of the custom fields change only when an administrator works on them, so one read is enough.
    async fn fields(&self) -> Result<&Fields> {
        let read = || async {
            let all: Vec<fields::Field> = self.http.get(self.api(&["field"])?).await?.json()?;
            let found = Fields::find(&all, self.owner_field.as_deref());
            if self.owner_field.is_some() && found.owner.is_none() {
                tracing::warn!("the tracker has no field of people with the name of the settings");
            }
            Ok(found)
        };
        self.fields.get_or_try_init(read).await
    }

    /// Reads the comments or the history to the end. A list that is too long loses its oldest items.
    async fn all<T: DeserializeOwned>(&self, url: Url, order: Order) -> Result<List<T>> {
        let (mut items, mut total, mut start) = (Vec::<Value>::new(), 0, 0);
        for _ in 0..limits::MAX_PAGES {
            let mut url = url.clone();
            let pair = [("startAt", (start + items.len()).to_string()), ("maxResults", limits::PAGE.to_string())];
            url.query_pairs_mut().extend_pairs(pair);
            let batch: json::Batch = self.http.get(url).await?.json()?;
            total = batch.total;
            if order == Order::OldestFirst && items.is_empty() && start == 0 {
                // The first page says how long the list is.
                start = total.saturating_sub((limits::MAX_PAGES - 1) * batch.items.len().max(1));
                if start > 0 {
                    continue;
                }
            }
            let empty = batch.items.is_empty();
            items.extend(batch.items);
            if empty || start + items.len() >= total {
                break;
            }
        }
        let left = total.saturating_sub(items.len());
        if left > 0 {
            tracing::warn!(items = items.len(), left, "too many pages, the oldest items are missing");
        }
        Ok(List { left, ..List::of(items) })
    }

    /// From the oldest.
    async fn comments(&self, key: &str) -> Result<List<json::Comment>> {
        let mut url = self.on_ticket(key, &["comment"])?;
        url.query_pairs_mut().append_pair("orderBy", "-created");
        let mut comments: List<json::Comment> = self.all(url, Order::NewestFirst).await?;
        comments.items.reverse();
        comments.strange.reverse();
        Ok(comments)
    }

    /// Adds the tickets of a query that are not in `tickets`, and says whether the query has more.
    async fn found(&self, jql: &str, tickets: &mut Vec<Ticket>) -> Result<bool> {
        let (me, custom) = tokio::try_join!(self.me(), self.fields())?;
        let fields: Vec<&str> = json::SYSTEM.into_iter().chain(custom.ids()).collect();
        let mut body = object!({ "jql": jql, "fields": fields, "maxResults": limits::PAGE });
        let mut keys: HashSet<String> = tickets.iter().map(|ticket| ticket.key.clone()).collect();
        for _ in 0..limits::MAX_PAGES {
            let found: json::Found = self.http.ask(self.api(&["search", "jql"])?, &body).await?.json()?;
            // A ticket that someone makes during the read moves the other ones, and one of them comes two times.
            let new = found.issues.into_iter().filter(|issue| keys.insert(issue.key.clone()));
            tickets.extend(new.map(|issue| issue.into_ticket(&self.base, &me.id, custom)));
            match found.next.filter(|_| !found.last) {
                Some(next) => body["nextPageToken"] = next.into(),
                None => return Ok(false),
            }
        }
        Ok(true)
    }

    async fn pages(&self, key: &str) -> Result<List<json::Remote>> {
        Ok(List::of(self.http.get(self.on_ticket(key, &["remotelink"])?).await?.json()?))
    }

    /// The tickets of an epic, and `true` if it has more.
    async fn under(&self, key: &str) -> Result<(Vec<TicketRef>, bool)> {
        let jql = format!("parent = \"{key}\" ORDER BY created ASC");
        let mut body = object!({ "jql": jql, "fields": ["summary", "status"], "maxResults": limits::PAGE });
        let mut tickets = Vec::new();
        for _ in 0..limits::MAX_PAGES {
            let found: json::Found = self.http.ask(self.api(&["search", "jql"])?, &body).await?.json()?;
            tickets.extend(found.issues.into_iter().map(TicketRef::from));
            match found.next.filter(|_| !found.last) {
                Some(next) => body["nextPageToken"] = next.into(),
                None => return Ok((tickets, false)),
            }
        }
        Ok((tickets, true))
    }

    /// Why some comments are missing, with the page and the author of each one.
    fn strange(&self, key: &str, comments: &[Value]) -> String {
        let one = |comment: &Value| {
            let id = comment["id"].as_str().map_or_else(|| comment["id"].to_string(), String::from);
            let by = comment["author"]["displayName"].as_str().map(|name| format!(" by {name}")).unwrap_or_default();
            format!("{}/browse/{key}?focusedCommentId={id}{by}", self.base)
        };
        let links = comments.iter().map(one).collect::<Vec<_>>().join(", ");
        format!("the app does not understand their format. Open them in the tracker: {links}")
    }

    async fn changes(&self, key: &str) -> Result<List<json::History>> {
        self.all(self.on_ticket(key, &["changelog"])?, Order::OldestFirst).await
    }

    async fn moves(&self, key: &str) -> Result<Vec<TicketMove>> {
        let mut url = self.on_ticket(key, &["transitions"])?;
        url.query_pairs_mut().append_pair("expand", "transitions.fields");
        let answer: json::Transitions = self.http.get(url).await?.json()?;
        Ok(answer.transitions.into_iter().map(TicketMove::from).collect())
    }

    /// A field of one person takes the person. A field of several gets the new owner at the first place, and keeps the
    /// other people. Without an owner, both are empty.
    async fn set_owner(&self, key: &str, owner: Option<&Person>) -> Result<()> {
        let missing = "The settings name no field of people for the owner. Correct the name of the field.";
        let field = self.fields().await?.owner.clone().ok_or_else(|| TrackerError::Invalid(missing.into()))?;
        let account = |id: &str| object!({ "accountId": id });
        let value = match owner {
            None if field.many => object!([]),
            None => Value::Null,
            Some(owner) if field.many => {
                let mut url = self.on_ticket(key, &[])?;
                url.query_pairs_mut().append_pair("fields", &field.id);
                let now = json::people(self.http.get(url).await?.json::<json::Issue>()?.field(&field.id));
                let others = now.iter().skip(1).filter(|person| person.id != owner.id);
                std::iter::once(owner).chain(others).map(|person| account(&person.id)).collect()
            }
            Some(owner) => account(&owner.id),
        };
        let body = object!({ "fields": { field.id: value } });
        self.http.write(Method::PUT, self.on_ticket(key, &[])?, &body).await.map(drop)
    }
}

/// The order in which Jira gives a list.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    NewestFirst,
    OldestFirst,
}

struct List<T> {
    items: Vec<T>,
    /// The items that are not readable. They do not hide the other ones.
    strange: Vec<Value>,
    /// How many items stay in the tracker, because the list is too long.
    left: usize,
}

impl<T: DeserializeOwned> List<T> {
    fn of(all: Vec<Value>) -> Self {
        let mut list = Self { items: Vec::new(), strange: Vec::new(), left: 0 };
        for item in all {
            match T::deserialize(&item) {
                Ok(item) => list.items.push(item),
                Err(error) => {
                    tracing::warn!(%error, "an item of the tracker is not readable");
                    list.strange.push(item);
                }
            }
        }
        list
    }
}

async fn until<T>(by: Instant, read: impl Future<Output = Result<T>>) -> Result<T> {
    let late = |_| Err(TrackerError::Offline("no answer in time".into()));
    tokio::time::timeout_at(by, read).await.unwrap_or_else(late)
}

fn count(number: usize, one: &str) -> String {
    if number == 1 { format!("1 {one}") } else { format!("{number} {one}s") }
}

#[async_trait]
impl Tracker for Jira {
    fn base(&self) -> &str {
        &self.base
    }

    async fn me(&self) -> Result<Person> {
        let read = || async {
            let answer = self.http.get(self.api(&["myself"])?).await.map_err(|error| match error {
                TrackerError::NotFound => TrackerError::Invalid("There is no Jira Cloud at this address.".into()),
                other => other,
            })?;
            Ok(Person::from(answer.json::<json::User>()?))
        };
        self.me.get_or_try_init(read).await.cloned()
    }

    #[tracing::instrument(skip_all, fields(tickets))]
    async fn search(&self, search: &Search) -> Result<Followed> {
        let mut tickets = Vec::new();
        let is_cut = self.found(&search.jql(), &mut tickets).await?;
        if is_cut {
            self.found(&search.first(), &mut tickets).await?;
        }
        tracing::Span::current().record("tickets", tickets.len());
        Ok(Followed { tickets, is_cut })
    }

    #[tracing::instrument(skip_all)]
    async fn ticket(&self, key: &str) -> Result<Ticket> {
        let (me, custom) = tokio::try_join!(self.me(), self.fields())?;
        let fields: Vec<&str> = json::SYSTEM.into_iter().chain(custom.ids()).collect();
        let mut url = self.on_ticket(key, &[])?;
        url.query_pairs_mut().append_pair("fields", &fields.join(","));
        let issue: json::Issue = self.http.get(url).await?.json()?;
        Ok(issue.into_ticket(&self.base, &me.id, custom))
    }

    #[tracing::instrument(skip_all)]
    async fn full(&self, key: &str, by: Instant) -> Result<FullTicket> {
        let mut url = self.on_ticket(key, &[])?;
        url.query_pairs_mut().extend_pairs([("fields", "*all"), ("expand", "names,schema")]);
        let ticket = async {
            let issue = async { self.http.get(url).await?.json::<json::Issue>() };
            let (me, custom, issue) = until(by, async { tokio::try_join!(self.me(), self.fields(), issue) }).await?;
            let under = match issue.is_epic() {
                true => until(by, self.under(&issue.key)).await,
                false => Ok((Vec::new(), false)),
            };
            Ok((me, custom, issue, under))
        };
        // The error of a part never stops the other ones. The error of the ticket does.
        let comments = async { Ok(until(by, self.comments(key)).await) };
        let pages = async { Ok(until(by, self.pages(key)).await) };
        let ((me, custom, issue, under), comments, pages) = tokio::try_join!(ticket, comments, pages)?;

        let mut missing: Vec<(String, String)> = Vec::new();
        let extra = issue.extra(custom);
        if !extra.strange.is_empty() {
            let why = format!("the app does not understand their format: {}", extra.strange.join(", "));
            missing.push((format!("{} of {key}", count(extra.strange.len(), "field")), why));
        }
        if extra.logs_left > 0 {
            let part = format!("{} of {key}", count(extra.logs_left, "newer work log"));
            missing.push((part, "the app reads the oldest ones".into()));
        }
        let comments = match comments {
            Err(error) => {
                missing.push((format!("The comments of {key}"), error.to_string()));
                None
            }
            Ok(List { items, strange, left }) => {
                if left > 0 {
                    let why = format!("the app reads the {} newest ones", items.len() + strange.len());
                    missing.push((format!("{} of {key}", count(left, "older comment")), why));
                }
                if !strange.is_empty() {
                    missing
                        .push((format!("{} of {key}", count(strange.len(), "comment")), self.strange(key, &strange)));
                }
                Some(items.into_iter().map(|comment| comment.into_comment(&me.id)).collect())
            }
        };
        let pages = match pages {
            Err(error) => {
                missing.push((format!("The pages that {key} links to"), error.to_string()));
                None
            }
            Ok(List { items, strange, .. }) => {
                if !strange.is_empty() {
                    let part = format!("{} that {key} links to", count(strange.len(), "page"));
                    missing.push((part, "the app does not understand their format".into()));
                }
                Some(items.into_iter().map(LinkedPage::from).collect())
            }
        };
        let under = match under {
            Err(error) => {
                missing.push((format!("The tickets of the epic {key}"), error.to_string()));
                None
            }
            Ok((under, more)) => {
                if more {
                    let why = format!("the app reads the {} oldest ones", under.len());
                    missing.push((format!("The newest tickets of the epic {key}"), why));
                }
                Some(under)
            }
        };
        let ticket = issue.into_ticket(&self.base, &me.id, custom);
        Ok(FullTicket { ticket, me: Some(me.id), fields: Some(extra.fields), pages, under, comments, missing })
    }

    #[tracing::instrument(skip_all)]
    async fn page(&self, key: &str) -> Result<TicketPage> {
        let (me, comments, history, moves) =
            tokio::try_join!(self.me(), self.comments(key), self.changes(key), self.moves(key))?;
        let none = |number: usize, one: &str| (number > 0).then(|| format!("{} not shown", count(number, one)));
        let parts = [
            none(comments.left, "older comment"),
            none(comments.strange.len(), "comment in an unknown format"),
            none(history.left, "older change"),
            none(history.strange.len(), "change in an unknown format"),
        ];
        Ok(TicketPage {
            comments: comments.items.into_iter().map(|comment| comment.into_comment(&me.id)).collect(),
            events: history.items.into_iter().flat_map(json::History::into_events).collect(),
            moves,
            missing: parts.into_iter().flatten().collect(),
        })
    }

    #[tracing::instrument(skip_all)]
    async fn history(&self, key: &str) -> Result<Vec<TicketEvent>> {
        Ok(self.changes(key).await?.items.into_iter().flat_map(json::History::into_events).collect())
    }

    #[tracing::instrument(skip_all)]
    async fn file(&self, url: &str) -> Result<Vec<u8>> {
        let url = link::parse_base(url)?;
        let base = link::parse_base(&self.base)?;
        if url.origin() != base.origin() {
            return Err(TrackerError::Invalid("The file is not on the address of the tracker.".into()));
        }
        self.http.file(url).await
    }

    #[tracing::instrument(skip_all)]
    async fn people(&self, key: &str, text: &str) -> Result<Vec<Person>> {
        let mut url = self.api(&["user", "assignable", "search"])?;
        let size = limits::PEOPLE.to_string();
        url.query_pairs_mut().extend_pairs([("issueKey", key), ("query", text.trim()), ("maxResults", &size)]);
        let people: Vec<json::User> = self.http.get(url).await?.json()?;
        Ok(people.into_iter().filter(json::User::is_someone).map(Person::from).collect())
    }

    #[tracing::instrument(skip_all)]
    async fn statuses(&self, project: &str) -> Result<Vec<TicketStatus>> {
        let kinds: Vec<json::Kind> = self.http.get(self.api(&["project", project, "statuses"])?).await?.json()?;
        let mut names = HashSet::new();
        let all = kinds.into_iter().flat_map(|kind| kind.statuses).map(TicketStatus::from);
        Ok(all.filter(|status| names.insert(status.name.to_lowercase())).collect())
    }

    #[tracing::instrument(skip_all)]
    async fn boards(&self, text: &str) -> Result<Vec<TrackerBoard>> {
        let mut url = self.agile(&["board"])?;
        url.query_pairs_mut().append_pair("maxResults", &limits::BOARDS.to_string());
        if !text.trim().is_empty() {
            url.query_pairs_mut().append_pair("name", text.trim());
        }
        let found: json::Values<Value> = self.http.get(url).await?.json()?;
        Ok(List::<json::Board>::of(found.values).items.into_iter().map(TrackerBoard::from).collect())
    }

    #[tracing::instrument(skip_all)]
    async fn sprints(&self, board: u64) -> Result<Option<Vec<Sprint>>> {
        let mut url = self.agile(&["board", &board.to_string(), "sprint"])?;
        url.query_pairs_mut().append_pair("state", "active,future");
        let found: json::Values<Value> = match self.http.get(url).await {
            // The request has nothing else that Jira can refuse, and a board without sprints is not an error of the user.
            Err(TrackerError::Refused(_)) => return Ok(None),
            Err(TrackerError::NotFound) => return Err(TrackerError::NoBoard),
            answer => answer?.json()?,
        };
        let all = List::<json::OneSprint>::of(found.values).items.into_iter().map(Sprint::from);
        let (open, next): (Vec<_>, Vec<_>) =
            all.filter(|one| one.state != SprintState::Closed).partition(|one| one.state == SprintState::Active);
        Ok(Some(open.into_iter().chain(next.into_iter().take(limits::NEXT_SPRINTS)).collect()))
    }

    #[tracing::instrument(skip_all)]
    async fn edit(&self, key: &str, edit: &TicketEdit) -> Result<()> {
        match edit {
            TicketEdit::Move { to, resolution } => {
                let mut body = object!({ "transition": { "id": to.id } });
                if let Some(name) = resolution {
                    body["fields"] = object!({ "resolution": { "name": name } });
                }
                self.http.write(Method::POST, self.on_ticket(key, &["transitions"])?, &body).await.map(drop)
            }
            TicketEdit::Assignee(person) => {
                let body = object!({ "accountId": person.as_ref().map(|p| &p.id) });
                self.http.write(Method::PUT, self.on_ticket(key, &["assignee"])?, &body).await.map(drop)
            }
            TicketEdit::Owner(person) => self.set_owner(key, person.as_ref()).await,
        }
    }

    #[tracing::instrument(skip_all)]
    async fn comment(&self, key: &str, markdown: &str) -> Result<TicketComment> {
        if markdown.trim().is_empty() {
            return Err(TrackerError::Invalid("The comment is empty. Write it before you send it.".into()));
        }
        // The user comes first, because nothing can fail between the write and the answer.
        let me = self.me().await?;
        let body = object!({ "body": adf::to_document(markdown) });
        let answer = self.http.write(Method::POST, self.on_ticket(key, &["comment"])?, &body).await?;
        let comment: json::Comment = answer.json().map_err(|e| TrackerError::Unsure(e.to_string()))?;
        Ok(comment.into_comment(&me.id))
    }
}
