#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use fake_jira::{Effect, FakeJira, Fault, OWNER, TicketSpec, account, demo, email, token};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    time::Duration,
};

const ME: &str = "Wren";

fn call(server: &FakeJira, method: Method, path: &str) -> RequestBuilder {
    let url = format!("{}/rest/api/3{path}", server.url());
    Client::new().request(method, url).basic_auth(email(ME), Some(token(ME)))
}

async fn json_of(request: RequestBuilder) -> Value {
    request.send().await.unwrap().json().await.unwrap()
}

async fn server() -> FakeJira {
    let tickets = (1..=12).map(|n| TicketSpec::new(&format!("SHOP-{n}"), "A ticket").assignee(ME));
    tickets.fold(FakeJira::builder(), |all, ticket| all.ticket(ticket)).start().await.unwrap()
}

#[tokio::test]
async fn a_wrong_token_is_a_stranger_who_finds_nothing() {
    let server = server().await;
    assert_eq!(json_of(call(&server, Method::GET, "/myself")).await["accountId"], account(ME));
    server.revoke(ME);
    assert_eq!(call(&server, Method::GET, "/myself").send().await.unwrap().status(), 401);
    let search = call(&server, Method::POST, "/search/jql").json(&json!({ "jql": "project = SHOP" }));
    let answer = search.send().await.unwrap();
    assert_eq!(
        (answer.status().as_u16(), &answer.headers()["x-seraph-loginreason"]),
        (200, &"AUTHENTICATED_FAILED".parse().unwrap())
    );
    assert_eq!(answer.json::<Value>().await.unwrap()["issues"], json!([]));
    assert_eq!(call(&server, Method::GET, "/issue/SHOP-1").send().await.unwrap().status(), 404);
}

#[tokio::test]
async fn a_search_gives_pages_with_a_token_and_only_the_fields_of_the_request() {
    let server = server().await;
    let mut body = json!({ "jql": "project = SHOP ORDER BY key ASC", "maxResults": 5, "fields": ["summary"] });
    let mut sizes = Vec::new();
    loop {
        let page = json_of(call(&server, Method::POST, "/search/jql").json(&body)).await;
        let issues = page["issues"].as_array().unwrap();
        assert!(issues.iter().all(|i| i["fields"] == json!({ "summary": "A ticket" })));
        sizes.push(issues.len());
        assert_eq!(page["isLast"] == true, page["nextPageToken"].is_null());
        match page["nextPageToken"].as_str() {
            Some(token) => body["nextPageToken"] = token.into(),
            None => break,
        }
    }
    assert_eq!(sizes, [5, 5, 2]);
    assert!(server.writes().is_empty(), "a search is not a write");
    assert_eq!(call(&server, Method::GET, "/search").send().await.unwrap().status(), 410);
}

#[tokio::test]
async fn an_error_has_the_shape_of_jira() {
    let server = server().await;
    let answer = call(&server, Method::POST, "/search/jql").json(&json!({ "jql": "project = NONE" }));
    let answer = answer.send().await.unwrap();
    assert_eq!(answer.status(), 400);
    let text = answer.json::<Value>().await.unwrap()["errorMessages"][0].as_str().unwrap().to_string();
    assert!(text.contains("does not exist for the field 'project'"), "{text}");
    server.fail(Fault::new("GET", "/myself", Effect::Status(500, "broken".into())));
    assert_eq!(call(&server, Method::GET, "/myself").send().await.unwrap().status(), 500);
    assert_eq!(call(&server, Method::GET, "/myself").send().await.unwrap().status(), 200, "a fault happens one time");
}

#[tokio::test]
async fn a_write_without_an_answer_is_in_the_log() {
    let server = server().await;
    server.fail(Fault::new("PUT", "/assignee", Effect::Lost));
    let body = json!({ "accountId": null });
    let sent = call(&server, Method::PUT, "/issue/SHOP-3/assignee").json(&body);
    assert!(sent.timeout(Duration::from_millis(500)).send().await.unwrap_err().is_timeout());
    let [write] = &server.writes()[..] else { panic!() };
    assert_eq!((write.by.as_str(), write.status, &write.body), (ME, 0, &body));
    assert_eq!(server.assignee("SHOP-3"), None);
}

#[tokio::test]
async fn the_owner_needs_the_shape_of_its_field() {
    let one = server().await;
    let many =
        FakeJira::builder().ticket(TicketSpec::new("SHOP-1", "A").assignee(ME)).many_owners().start().await.unwrap();
    let person = json!({ "accountId": account(ME) });
    for (server, value, status) in
        [(&one, json!(person), 204), (&one, json!([person]), 400), (&many, json!([person]), 204), (&many, person, 400)]
    {
        let body = json!({ "fields": { OWNER: value } });
        let answer = call(server, Method::PUT, "/issue/SHOP-1").json(&body).send().await.unwrap();
        assert_eq!(answer.status(), status, "{value}");
    }
    assert_eq!((one.owners("SHOP-1"), many.owners("SHOP-1")), (vec![ME.to_string()], vec![ME.to_string()]));
}

#[tokio::test]
async fn the_link_of_a_ticket_opens_a_page() {
    let server = demo::builder().start().await.unwrap();
    let page = reqwest::get(server.ticket_url("SHOP-12")).await.unwrap().text().await.unwrap();
    assert!(page.contains("A capture that times out"));
}

#[tokio::test]
async fn the_program_prints_how_to_connect() {
    let mut program =
        Command::new(env!("CARGO_BIN_EXE_fake-jira")).args(["--port", "0"]).stdout(Stdio::piped()).spawn().unwrap();
    let lines: Vec<_> = BufReader::new(program.stdout.take().unwrap()).lines().take(4).map(Result::unwrap).collect();
    let field = |index: usize| lines[index].split_whitespace().last().unwrap().to_string();
    let request = Client::new().get(format!("{}/rest/api/3/myself", field(0))).basic_auth(field(1), Some(field(2)));
    let person: Value = request.send().await.unwrap().json().await.unwrap();
    program.kill().unwrap();
    program.wait().unwrap();
    assert_eq!(person["displayName"], demo::ME);
}
