#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use fake_gitea::{Effect, FakeGitea, Fault, PullSpec, demo, token};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
    time::Duration,
};

async fn server() -> FakeGitea {
    let pulls = (1..=60).map(|n| PullSpec::new("team/app", n, "A change", "heron").ask("wren"));
    pulls.fold(FakeGitea::builder(), |all, pull| all.pull(pull)).start().await.unwrap()
}

fn get(server: &FakeGitea, path: &str) -> reqwest::RequestBuilder {
    let url = format!("{}/api/v1{path}", server.url());
    reqwest::Client::new().get(url).header("Authorization", format!("token {}", token("wren")))
}

#[tokio::test]
async fn a_request_needs_the_token_of_a_user() {
    let server = server().await;
    let url = format!("{}/api/v1/user", server.url());
    assert_eq!(reqwest::get(&url).await.unwrap().status(), 401);
    let user: Value = get(&server, "/user").send().await.unwrap().json().await.unwrap();
    assert_eq!(user["login"], "wren");
    let version: Value = reqwest::get(format!("{}/api/v1/version", server.url())).await.unwrap().json().await.unwrap();
    assert_eq!(version["version"], "1.25.5");
}

#[tokio::test]
async fn a_list_has_pages_of_50_at_most_and_the_total() {
    let server = server().await;
    let search = "/repos/issues/search?type=pulls&review_requested=true";
    for (query, count, next) in [("", 20, true), ("&limit=500", 50, true), ("&limit=50&page=2", 10, false)] {
        let response = get(&server, &format!("{search}{query}")).send().await.unwrap();
        assert_eq!(response.headers()["x-total-count"], "60");
        assert_eq!(response.headers().contains_key("link"), next);
        assert_eq!(response.json::<Vec<Value>>().await.unwrap().len(), count, "{query}");
    }
}

#[tokio::test]
async fn an_error_has_the_shape_of_gitea() {
    let server = server().await;
    let missing = get(&server, "/repos/team/app/pulls/404").send().await.unwrap();
    assert_eq!(missing.status(), 404);
    assert!(missing.json::<Value>().await.unwrap()["message"].is_string());
    server.fail(Fault::new("GET", "/user", Effect::Status(500, "broken".into())));
    assert_eq!(get(&server, "/user").send().await.unwrap().status(), 500);
    assert_eq!(get(&server, "/user").send().await.unwrap().status(), 200, "a fault happens one time");
}

#[tokio::test]
async fn a_write_without_an_answer_is_in_the_log() {
    let server = server().await;
    server.fail(Fault::new("POST", "/reviews", Effect::Lost));
    let body = json!({ "event": "COMMENT", "body": "Fine" });
    let sent = reqwest::Client::new()
        .post(format!("{}/api/v1/repos/team/app/pulls/3/reviews", server.url()))
        .header("Authorization", format!("token {}", token("wren")))
        .json(&body)
        .timeout(Duration::from_millis(500))
        .send()
        .await;
    assert!(sent.unwrap_err().is_timeout());
    let [write] = &server.writes()[..] else { panic!() };
    assert_eq!((write.by.as_str(), write.status, &write.body), ("wren", 0, &body));
    assert_eq!(server.reviews("team/app", 3, "wren"), [("COMMENT".to_string(), "Fine".to_string(), vec![])]);
}

#[tokio::test]
async fn the_link_of_a_pull_request_opens_a_page() {
    let server = demo::builder().start().await.unwrap();
    let page = reqwest::get(server.pull_url("harbor/checkout-api", 142)).await.unwrap().text().await.unwrap();
    assert!(page.contains("retry a capture"));
}

#[tokio::test]
async fn the_program_prints_how_to_connect() {
    let mut program =
        Command::new(env!("CARGO_BIN_EXE_fake-gitea")).args(["--port", "0"]).stdout(Stdio::piped()).spawn().unwrap();
    let lines: Vec<_> = BufReader::new(program.stdout.take().unwrap()).lines().take(2).map(Result::unwrap).collect();
    let field = |index: usize| lines[index].split_whitespace().last().unwrap().to_string();
    let request = reqwest::Client::new()
        .get(format!("{}/api/v1/user", field(0)))
        .header("Authorization", format!("token {}", field(1)));
    let user: Value = request.send().await.unwrap().json().await.unwrap();
    program.kill().unwrap();
    program.wait().unwrap();
    assert_eq!(user["login"], demo::ME);
}
