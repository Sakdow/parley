//! The whole read of one ticket: all that it says, and the name of each part that did not come.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::*;
use fake_jira::{Effect, FakeJira, Fault, TicketSpec, only_role};
use serde_json::json;
use std::time::Duration;
use tokio::time::Instant;
use tracker::{FullTicket, LinkedPage, Tracker, TrackerError};

fn document(text: &str) -> serde_json::Value {
    tracker::adf::to_document(text)
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(20)
}

fn rich() -> TicketSpec {
    TicketSpec::new("SHOP-1", "The total is wrong")
        .kind("Bug")
        .assignee(ME)
        .owner("Heron")
        .points(3.0)
        .environment("Production, in Europe only")
        .spent(json!({ "originalEstimate": "3d", "timeSpent": "2d", "remainingEstimate": "0m" }))
        .log(json!({ "startAt": 0, "maxResults": 20, "total": 2, "worklogs": [
            { "author": { "displayName": "Heron" }, "started": "2027-01-04T09:00:00.000+0100", "timeSpent": "2h" },
            { "author": { "displayName": "Heron" }, "started": "2027-01-05T09:00:00.000+0100", "timeSpent": "1d",
              "comment": document("The provider rounds each line.") },
        ] }))
        .component("Cart")
        .component("Payment")
        .affects("2.3")
        .text_field("Acceptance criteria", "The total has the discount.\n\nThe invoice has the same total.")
        .field("Region", "cascadingselect", json!({ "value": "Europe", "child": { "value": "France" } }))
        .field("Tester", "userpicker", json!({ "accountId": "712020:sorrel", "displayName": "Sorrel" }))
        .field("Assets", "com.atlassian.jira.plugins.cmdb:cmdb-object-cftype", json!([{ "objectId": "9" }]))
        .page("mentioned in", "The rules of the discount", "https://wiki.test/pages/1")
        .say("Heron", "It fails with two lines.")
        .say_with("Juniper", "The customer is Acme.", only_role("Developers"))
        .say_with("Juniper", "Wait for the contract.", json!({ "jsdPublic": false }))
}

async fn start(spec: TicketSpec) -> FakeJira {
    FakeJira::builder().person(ME).ticket(spec).start().await.unwrap()
}

/// The missing parts of a ticket when these requests fail.
async fn read_with(server: &FakeJira, fault: Fault) -> FullTicket {
    server.fail(fault.times(100));
    client(server).full("SHOP-1", soon()).await.unwrap()
}

#[tokio::test]
async fn a_full_ticket_has_each_field_that_a_person_reads_with_its_name() {
    let server = start(rich()).await;
    let tracker = client(&server);
    let full = tracker.full("SHOP-1", soon()).await.unwrap();
    assert_eq!(full.ticket, tracker.ticket("SHOP-1").await.unwrap(), "the app keeps the same ticket from both");
    assert_eq!(full.me, Some(person(ME).id));
    let fields = full.fields.unwrap();
    let fields: Vec<(&str, &str)> = fields.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
    let expected = [
        ("Environment", "Production, in Europe only"),
        ("Components", "Cart, Payment"),
        ("Affects versions", "2.3"),
        ("Time tracking", "3d estimated, 2d spent"),
        ("Log Work", "Heron, 2027-01-05, 1d: The provider rounds each line."),
        ("Acceptance criteria", "The total has the discount.\n\nThe invoice has the same total."),
        ("Region", "Europe / France"),
        ("Tester", "Sorrel"),
    ];
    assert_eq!(fields, expected, "no rank, no development panel and no field that the ticket already has");
    let page = LinkedPage {
        how: "mentioned in".into(),
        title: "The rules of the discount".into(),
        url: "https://wiki.test/pages/1".into(),
        about: String::new(),
    };
    assert_eq!((full.pages, full.under), (Some(vec![page]), Some(Vec::new())));
    let limits: Vec<_> = full.comments.unwrap().into_iter().map(|comment| comment.only_for).collect();
    assert_eq!(limits, [None, Some("the role Developers".into()), Some("the team, not the customer".into())]);
    let why = "the app does not understand their format: Assets";
    assert_eq!(full.missing, [("1 field of SHOP-1".to_string(), why.to_string())]);
}

#[tokio::test]
async fn a_field_with_several_owners_shows_all_of_them() {
    let spec = TicketSpec::new("SHOP-1", "A task").owner("Heron").owner("Juniper");
    let server = FakeJira::builder().person(ME).many_owners().ticket(spec).start().await.unwrap();
    let full = client(&server).full("SHOP-1", soon()).await.unwrap();
    assert_eq!(full.ticket.owner, Some(person("Heron")));
    assert_eq!(full.fields.unwrap(), [("Owner".to_string(), "Heron, Juniper".to_string())]);
}

#[tokio::test]
async fn an_epic_has_all_its_tickets() {
    let children =
        (2..=26).map(|n| TicketSpec::new(&format!("SHOP-{n}"), "A part").parent("SHOP-1").age_hours(100 - n));
    let start = FakeJira::builder().person(ME).page(10).ticket(TicketSpec::new("SHOP-1", "The cart").kind("Epic"));
    let server = children.fold(start, |all, ticket| all.ticket(ticket)).start().await.unwrap();
    let full = client(&server).full("SHOP-1", soon()).await.unwrap();
    let keys: Vec<String> = full.under.unwrap().into_iter().map(|ticket| ticket.key).collect();
    assert_eq!((keys.len(), keys[0].as_str(), keys[24].as_str()), (25, "SHOP-2", "SHOP-26"));
    assert_eq!((full.ticket.children, full.missing), (Vec::new(), Vec::new()));

    server.forget_requests();
    client(&server).full("SHOP-2", soon()).await.unwrap();
    let requests = server.requests().join("\n");
    assert!(!requests.contains("/search") && !requests.contains("changelog") && !requests.contains("transitions"));
}

#[tokio::test]
async fn a_part_that_fails_hides_no_other_part() {
    let refused = || Effect::Status(403, "No right.".into());
    let why = "The tracker does not permit this to your account. No right.";
    let missing = |full: &FullTicket| {
        full.missing.iter().filter(|(part, _)| !part.contains("field")).cloned().collect::<Vec<_>>()
    };

    let server = start(rich()).await;
    let full = read_with(&server, Fault::new("GET", "/comment", refused())).await;
    assert_eq!(missing(&full), [("The comments of SHOP-1".to_string(), why.to_string())]);
    assert_eq!((full.comments, full.pages.unwrap().len(), full.fields.unwrap().len()), (None, 1, 8));

    let server = start(rich()).await;
    let full = read_with(&server, Fault::new("GET", "/remotelink", refused())).await;
    assert_eq!(missing(&full), [("The pages that SHOP-1 links to".to_string(), why.to_string())]);
    assert_eq!((full.comments.unwrap().len(), full.pages), (3, None));

    let server = start(rich()).await;
    let full = read_with(&server, Fault::new("GET", "/changelog", refused())).await;
    assert_eq!((missing(&full), full.comments.unwrap().len()), (Vec::new(), 3), "the history is another question");

    let server = start(rich().kind("Epic")).await;
    let full = read_with(&server, Fault::new("POST", "/search", refused())).await;
    assert_eq!(missing(&full), [("The tickets of the epic SHOP-1".to_string(), why.to_string())]);
    assert_eq!((full.under, full.comments.unwrap().len()), (None, 3));
}

#[tokio::test]
async fn the_comments_that_do_not_come_are_counted_and_named() {
    let spec = TicketSpec::new("SHOP-1", "A task")
        .say("Heron", "One")
        .say_with("Juniper", "Two", json!({ "created": null }))
        .say("Heron", "Three");
    let server = start(spec).await;
    let full = client(&server).full("SHOP-1", soon()).await.unwrap();
    let said: Vec<String> = full.comments.unwrap().into_iter().map(|comment| comment.body).collect();
    assert_eq!(said, ["One", "Three"]);
    let [(part, why)] = &full.missing[..] else { panic!("{:?}", full.missing) };
    assert_eq!(part, "1 comment of SHOP-1");
    assert!(why.contains(&format!("{}?focusedCommentId=", server.ticket_url("SHOP-1"))), "{why}");
    assert!(why.ends_with(" by Juniper"), "{why}");

    let long = (0..205).fold(TicketSpec::new("SHOP-1", "A task"), |spec, n| spec.say("Heron", &format!("Comment {n}")));
    let server = FakeJira::builder().person(ME).page(10).ticket(long).start().await.unwrap();
    let full = client(&server).full("SHOP-1", soon()).await.unwrap();
    let comments = full.comments.unwrap();
    assert_eq!((comments.len(), comments[199].body.as_str()), (200, "Comment 204"));
    let why = "the app reads the 200 newest ones".to_string();
    assert_eq!(full.missing, [("5 older comments of SHOP-1".to_string(), why)]);
}

#[tokio::test]
async fn a_long_work_log_says_that_it_has_more() {
    let log = json!({ "total": 30, "worklogs": [{ "timeSpent": "1h", "comment": document("First try") }] });
    let server = start(TicketSpec::new("SHOP-1", "A task").log(log)).await;
    let full = client(&server).full("SHOP-1", soon()).await.unwrap();
    assert!(full.fields.unwrap().iter().any(|(name, text)| name == "Log Work" && text.ends_with("1h: First try")));
    let why = "the app reads the oldest ones".to_string();
    assert_eq!(full.missing, [("29 newer work logs of SHOP-1".to_string(), why)]);
}

#[tokio::test]
async fn a_tracker_that_does_not_answer_costs_the_limit_and_no_more() {
    let limit = Duration::from_millis(600);
    let server = start(rich()).await;
    let tracker = client(&server);
    tracker.me().await.unwrap();
    server.fail(Fault::new("GET", "/comment", Effect::Silent).times(100));
    let start_at = Instant::now();
    let full = tracker.full("SHOP-1", start_at + limit).await.unwrap();
    assert!(start_at.elapsed() < limit * 3, "{:?}", start_at.elapsed());
    assert_eq!((full.comments, full.pages.unwrap().len()), (None, 1));
    assert!(full.missing.iter().any(|(part, why)| part.contains("comments") && why.contains("does not answer")));

    server.fail(Fault::new("GET", "/issue", Effect::Silent).times(100));
    let start_at = Instant::now();
    let error = tracker.full("SHOP-1", start_at + limit).await.unwrap_err();
    assert!(matches!(error, TrackerError::Offline(_)), "{error}");
    assert!(start_at.elapsed() < limit * 3, "{:?}", start_at.elapsed());
}
