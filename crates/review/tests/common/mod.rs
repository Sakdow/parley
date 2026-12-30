#![allow(dead_code, clippy::unwrap_used, reason = "each test file uses a part of it")]

use fake_gitea::{Builder, FakeGitea, PullSpec};
use protocol::{Anchor, DiffSide, MessageKind, MessageState, ReviewMessage, Timestamp};
use review::{Gitea, PullAt, Timeouts, send::Pace, token::Token};
use std::time::Duration;

pub const ME: &str = "wren";
pub const REPO: &str = "team/app";
pub const NOW: Timestamp = Timestamp(1_000);

pub const DIFF: &str = "diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1,3 +1,4 @@\n import x;\n-const old = 1;\n+const first = 1;\n+const second = 2;\n export {};\n";

pub const PACE: Pace = Pace([Duration::from_millis(60); 5]);

pub fn at(number: u32) -> PullAt {
    PullAt::new(REPO, number)
}

/// Pull request 7 waits for a review of the user. Pull request 9 is of the user.
pub fn two_pulls() -> Builder {
    FakeGitea::builder()
        .pull(PullSpec::new(REPO, 7, "A change", "heron").diff(DIFF).ask(ME))
        .pull(PullSpec::new(REPO, 9, "My change", ME).diff(DIFF).ask("heron"))
}

pub fn client(server: &FakeGitea) -> Gitea {
    client_of(server, ME)
}

pub fn client_of(server: &FakeGitea, login: &str) -> Gitea {
    let timeouts = Timeouts {
        connect: Duration::from_secs(2),
        read: Duration::from_millis(400),
        write: Duration::from_millis(400),
        retries: [Duration::from_millis(10); 2],
        total: Duration::from_secs(2),
    };
    Gitea::with_timeouts(server.url(), &Token::new(&fake_gitea::token(login)), timeouts).unwrap()
}

pub fn note(id: &str, pull: &protocol::Pull, line: u32, text: &str) -> ReviewMessage {
    ReviewMessage {
        kept: false,
        id: id.into(),
        pull: pull.id.clone(),
        anchor: Anchor { path: "src/a.ts".into(), side: DiffSide::New, line, text: String::new() },
        kind: MessageKind::Question,
        title: String::new(),
        text: text.into(),
        original: None,
        wrote: None,
        on: None,
        proof: None,
        state: MessageState::Draft,
        at: NOW,
    }
}
