//! The engine finds a new release, checks its sum and puts it beside the current version.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use axum::{Router, extract::State, http::HeaderMap, routing::get};
use link::Install;
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use update::{Found, Source, archive_name, look};

const RUNNING: &str = "2026.12.18.6";
const NEXT: &str = "2026.12.19.7";
const EXPERIMENTAL: &str = "2026.12.20.1130";

struct Fake {
    base: String,
    archive: Vec<u8>,
    sum: String,
    downloads: AtomicUsize,
}

/// A GitHub that has one release with the archive of this system.
async fn github(sum: Option<&str>) -> Arc<Fake> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let archive = archive(&[("window", "the window"), ("engine", "the engine"), ("VERSION", NEXT)]);
    let found: String = Sha256::digest(&archive).iter().map(|byte| format!("{byte:02x}")).collect();
    let fake = Arc::new(Fake {
        base: format!("http://{}", listener.local_addr().unwrap()),
        sum: sum.unwrap_or(&found).to_string(),
        archive,
        downloads: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/repos/you/app/releases/latest", get(latest))
        .route("/repos/you/app/releases", get(all))
        .route("/assets/archive", get(archive_asset))
        .route(
            "/assets/sum",
            get(|State(fake): State<Arc<Fake>>| async move { format!("{}  {}\n", fake.sum, archive_name()) }),
        )
        .with_state(fake.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    fake
}

fn release(fake: &Fake, version: &str, draft: bool) -> serde_json::Value {
    serde_json::json!({
        "tag_name": format!("v{version}"),
        "draft": draft,
        "prerelease": version == EXPERIMENTAL,
        "assets": [
            { "name": archive_name(), "url": format!("{}/assets/archive", fake.base) },
            { "name": format!("{}.sha256", archive_name()), "url": format!("{}/assets/sum", fake.base) },
        ],
    })
}

async fn latest(State(fake): State<Arc<Fake>>) -> String {
    release(&fake, NEXT, false).to_string()
}

/// The order of GitHub is the one of the commits, and the owner of the repository also sees the drafts.
async fn all(State(fake): State<Arc<Fake>>) -> String {
    let all = [(NEXT, false), ("2026.12.21.900", true), (EXPERIMENTAL, false), (RUNNING, false), ("nightly", false)];
    serde_json::Value::from_iter(all.map(|(version, draft)| release(&fake, version, draft))).to_string()
}

async fn archive_asset(State(fake): State<Arc<Fake>>, headers: HeaderMap) -> Vec<u8> {
    assert_eq!(headers["accept"], "application/octet-stream");
    assert_eq!(headers["authorization"], "Bearer the-token");
    fake.downloads.fetch_add(1, Ordering::SeqCst);
    fake.archive.clone()
}

fn archive(files: &[(&str, &str)]) -> Vec<u8> {
    let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (name, text) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder.append_data(&mut header, format!("./{name}"), text.as_bytes()).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

/// An installation with the running version and an older one.
fn installed(root: &Path) -> Install {
    let install = Install::at(root.into());
    for version in [RUNNING, "2026.12.10.1"] {
        fs::create_dir_all(install.version(version)).unwrap();
        fs::write(install.version(version).join("window"), version).unwrap();
        fs::write(install.version(version).join("engine"), version).unwrap();
    }
    install.choose(RUNNING).unwrap();
    install
}

#[tokio::test]
async fn a_new_release_waits_for_the_next_launch() {
    let fake = github(None).await;
    let root = tempfile::tempdir().unwrap();
    let install = installed(root.path());
    let source = Source { api: &fake.base, repo: "you/app", token: Some("the-token"), experimental: false };
    let client = reqwest::Client::new();

    assert_eq!(look(&client, &source, &install, RUNNING).await.unwrap(), Found::Ready(NEXT.into()));
    assert_eq!(install.current().as_deref(), Some(NEXT));
    assert_eq!(fs::read_to_string(root.path().join("current/engine")).unwrap(), "the engine");
    assert!(install.version(RUNNING).is_dir(), "the running version stays");
    assert!(!install.version("2026.12.10.1").exists(), "an older version goes");

    assert_eq!(look(&client, &source, &install, RUNNING).await.unwrap(), Found::Ready(NEXT.into()));
    assert_eq!(fake.downloads.load(Ordering::SeqCst), 1, "a version on the disk is not downloaded again");
    assert_eq!(look(&client, &source, &install, NEXT).await.unwrap(), Found::Latest);
}

#[tokio::test]
async fn only_the_users_who_ask_for_it_get_an_experimental_version() {
    let fake = github(None).await;
    let client = reqwest::Client::new();
    let source = |experimental| Source { api: &fake.base, repo: "you/app", token: Some("the-token"), experimental };
    for (experimental, wanted) in [(false, NEXT), (true, EXPERIMENTAL)] {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path());
        let found = look(&client, &source(experimental), &install, RUNNING).await.unwrap();
        assert_eq!(found, Found::Ready(wanted.into()));
        assert_eq!(install.current().as_deref(), Some(wanted));
    }
    let root = tempfile::tempdir().unwrap();
    let back = look(&client, &source(false), &installed(root.path()), EXPERIMENTAL).await.unwrap();
    assert_eq!(back, Found::Latest, "the app stays on its version until a newer one comes for everyone");
}

#[tokio::test]
async fn a_new_release_is_on_trial_and_one_that_did_not_start_stays_out() {
    let fake = github(None).await;
    let root = tempfile::tempdir().unwrap();
    let install = installed(root.path());
    let source = Source { api: &fake.base, repo: "you/app", token: Some("the-token"), experimental: false };
    let client = reqwest::Client::new();

    look(&client, &source, &install, RUNNING).await.unwrap();
    let trial = install.trial().unwrap();
    assert_eq!((trial.version.as_str(), trial.previous.as_str()), (NEXT, RUNNING));

    install.go_back(&trial).unwrap();
    assert_eq!(install.current().as_deref(), Some(RUNNING));
    assert_eq!(look(&client, &source, &install, RUNNING).await.unwrap(), Found::Refused(NEXT.into()));
    assert_eq!(install.current().as_deref(), Some(RUNNING));
    assert_eq!(install.trial(), None);
}

#[tokio::test]
async fn an_archive_with_another_sum_changes_nothing() {
    let fake = github(Some(&"0".repeat(64))).await;
    let root = tempfile::tempdir().unwrap();
    let install = installed(root.path());
    let source = Source { api: &fake.base, repo: "you/app", token: Some("the-token"), experimental: false };

    let error = look(&reqwest::Client::new(), &source, &install, RUNNING).await.unwrap_err();
    assert!(error.to_string().contains("sum"), "{error:#}");
    assert_eq!(install.current().as_deref(), Some(RUNNING));
    let left: Vec<_> = fs::read_dir(install.versions()).unwrap().flatten().map(|entry| entry.file_name()).collect();
    assert_eq!(left.len(), 2, "no part of the download stays: {left:?}");
}

#[tokio::test]
async fn a_missing_release_says_why() {
    let fake = github(None).await;
    let root = tempfile::tempdir().unwrap();
    let source = Source { api: &fake.base, repo: "you/other", token: None, experimental: false };
    let error = look(&reqwest::Client::new(), &source, &installed(root.path()), RUNNING).await.unwrap_err();
    assert!(error.to_string().contains("404"), "{error:#}");
}
