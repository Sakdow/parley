#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::*;
use fake_jira::{BoardSpec, Effect, FakeJira, Fault, SprintSpec, TicketSpec, demo};
use protocol::{RefusalCode, Sprint, SprintState, TicketStage, TicketStatus, TrackerBoard};
use tracker::{
    Address, Jira, Token, Tracker, TrackerError, connect, parse_link, ticket_id,
    watch::{Search, changed},
};

#[tokio::test]
async fn the_user_and_the_fields_are_asked_one_time() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    assert_eq!(tracker.me().await.unwrap(), person(ME));
    tracker.search(&shop()).await.unwrap();
    tracker.ticket("SHOP-1").await.unwrap();
    tracker.search(&shop()).await.unwrap();
    let requests = server.requests();
    let count = |path: &str| requests.iter().filter(|r| r.ends_with(path)).count();
    assert_eq!((count("/myself"), count("/field"), count("/search/jql")), (1, 1, 2));
}

#[tokio::test]
async fn a_wrong_address_or_an_empty_account_is_refused_before_a_request() {
    let address = |url: &str, email: &str| Address { url: url.into(), email: email.into(), owner_field: None };
    let token = Token::new("secret");
    for (address, token) in [
        (address("tracker.test", "a@tracker.test"), &token),
        (address("https://tracker.test", " "), &token),
        (address("https://tracker.test", "a@tracker.test"), &Token::new("")),
    ] {
        let error = connect(&address, token).err().unwrap();
        assert_eq!(error.code(), RefusalCode::Invalid, "{error}");
    }
    let tracker = connect(&address("https://tracker.test/", "a@tracker.test"), &token).unwrap();
    assert_eq!(tracker.base(), "https://tracker.test");
    let shown = format!("{:?}", Jira::new(&address("https://tracker.test", "a@tracker.test"), &token).unwrap());
    assert!(!shown.contains("secret") && !shown.contains("tracker.test"), "{shown}");
}

#[tokio::test]
async fn a_wrong_token_is_never_an_empty_list() {
    let server = two_tickets().start().await.unwrap();
    assert_eq!(client_of(&server, "Nobody").search(&shop()).await, Err(TrackerError::Unauthorized));

    let tracker = client(&server);
    assert_eq!(tracker.search(&shop()).await.unwrap().tickets.len(), 2);
    server.revoke(ME);
    let error = tracker.search(&shop()).await.unwrap_err();
    assert_eq!((error.code(), error), (RefusalCode::NotConfigured, TrackerError::Unauthorized));
    assert_eq!(tracker.ticket("SHOP-1").await, Err(TrackerError::Unauthorized), "Jira answers 404 here");
}

#[tokio::test]
async fn a_ticket_has_all_its_parts() {
    let server = demo::builder().start().await.unwrap();
    let ticket = client(&server).ticket("SHOP-12").await.unwrap();
    assert_eq!(ticket.id, ticket_id(server.url(), "SHOP-12"));
    assert_eq!((ticket.key.as_str(), ticket.url.as_str()), ("SHOP-12", server.ticket_url("SHOP-12").as_str()));
    assert_eq!((ticket.kind.as_str(), ticket.status.name.as_str()), ("Bug", "In Progress"));
    assert_eq!((ticket.status.stage, ticket.priority.as_deref()), (TicketStage::Doing, Some("High")));
    assert_eq!((ticket.owner, ticket.assignee), (Some(person("Heron")), Some(person(ME))));
    assert_eq!((ticket.reporter, ticket.mine), (Some(person("Juniper")), true));
    assert_eq!((ticket.labels, ticket.versions), (vec!["payments".to_string()], vec!["2.4".to_string()]));
    assert_eq!((ticket.points.as_deref(), ticket.due.as_deref()), (Some("3"), Some("2027-01-08")));
    let sprint = ticket.sprint.unwrap();
    assert_eq!((sprint.name.as_str(), sprint.state), (demo::SPRINTS[0], SprintState::Active));
    let [link] = &ticket.links[..] else { panic!("{:?}", ticket.links) };
    assert_eq!((link.how.as_str(), link.ticket.key.as_str()), ("blocks", "SHOP-15"));
    assert_eq!(link.ticket.status.stage, TicketStage::Todo);
    let files: Vec<_> = ticket.files.iter().map(|f| (f.name.as_str(), f.bytes)).collect();
    assert_eq!(files, [("timeout.png", 48_213), ("capture.log", 9_120)]);
    assert!(ticket.files[0].url.starts_with(server.url()));
    assert_eq!((ticket.comments, ticket.resolution), (3, None));
    assert!(ticket.created_at < ticket.updated_at);
    assert!(ticket.body.contains("### Expected\n\n- `capture` tries again 2 times"), "{}", ticket.body);
    assert!(ticket.body.ends_with("```text\nPOST /capture 504 after 30000 ms\norder A-1001 stays unpaid\n```"));
}

#[tokio::test]
async fn the_files_of_a_ticket_come_whole() {
    let server = demo::builder().start().await.unwrap();
    let tracker = client_of(&server, demo::ME);
    let files = tracker.ticket("SHOP-12").await.unwrap().files;
    assert_eq!(files.len(), 2);
    for file in &files {
        assert_eq!(tracker.file(&file.url).await.unwrap().len() as u64, file.bytes, "{}", file.name);
    }
    let gone = files[0].url.replace("content/", "content/9");
    assert_eq!(tracker.file(&gone).await.unwrap_err().code(), RefusalCode::NotFound);
    let requests = server.requests().len();
    assert!(tracker.file("https://files.test/secret.png").await.is_err(), "the token never goes to another address");
    assert_eq!(server.requests().len(), requests);
}

#[tokio::test]
async fn a_ticket_shows_its_family() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let (parent, child) = (tracker.ticket("SHOP-1").await.unwrap(), tracker.ticket("shop-2").await.unwrap());
    assert_eq!(parent.children.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(), ["SHOP-2"]);
    assert_eq!(child.parent.map(|p| (p.key, p.title)), Some(("SHOP-1".into(), "A bug".into())));
    assert_eq!((child.mine, child.sprint, child.owner, child.points), (false, None, None, None));
}

#[tokio::test]
async fn the_demonstration_search_gives_the_projects_and_the_tickets_of_the_user() {
    let server = demo::builder().start().await.unwrap();
    let tracker = client(&server);
    let keys = |tickets: Vec<protocol::Ticket>| {
        let mut keys: Vec<_> = tickets.into_iter().map(|t| t.key).collect();
        keys.sort();
        keys.join(" ")
    };
    let shop = tracker.search(&shop()).await.unwrap().tickets;
    assert!(shop.windows(2).all(|two| two[0].created_at >= two[1].created_at));
    let expected = "OPS-7 SHOP-12 SHOP-14 SHOP-15 SHOP-16 SHOP-17 SHOP-18 SHOP-19 SHOP-20 SHOP-21 SHOP-9";
    assert_eq!(keys(shop), expected, "SHOP-3 ended too long ago, and OPS-7 is of the user");
    let payments = Search::new(&["SHOP".into()], Some("labels = payments ORDER BY key"));
    let mine = "OPS-7 SHOP-12 SHOP-14 SHOP-17 SHOP-18 SHOP-9";
    assert_eq!(keys(tracker.search(&payments).await.unwrap().tickets), mine.replace("SHOP-17", "SHOP-15 SHOP-17"));
    let own = tracker.search(&Search::new(&[], None)).await.unwrap().tickets;
    assert_eq!(keys(own), mine.replace("SHOP-9", "SHOP-20 SHOP-9"), "the user watches SHOP-20");
}

#[tokio::test]
async fn a_search_reads_all_its_pages() {
    let tickets = (1..=45).map(|n| TicketSpec::new(&format!("SHOP-{n}"), "A ticket").age_hours(n).assignee(ME));
    let server = tickets.fold(FakeJira::builder().page(20), |all, t| all.ticket(t)).start().await.unwrap();
    let found = client(&server).search(&shop()).await.unwrap().tickets;
    assert_eq!((found.len(), found[0].key.as_str(), found[44].key.as_str()), (45, "SHOP-1", "SHOP-45"));
    assert_eq!(server.requests().iter().filter(|r| r.ends_with("/search/jql")).count(), 3);
}

/// The fake server gives two tickets at a time, so the app stops after 40.
#[tokio::test]
async fn a_search_that_is_too_long_says_so_and_still_has_the_tickets_of_the_user() {
    let spec = |n: usize| {
        let spec = TicketSpec::new(&format!("SHOP-{n}"), "A ticket").age_hours(n as i64);
        if n > 48 { spec.assignee(ME) } else { spec }
    };
    let server = (1..=50).map(spec).fold(FakeJira::builder().person(ME).page(2), |all, t| all.ticket(t));
    let server = server.start().await.unwrap();
    let found = client(&server).search(&shop()).await.unwrap();
    let keys: Vec<&str> = found.tickets.iter().map(|ticket| ticket.key.as_str()).collect();
    assert_eq!((found.is_cut, keys.len()), (true, 42));
    assert_eq!((keys[39], &keys[40..]), ("SHOP-40", &["SHOP-49", "SHOP-50"][..]));
}

#[tokio::test]
async fn a_page_that_is_too_long_keeps_the_newest_parts_and_says_what_is_missing() {
    let mut spec = TicketSpec::new("SHOP-1", "A long story");
    for index in 0..25 {
        spec = spec.say("Heron", &format!("Comment {index}")).change("Heron", "priority", "", &index.to_string());
    }
    let spec = spec.say_with("Juniper", "Strange", serde_json::json!({ "created": null }));
    let server = FakeJira::builder().person(ME).ticket(spec).page(1).start().await.unwrap();
    let page = client(&server).page("SHOP-1").await.unwrap();
    assert_eq!((page.comments[0].body.as_str(), page.comments[18].body.as_str()), ("Comment 6", "Comment 24"));
    assert_eq!((page.events[0].to.as_str(), page.events[18].to.as_str()), ("6", "24"));
    let missing =
        ["6 older comments not shown", "1 comment in an unknown format not shown", "6 older changes not shown"];
    assert_eq!(page.missing, missing);
}

#[tokio::test]
async fn a_refused_query_shows_the_sentence_of_jira() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let error = tracker.search(&Search::new(&["NONE".into()], None)).await.unwrap_err();
    let expected = "The value 'NONE' does not exist for the field 'project'.";
    assert_eq!((error.code(), error), (RefusalCode::Failed, TrackerError::Refused(expected.into())));
}

#[tokio::test]
async fn a_page_has_the_comments_the_history_and_the_moves() {
    let server = demo::builder().start().await.unwrap();
    let page = client(&server).page("SHOP-12").await.unwrap();
    let said: Vec<_> = page.comments.iter().map(|c| (c.author.name.as_str(), c.mine)).collect();
    assert_eq!(said, [("Juniper", false), ("Heron", false), (ME, true)]);
    let two_parts = "The provider accepts the same capture only one time.\n\nA second try never charges twice.";
    assert_eq!(page.comments[1].body, two_parts);
    assert!(page.comments.windows(2).all(|two| two[0].at < two[1].at));
    let events: Vec<_> = page.events.iter().map(|e| [&e.field, &e.from, &e.to].map(String::as_str)).collect();
    assert_eq!(events, [["priority", "Medium", "High"], ["assignee", "", ME], ["status", "To Do", "In Progress"]]);
    let moves: Vec<_> = page.moves.iter().map(|m| (m.to.name.as_str(), m.to.stage, m.resolutions.len())).collect();
    assert_eq!(moves, [("To Do", TicketStage::Todo, 0), ("Done", TicketStage::Done, 3)]);
}

#[tokio::test]
async fn a_long_conversation_and_a_long_history_are_read_to_the_end() {
    let mut spec = TicketSpec::new("SHOP-1", "A long story").change("", "Rank", "", "1");
    for index in 0..25 {
        spec = spec.say("Heron", &format!("Comment {index}")).change("Heron", "priority", "Low", "High");
    }
    let server = FakeJira::builder().person(ME).ticket(spec).page(10).start().await.unwrap();
    let tracker = client(&server);
    let page = tracker.page("SHOP-1").await.unwrap();
    assert_eq!((page.comments.len(), page.events.len()), (25, 26));
    assert_eq!((page.comments[0].body.as_str(), page.comments[24].body.as_str()), ("Comment 0", "Comment 24"));
    assert_eq!(page.events[0].author.name, "Automation");
    assert_eq!(tracker.ticket("SHOP-1").await.unwrap().comments, 25, "a search holds only a part of the comments");
}

#[tokio::test]
async fn only_the_people_who_can_have_the_ticket_come() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    assert_eq!(tracker.people("SHOP-1", " her").await.unwrap(), [person("Heron")]);
    let mut all: Vec<_> = tracker.people("SHOP-1", "").await.unwrap().into_iter().map(|p| p.name).collect();
    all.sort();
    assert_eq!(all, ["Heron", "Juniper", ME], "an app and a closed account are not people");
    assert_eq!(tracker.people("SHOP-404", "a").await, Err(TrackerError::NotFound));
}

#[tokio::test]
async fn a_read_tries_again_after_an_error_of_the_server_and_after_a_silence() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    server.fail(Fault::new("POST", "/search", Effect::Status(502, String::new())).times(2));
    assert_eq!(tracker.search(&shop()).await.unwrap().tickets.len(), 2);
    server.fail(Fault::new("GET", "/issue", Effect::Silent));
    assert_eq!(tracker.ticket("SHOP-1").await.unwrap().key, "SHOP-1");
    server.fail(Fault::new("POST", "/search", Effect::Status(503, String::new())).times(3));
    assert_eq!(tracker.search(&shop()).await, Err(TrackerError::Broken(503)));
}

#[tokio::test]
async fn too_many_requests_do_not_make_one_more() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    tracker.ticket("SHOP-1").await.unwrap();
    server.forget_requests();
    server.fail(Fault::new("GET", "/issue", Effect::Status(429, "Rate limit exceeded".into())));
    assert_eq!(tracker.ticket("SHOP-1").await, Err(TrackerError::Broken(429)));
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn each_error_of_a_read_says_what_happened() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    assert_eq!(tracker.ticket("SHOP-404").await, Err(TrackerError::NotFound));
    assert_eq!(tracker.page("SHOP-404").await, Err(TrackerError::NotFound));
    server.fail(Fault::new("GET", "/issue", Effect::Status(403, "Not for you.".into())));
    let error = tracker.ticket("SHOP-1").await.unwrap_err();
    assert_eq!((error.code(), error), (RefusalCode::NotConfigured, TrackerError::Forbidden("Not for you.".into())));
    server.fail(Fault::new("POST", "/search", Effect::Redirect("https://other.test/".into())));
    assert_eq!(tracker.search(&shop()).await, Err(TrackerError::Moved), "a redirect turns the search into a GET");

    let url = server.url().to_string();
    drop(server);
    let error = tracker.ticket("SHOP-1").await.unwrap_err();
    assert!(matches!(error, TrackerError::Offline(_)), "{error}");
    assert_eq!(error.code(), RefusalCode::Offline);
    assert!(!error.to_string().contains(url.trim_start_matches("http://")), "{error}");
}

#[tokio::test]
async fn an_address_that_is_not_jira_says_it() {
    let server = two_tickets().start().await.unwrap();
    server.fail(Fault::new("GET", "/myself", Effect::Status(404, String::new())));
    let error = client(&server).me().await.unwrap_err();
    assert_eq!(
        (error.code(), error.to_string().as_str()),
        (RefusalCode::Invalid, "There is no Jira Cloud at this address.")
    );
}

#[tokio::test]
async fn a_tracker_without_the_field_of_the_owner_still_works() {
    let server = two_tickets().start().await.unwrap();
    for name in [None, Some("Nothing"), Some("Team name")] {
        assert_eq!(client_with(&server, ME, name).ticket("SHOP-1").await.unwrap().owner, None, "{name:?}");
    }
    let by_id = client_with(&server, ME, Some(fake_jira::OWNER)).ticket("SHOP-1").await.unwrap();
    assert_eq!(by_id.owner, Some(person("Heron")));
}

#[tokio::test]
async fn two_reads_give_what_moved() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let mut known = changed(&[], tracker.search(&shop()).await.unwrap().tickets).changed;
    assert_eq!(changed(&known, tracker.search(&shop()).await.unwrap().tickets), Default::default(), "nothing moved");
    known.iter_mut().for_each(|t| t.pinned = true);

    server.say("SHOP-1", "Juniper", "It came back.");
    server.remove("SHOP-2");
    let link = parse_link(&server.ticket_url("SHOP-2")).unwrap();
    assert!(link.is_on(tracker.base()));
    let changes = changed(&known, tracker.search(&shop()).await.unwrap().tickets);
    assert_eq!(changes.gone, [ticket_id(tracker.base(), &link.key)]);
    let [one] = &changes.changed[..] else { panic!("{:?}", changes.changed) };
    assert_eq!((one.key.as_str(), one.comments, one.pinned), ("SHOP-1", 1, true));
}

#[tokio::test]
async fn each_status_of_a_project_comes_one_time() {
    let server = two_tickets().start().await.unwrap();
    let tracker = client(&server);
    let names = |all: Vec<TicketStatus>| all.into_iter().map(|one| (one.name, one.stage)).collect::<Vec<_>>();
    let all = [
        ("To Do", TicketStage::Todo),
        ("In Progress", TicketStage::Doing),
        ("In Review", TicketStage::Doing),
        ("Done", TicketStage::Done),
    ];
    assert_eq!(names(tracker.statuses("SHOP").await.unwrap()), all.map(|(name, stage)| (name.to_string(), stage)));
    assert_eq!(tracker.statuses("NOWHERE").await, Err(TrackerError::NotFound));
}

#[tokio::test]
async fn a_team_is_found_by_the_name_of_its_board() {
    let server = demo::builder().start().await.unwrap();
    let tracker = client(&server);
    let names =
        |boards: Vec<TrackerBoard>| boards.into_iter().map(|b| (b.id, b.name, b.has_sprints)).collect::<Vec<_>>();
    let (team, support) = ((1, "Shop team".to_string(), true), (2, "Shop support".to_string(), false));
    assert_eq!(names(tracker.boards("").await.unwrap()), [team.clone(), support]);
    assert_eq!(names(tracker.boards(" TEAM ").await.unwrap()), [team]);
    assert!(tracker.boards("nobody").await.unwrap().is_empty());
    assert_eq!(tracker.boards("team").await.unwrap()[0].place, "Shop");
}

#[tokio::test]
async fn a_board_gives_its_open_sprints_before_the_next_ones() {
    let names = ["Next 1", "Open 1", "Next 2", "Open 2", "Next 3", "Old"];
    let sprints = names.map(|name| match name.split_once(' ') {
        Some(("Open", _)) => SprintSpec::active(name),
        Some(_) => SprintSpec::future(name),
        None => SprintSpec::closed(name, 3),
    });
    let board = names.iter().fold(BoardSpec::scrum("Shop team"), |board, name| board.sprint(name));
    let builder = sprints.into_iter().fold(FakeJira::builder().person(ME).board(board), |all, one| all.sprint(one));
    let server = builder.board(BoardSpec::kanban("Support")).board(BoardSpec::scrum("New")).start().await.unwrap();
    let tracker = client(&server);

    let sprints = tracker.sprints(1).await.unwrap().unwrap();
    let found: Vec<_> = sprints.iter().map(|one| (one.id, one.name.as_str())).collect();
    assert_eq!(found, [(Some(2), "Open 1"), (Some(4), "Open 2"), (Some(1), "Next 1"), (Some(3), "Next 2")]);
    let days = |one: &Sprint| one.ends.unwrap().since(one.starts.unwrap()).as_secs() / 86_400;
    assert_eq!(sprints.iter().map(days).collect::<Vec<_>>(), [14; 4]);

    assert_eq!(tracker.sprints(2).await, Ok(None), "a Kanban board has no sprint");
    assert_eq!(tracker.sprints(3).await, Ok(Some(Vec::new())));
    let error = tracker.sprints(9).await.unwrap_err();
    assert_eq!((error.code(), error), (RefusalCode::NotFound, TrackerError::NoBoard));
    server.fail(Fault::new("GET", "/board", Effect::Status(403, "Not for you.".into())));
    assert_eq!(tracker.sprints(1).await, Err(TrackerError::Forbidden("Not for you.".into())));
}

#[tokio::test]
async fn the_tickets_of_a_sprint_come_from_any_project_with_their_end() {
    let server = FakeJira::builder()
        .sprint(SprintSpec::active("Sprint 1"))
        .sprint(SprintSpec::future("Sprint 2"))
        .ticket(TicketSpec::new("SHOP-1", "Mine").assignee(ME))
        .ticket(TicketSpec::new("OPS-1", "In the sprint").assignee("Heron").sprint("Sprint 1"))
        .ticket(TicketSpec::new("OPS-2", "Over").status("Done").sprint("Sprint 1").age_hours(24 * 90))
        .ticket(TicketSpec::new("OPS-3", "Next").sprint("Sprint 2"))
        .ticket(TicketSpec::new("OPS-4", "Free"))
        .start()
        .await
        .unwrap();
    let tracker = client(&server);
    let keys = |found: tracker::Followed| {
        let mut keys: Vec<_> = found.tickets.into_iter().map(|ticket| ticket.key).collect();
        keys.sort();
        keys.join(" ")
    };
    let search = |ids: &[u64]| Search::new(&[], None).sprints(ids.iter().copied());
    assert_eq!(keys(tracker.search(&search(&[1])).await.unwrap()), "OPS-1 OPS-2 SHOP-1");
    assert_eq!(keys(tracker.search(&search(&[1, 2])).await.unwrap()), "OPS-1 OPS-2 OPS-3 SHOP-1");
    let error = tracker.search(&search(&[7])).await.unwrap_err();
    assert!(matches!(error, TrackerError::Refused(_)), "{error}");
}
