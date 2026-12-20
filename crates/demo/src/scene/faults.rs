use super::{DAY, HOUR, MINUTE, ago};
use crate::Demo;
use protocol::*;

/// A build before the one of the reports.
const OLDER: &str = "0.0.9+1c4e8b0";

fn report(code: &str, message: &str, file: &str, line: u32, at: i64) -> FaultReport {
    FaultReport {
        code: code.into(),
        message: message.into(),
        crash: false,
        process: Process::Engine,
        file: file.into(),
        line,
        build: "0.1.0+3f9c2aa".into(),
        spans: Vec::new(),
        trail: Vec::new(),
        backtrace: Vec::new(),
        thread: None,
        count: 1,
        at: ago(at),
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// What the study says, a minute after the last report.
fn verdict(app: bool, label: &str, cause: &str, advice: &str, at: Timestamp) -> FaultVerdict {
    let (label, cause, advice) = (label.into(), cause.into(), advice.into());
    FaultVerdict { app, label, cause, advice, by_user: false, at: Timestamp(at.0 + MINUTE) }
}

pub fn fill(demo: &mut Demo) {
    maintain(demo);

    let put = |demo: &mut Demo, last: FaultReport, count: u64, state: FaultState, cure: Option<Cure>| {
        let verdict = (state == FaultState::Studied).then(|| verdict(true, "", "", "", last.at));
        demo.put(Change::Fault(Fault {
            id: last.id(),
            count,
            first_at: if count == 1 { last.at } else { Timestamp(last.at.0 - DAY - 37 * MINUTE) },
            // An error seen many times comes from an older build.
            first_build: if count == 1 { last.build.clone() } else { OLDER.into() },
            studied_at: (state == FaultState::Studied).then(|| Timestamp(last.at.0 + 2 * MINUTE)),
            thread: None,
            last,
            state,
            cure,
            verdict,
        }));
    };

    let measured = FaultReport {
        thread: Some("th_readme".into()),
        spans: names(&["engine.input", "lane.thread", "git.diff"]),
        trail: names(&["send", "fact.claude.turn_end", "effect.measure"]),
        ..report(
            "git.measure",
            "The size of a turn is not known. ambiguous argument 'HEAD'",
            "crates/engine/src/lanes.rs",
            212,
            HOUR,
        )
    };
    let cure = Cure {
        cause: "Le repo n’a pas encore de commit. Le diff demande `HEAD`, qui n’existe pas.".into(),
        change: "Comparer avec l’arbre vide quand le repo n’a aucun commit.".into(),
        diff: CURE.into(),
        test: "a_repository_without_a_commit_has_a_diff".into(),
        sure: Sure::Proven,
    };
    put(demo, measured, 14, FaultState::Studied, Some(cure));

    let bridge = FaultReport {
        process: Process::Bridge,
        spans: names(&["bridge.call"]),
        trail: names(&["hook.instructions_loaded", "bridge.connect"]),
        ..report(
            "bridge.slow",
            "The engine took 5 seconds to answer a hook",
            "crates/link/src/bridge.rs",
            74,
            26 * HOUR,
        )
    };
    let cure = Cure {
        cause: "Le hook attend la fin de l’écriture sur le disque avant de répondre.".into(),
        change: "Répondre d’abord, puis écrire.".into(),
        diff: "--- a/crates/link/src/bridge.rs\n+++ b/crates/link/src/bridge.rs\n@@ -72,4 +72,4 @@ pub fn call(input: &Input) -> Result<Answer> {\n     let answer = decide(input)?;\n-    store.write(&answer)?;\n     socket.send(&answer)?;\n+    store.write(&answer)?;\n     Ok(answer)\n".into(),
        test: "a_hook_answers_before_the_write".into(),
        sure: Sure::Likely,
    };
    put(demo, bridge, 6, FaultState::Studied, Some(cure));

    let crash = FaultReport {
        crash: true,
        process: Process::Window,
        spans: names(&["render.code", "render.diff"]),
        trail: names(&["go.file", "code.show", "diff.scroll"]),
        backtrace: names(&[
            "window::panel::code::diff::row at crates/window/src/panel/code/diff.rs:131",
            "window::panel::code::diff::Diff::render::{{closure}} at crates/window/src/panel/code/diff.rs:88",
            "gpui::elements::list::StateInner::layout_items at gpui-0.3.0/src/elements/list.rs:604",
            "gpui::elements::list::List::prepaint at gpui-0.3.0/src/elements/list.rs:981",
            "gpui::element::Drawable::prepaint at gpui-0.3.0/src/element.rs:402",
            "gpui::window::Window::draw_roots at gpui-0.3.0/src/window.rs:2188",
            "gpui::window::Window::draw at gpui-0.3.0/src/window.rs:2032",
            "gpui::app::App::flush_effects at gpui-0.3.0/src/app.rs:1120",
            "window::main at crates/window/src/main.rs:41",
        ]),
        ..report(
            "panic",
            "index out of bounds: the len is 4 but the index is 4",
            "crates/window/src/panel/code/diff.rs",
            131,
            3 * HOUR,
        )
    };
    put(demo, crash, 1, FaultState::Studied, None);

    let forge = report(
        "forge.poll",
        "The forge did not answer. operation timed out",
        "crates/review/src/client.rs",
        88,
        22 * MINUTE,
    );
    put(demo, forge, 1_203, FaultState::Ignored, None);

    let wait = report(
        "terminal.wait",
        "The wait on a terminal failed. The terminal stops. No child processes",
        "crates/terminal/src/run.rs",
        155,
        2 * DAY,
    );
    put(demo, wait, 3, FaultState::Fixed, None);

    sorted(demo);
}

/// An error from outside the app, and one that the study could not sort.
fn sorted(demo: &mut Demo) {
    let moved = FaultReport {
        thread: Some("th_moved".into()),
        spans: names(&["effect", "session.prompt"]),
        trail: names(&["send", "effect.prompt"]),
        ..report(
            "session.not_sent.not_found",
            "A message did not leave. the folder /home/you/dev/pages does not exist",
            "crates/engine/src/effects.rs",
            122,
            3 * HOUR,
        )
    };
    let cause = "Le dossier du dépôt « pages » n’existe plus. Il a sans doute été déplacé ou renommé.";
    let advice = "Ouvre le fil « Pagination de la recherche » et choisis le nouveau dossier du dépôt.";
    let moved_verdict = verdict(false, "Dossier déplacé", cause, advice, moved.at);
    demo.put(Change::Fault(Fault {
        id: moved.id(),
        count: 2,
        first_at: Timestamp(moved.at.0 - 3 * MINUTE),
        first_build: moved.build.clone(),
        studied_at: Some(Timestamp(moved.at.0 + MINUTE)),
        thread: None,
        last: moved,
        state: FaultState::Studied,
        cure: None,
        verdict: Some(moved_verdict),
    }));

    // A study that found no cause gives no verdict.
    let refused = report(
        "window.refused.wrong_state",
        "The engine refused a command. the thread works already",
        "crates/window/src/client.rs",
        278,
        2 * HOUR,
    );
    demo.put(Change::Fault(Fault {
        id: refused.id(),
        count: 1,
        first_at: refused.at,
        first_build: refused.build.clone(),
        studied_at: Some(Timestamp(refused.at.0 + MINUTE)),
        thread: None,
        last: refused,
        state: FaultState::Studied,
        cure: None,
        verdict: None,
    }));
}

const CURE: &str = "\
--- a/crates/git/src/diff.rs
+++ b/crates/git/src/diff.rs
@@ -38,6 +38,9 @@ impl Repo {
     /// The changes that are not in a commit yet.
     pub fn working_diff(&self) -> Result<Vec<FileDiff>> {
-        let base = \"HEAD\";
-        self.diff(base)
+        let base = match self.head()? {
+            Some(commit) => commit,
+            None => EMPTY_TREE.to_string(),
+        };
+        self.diff(&base)
     }
 
@@ -112,4 +115,10 @@ mod tests {
         assert_eq!(files.len(), 2);
     }
+
+    #[test]
+    fn a_repository_without_a_commit_has_a_diff() {
+        let repo = Fixture::empty().write(\"a.rs\", \"fn main() {}\");
+        assert_eq!(repo.working_diff().unwrap().len(), 1);
+    }
 }
";

/// The thread that studies the faults of the app.
fn maintain(demo: &mut Demo) {
    let thread = Thread {
        kind: ThreadKind::Maintain,
        mode: Mode::Auto,
        workspace: "ws_perso".into(),
        title: "Erreurs de l’app".into(),
        subjects: vec![Subject::Repo { repo: "repo_app".into() }],
        id: "th_maintain".into(),
        model: None,
        effort: None,
        status: ThreadStatus::Idle,
        activity: Activity::Quiet,
        session: None,
        cwd: Some("/home/you/dev/app".into()),
        muted: Vec::new(),
        fill: None,
        launched: 0,
        created_at: ago(2 * DAY),
        updated_at: ago(HOUR),
        archived: false,
        branched_from: None,
        draft: None,
        resume_at: None,
        delivered: None,
    };
    demo.put(Change::Thread(thread));
}
