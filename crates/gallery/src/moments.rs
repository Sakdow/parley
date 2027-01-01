//! What moves one time or says how a work goes: the minutes of the agents, the commits of a branch, the tests of a run,
//! the creatures of the errors and the owl of an empty page.

use ui::{
    pixel::{STEM_MIDDLE, Stem, StemRow, TestFacts},
    prelude::*,
};

/// The minutes of Claude and of two agents, with a task that leaves and a result that comes back.
pub fn activity(window: &Window, cx: &App) -> impl IntoElement {
    use ScoreInk::{Changes, Fails, Reads, Runs, Searches, Thinks};
    let bars = |start: u32, inks: &[ScoreInk]| {
        let bar =
            |(at, ink): (usize, &ScoreInk)| ScoreBar { ago: start + at as u32, steps: 1 + at as u32 % 5, ink: *ink };
        inks.iter().enumerate().map(bar).collect::<Vec<_>>()
    };
    let lead =
        ScoreLane::new("gallery-lead", "Claude", bars(0, &[Thinks, Runs, Changes, Reads, Reads, Searches]).into());
    let writer = bars(1, &[Changes, Fails, Changes, Runs, Reads, Searches, Reads]);
    let writer = ScoreLane::new("gallery-writer", "Writer", writer.into()).line("Writes the export");
    let reader = ScoreLane::new("gallery-reader", "Reader", bars(12, &[Reads, Searches, Reads]).into()).line("Is over");
    let lanes = vec![
        lead.works(true).on_click(|_, _, _| {}),
        writer.look(Some((3, "14:02  Edited export.ts, 3 steps"))).on_click(|_, _, _| {}),
        reader.on_click(|_, _, _| {}),
    ];
    let pass = |ago, lane, is_result| ScorePass { ago, lane, is_result };
    let passes = [pass(8, 1, false), pass(15, 2, false), pass(12, 2, true)].into();
    let faces = ["lead", "writer", "reader"].map(|name| face_of(&format!("gallery-{name}"))).into();
    let group = ScoreGroup { lanes, first: 0, faces, passes, hours: [20].into(), rise: 1. };
    let hours = vec![(20, "13:45".into())];
    div().col().child(score_hours(hours, cx)).child(score_group(group, window, cx))
}

/// A branch that waits, then the same one in its base.
pub fn commits(cx: &App) -> impl IntoElement {
    let rows = |merged: bool| {
        let all = ["feat: read the pages in parts", "test: a page without a title", "fix: keep the last line"];
        let rows = all.into_iter().enumerate().map(|(at, title)| commit_row(at, title, "wren", "Tuesday", cx));
        let base = merged.then(|| commit_base(Some("Merged into main"), cx));
        commit_list(all.len(), merged, rows.chain(base).collect())
    };
    let one = |name: &'static str, merged| div().id(name).fill().child(rows(merged));
    div().flex().gap(px(24.)).child(one("open-branch", false)).child(one("merged-branch", true))
}

/// The same branch beside a conversation: open, then in its base.
pub fn stems(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let mut one = |name: &'static str, is_merged: bool| {
        let event = |id: &'static str, glyph, title: &'static str| EventLine::new(id, glyph, title).into_any_element();
        let mut rows = vec![
            (Stem::Starts, event("changed", Icon::Code, "Changed 3 files")),
            (Stem::Event, event("opened", Icon::Pull, "Opened PR #21")),
            (Stem::Passes, faint_line("The export keeps its last line. The tests pass.", cx).into_any_element()),
        ];
        if is_merged {
            rows.push((Stem::Joins, event("merged", Icon::Merge, "Merged into main")));
        }
        let last = rows.len() - 1;
        let row = |(at, (part, content)): (usize, (Stem, AnyElement))| {
            let is_last = !is_merged && at == last;
            stem_row(
                Some(StemRow { part, is_last, is_merged, middle: STEM_MIDDLE, lines: 1, below: 0., light: None }),
                content,
                window,
                cx,
            )
        };
        div().id(name).fill().pl(px(40.)).children(rows.into_iter().enumerate().map(row).collect::<Vec<_>>())
    };
    let (open, merged) = (one("open-stem", false), one("merged-stem", true));
    div().flex().gap(px(24.)).child(open).child(merged)
}

/// A run of few tests has its squares on its line, a run of many has them under it.
pub fn tests(cx: &App) -> impl IntoElement {
    let run = |id: &'static str, name: &'static str, counts: &'static str, (passed, failed): (usize, usize)| {
        let passed = std::iter::repeat_n(true, passed).chain(std::iter::repeat_n(false, failed)).collect();
        let mark = if failed == 0 { icon(Icon::Check) } else { icon(Icon::Close) };
        run_tests(id, mark, "14:02", name, counts, TestFacts { passed, fresh: false }, cx)
    };
    div().col().child(run("gallery-few", "First version", "9 pass, 2 fail", (9, 2))).child(run(
        "gallery-many",
        "Corrected version",
        "214 pass",
        (214, 0),
    ))
}

/// One creature for each title. It waits, asks, works, or it is over.
pub fn creatures() -> impl IntoElement {
    let marks = [
        (FaultMark::None, "The map stays empty"),
        (FaultMark::Asks, "The size of a turn is not known"),
        (FaultMark::Works, "The forge did not answer"),
        (FaultMark::Closed, "The log is full"),
    ];
    let one = |(at, (mark, title)): (usize, (FaultMark, &'static str))| {
        div().id(("gallery-creature", at)).child(fault_creature(mark, title))
    };
    div().row().gap(px(28.)).children(marks.into_iter().enumerate().map(one))
}

pub fn calm() -> impl IntoElement {
    Empty::calm("Nothing waits for you", "The next question of Claude comes here.")
}
