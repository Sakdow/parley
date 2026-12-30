#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::*;
use fake_jira::{Effect, Fault, OWNER, TicketSpec, account};
use protocol::{RefusalCode, TicketEdit, TicketMove};
use serde_json::json;
use tracker::{Jira, Tracker, TrackerError};

async fn to(tracker: &Jira, key: &str, status: &str) -> TicketMove {
    let moves = tracker.page(key).await.unwrap().moves;
    moves.into_iter().find(|m| m.to.name == status).unwrap()
}

#[tokio::test]
async fn a_move_changes_the_status() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let edit = TicketEdit::Move { to: to(&tracker, "SHOP-2", "In Review").await, resolution: None };
    tracker.edit("SHOP-2", &edit).await.unwrap();
    assert_eq!(server.status("SHOP-2"), Some(("In Review".into(), None)));
    assert_eq!(tracker.ticket("SHOP-2").await.unwrap().status.name, "In Review");
    let events = tracker.page("SHOP-2").await.unwrap().events;
    assert_eq!((events[0].author.clone(), events[0].to.as_str()), (person(ME), "In Review"));
}

#[tokio::test]
async fn a_move_that_asks_for_a_resolution_needs_one() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let done = to(&tracker, "SHOP-1", "Done").await;
    assert_eq!(done.resolutions, ["Fixed", "Won't fix", "Duplicate"]);
    let without = TicketEdit::Move { to: done.clone(), resolution: None };
    let refused = TrackerError::Refused("Resolution is required.".into());
    assert_eq!(tracker.edit("SHOP-1", &without).await, Err(refused));
    let with = TicketEdit::Move { to: done.clone(), resolution: Some("Fixed".into()) };
    tracker.edit("SHOP-1", &with).await.unwrap();
    assert_eq!(server.status("SHOP-1"), Some(("Done".into(), Some("Fixed".into()))));
    let writes = server.writes();
    assert_eq!(
        writes[1].body,
        json!({ "transition": { "id": done.id }, "fields": { "resolution": { "name": "Fixed" } } })
    );

    let error = tracker.edit("SHOP-1", &with).await.unwrap_err();
    assert!(matches!(&error, TrackerError::Refused(text) if text.contains("not valid for this issue")), "{error}");
}

#[tokio::test]
async fn the_assignee_changes_and_goes_away() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    tracker.edit("SHOP-2", &TicketEdit::Assignee(Some(person(ME)))).await.unwrap();
    assert!(tracker.ticket("SHOP-2").await.unwrap().mine);
    tracker.edit("SHOP-2", &TicketEdit::Assignee(None)).await.unwrap();
    assert_eq!(server.assignee("SHOP-2"), None);
    let bodies: Vec<_> = server.writes().into_iter().map(|w| w.body).collect();
    assert_eq!(bodies, [json!({ "accountId": account(ME) }), json!({ "accountId": null })]);
    let error = tracker.edit("SHOP-2", &TicketEdit::Assignee(Some(person("Nobody")))).await;
    assert_eq!(error, Err(TrackerError::Refused("The user does not exist.".into())));
}

#[tokio::test]
async fn the_owner_goes_in_a_field_of_one_person() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    tracker.edit("SHOP-1", &TicketEdit::Owner(Some(person("Juniper")))).await.unwrap();
    assert_eq!(tracker.ticket("SHOP-1").await.unwrap().owner, Some(person("Juniper")));
    tracker.edit("SHOP-1", &TicketEdit::Owner(None)).await.unwrap();
    assert_eq!(tracker.ticket("SHOP-1").await.unwrap().owner, None);
    let bodies: Vec<_> = server.writes().into_iter().map(|w| w.body["fields"][OWNER].clone()).collect();
    assert_eq!(bodies, [json!({ "accountId": account("Juniper") }), json!(null)]);
}

#[tokio::test]
async fn a_field_of_several_people_keeps_the_other_owners() {
    let ticket = TicketSpec::new("SHOP-1", "A ticket").owner("Heron").owner("Juniper").owner("Sorrel").watcher(ME);
    let server = fake_jira::FakeJira::builder().ticket(ticket).many_owners().start().await.unwrap();
    let tracker = client(&server);
    assert_eq!(tracker.ticket("SHOP-1").await.unwrap().owner, Some(person("Heron")));
    tracker.edit("SHOP-1", &TicketEdit::Owner(Some(person(ME)))).await.unwrap();
    assert_eq!(server.owners("SHOP-1"), [ME, "Juniper", "Sorrel"]);
    tracker.edit("SHOP-1", &TicketEdit::Owner(Some(person("Sorrel")))).await.unwrap();
    assert_eq!(server.owners("SHOP-1"), ["Sorrel", "Juniper"]);
    tracker.edit("SHOP-1", &TicketEdit::Owner(None)).await.unwrap();
    assert!(server.owners("SHOP-1").is_empty());
}

#[tokio::test]
async fn an_owner_without_a_field_is_refused_before_the_write() {
    let server = two_tickets().start().await.unwrap();
    for name in [None, Some("Team name")] {
        let edit = TicketEdit::Owner(Some(person(ME)));
        let error = client_with(&server, ME, name).edit("SHOP-1", &edit).await.unwrap_err();
        assert_eq!(error.code(), RefusalCode::Invalid);
    }
    assert!(server.writes().is_empty());
}

#[tokio::test]
async fn a_comment_leaves_as_a_document() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let account = account("Heron");
    let text = format!("Hi @[Heron]({account}), see **this**:\n\n- `a`\n- b");
    let sent = tracker.comment("SHOP-1", &text).await.unwrap();
    assert_eq!((sent.author, sent.mine), (person(ME), true));
    assert_eq!(sent.body, "Hi @Heron, see **this**:\n\n- `a`\n- b");
    let (author, document) = server.comments("SHOP-1").remove(0);
    assert_eq!((author.as_str(), &document["type"]), (ME, &json!("doc")));
    let mention = json!({ "type": "mention", "attrs": { "id": account, "text": "@Heron" } });
    assert_eq!(document["content"][0]["content"][1], mention);
    assert_eq!(tracker.page("SHOP-1").await.unwrap().comments[0].id, sent.id);
}

/// The server refuses a document that is out of the schema of Jira.
#[tokio::test]
async fn each_markdown_gives_a_document_that_jira_accepts() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let texts = [
        "# A\n\n## B `c`\n\ntext\n***\n",
        "> # A title in a quote\n>\n> > another quote\n> > - with a list\n>\n> ---",
        "- a\n  > a quote in a list\n- \n- # title\n- ```\n  code\n  ```\n-\n  1. deep\n     - deeper",
        "**bold `code` _em **again**_** ~~x~~ [a `b` **c**](https://a.test) [![x](y)](z)",
        "```\n```\n\n    indented\n\n<div>\nhtml\n</div>\n\n[x]: https://a.test\n",
        "| a | b |\n|---|---|\n| 1 | 2 |",
        "a\\\nb  \nc\n![](x)\n[](y)",
        ">\n",
        "@[](x) @[a](b) @@[c](d)",
    ];
    for text in texts {
        tracker.comment("SHOP-1", text).await.unwrap_or_else(|error| panic!("{text}\n{error}"));
    }
    assert_eq!(server.comments("SHOP-1").len(), texts.len());
}

#[tokio::test]
async fn an_empty_comment_does_not_leave() {
    let server = two_tickets().start().await.unwrap();
    for text in ["", " \n "] {
        assert_eq!(client(&server).comment("SHOP-1", text).await.unwrap_err().code(), RefusalCode::Invalid);
    }
    assert!(server.writes().is_empty());
}

#[tokio::test]
async fn a_write_without_an_answer_is_unsure_and_happens_one_time() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    server.fail(Fault::new("POST", "/comment", Effect::Lost));
    let error = tracker.comment("SHOP-1", "One time").await.unwrap_err();
    assert!(matches!(error, TrackerError::Unsure(_)), "{error}");
    assert_eq!(error.code(), RefusalCode::Offline);
    assert_eq!((server.writes().len(), server.comments("SHOP-1").len()), (1, 1));

    server.fail(Fault::new("PUT", "/assignee", Effect::Status(504, String::new())));
    let edit = TicketEdit::Assignee(None);
    assert_eq!(tracker.edit("SHOP-1", &edit).await, Err(TrackerError::Unsure("status 504".into())));
    server.fail(Fault::new("PUT", "/assignee", Effect::Status(500, String::new())));
    assert_eq!(tracker.edit("SHOP-1", &edit).await, Err(TrackerError::Broken(500)));
    assert_eq!(server.writes().len(), 3, "no write tries again");
    assert_eq!(server.assignee("SHOP-1").as_deref(), Some(ME));
}

#[tokio::test]
async fn a_write_never_follows_a_redirect() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let other = two_tickets().start().await.unwrap();
    let target = format!("{}/rest/api/3/issue/SHOP-1/comment", other.url());
    server.fail(Fault::new("POST", "/comment", Effect::Redirect(target)));
    assert_eq!(tracker.comment("SHOP-1", "Here").await, Err(TrackerError::Moved));
    assert!(other.requests().is_empty());
}

#[tokio::test]
async fn a_write_to_a_dead_server_never_left() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    drop(server);
    let error = tracker.edit("SHOP-1", &TicketEdit::Assignee(None)).await.unwrap_err();
    assert!(matches!(error, TrackerError::Offline(_)), "{error}");
}

#[tokio::test]
async fn a_ticket_that_is_gone_refuses_each_write() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    assert_eq!(tracker.comment("SHOP-404", "a").await, Err(TrackerError::NotFound));
    for edit in [TicketEdit::Assignee(None), TicketEdit::Owner(None)] {
        assert_eq!(tracker.edit("SHOP-404", &edit).await, Err(TrackerError::NotFound));
    }
}
