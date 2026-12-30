//! The parts of a pull request: its row in the list, what it asks, its facts, and the review in three steps.

use ui::{code::LineKind, prelude::*};

pub fn rows(cx: &App) -> impl IntoElement {
    let row = |id: &'static str, author: &'static str, title: &'static str, says: &'static str| {
        PullRow::new(id, author, title, says).on_click(|_, _, _| {})
    };
    plain_rows([
        div().child(
            row("row-asks", "camille", "Keep the structure of a page", "5 comments, 1 blocks the merge")
                .asks(true)
                .place("pages #7")
                .size(change_size("5 files", 1_241, 10, cx))
                .age("2 days")
                .child(Button::new("row-read", "Read")),
        ),
        div().child(row("row-works", "robin", "Read a table of another schema", "Claude reads it").works(true)),
    ])
}

pub fn cards(cx: &App) -> impl IntoElement {
    let asks = NowCard::new("now-asks", "Camille asked for your review")
        .detail("Claude can read it first and propose comments.")
        .asks(true)
        .child(Button::new("now-start", "Start review").primary());
    let fails = NowCard::new("now-fails", "The merge did not pass")
        .detail("Your token cannot merge on this repo.")
        .fails()
        .child(Button::new("now-retry", "Retry"));
    let facts = [
        PropRow::new("fact-camille", "Camille").face("camille").side("Approved", Tone::Good).into_any_element(),
        PropRow::new("fact-robin", "Robin")
            .face("robin")
            .side("Asked for changes", Tone::Bad)
            .why("before the last push")
            .into_any_element(),
        PropRow::new("fact-commits", "Commits").detail("3").into_any_element(),
        PropRow::new("fact-tests", "tests")
            .icon(Icon::Check, Tone::Good)
            .side("Passed", Tone::Plain)
            .into_any_element(),
    ];
    div()
        .col()
        .gap(px(10.))
        .child(asks)
        .child(NowCard::new("now-works", "Looking up pages #42").works())
        .child(NowCard::new("now-quiet", "Gitea does not answer.").quiet().child(Button::new("now-again", "Retry")))
        .child(fails)
        .child(props([prop_group("Reviewers", None::<Div>, facts, cx)]))
}

pub fn steps(cx: &App) -> impl IntoElement {
    let track = RoundTrack::new("gallery-track", Some(1))
        .step(TrackStep::new("Claude reads", "In 5 min, 2 comments", TrackMark::Done))
        .step(TrackStep::new("You choose", "0 of 2 read", TrackMark::Number(2)).waits(true))
        .step(TrackStep::new("You send", "Request changes", TrackMark::Number(3)));
    let runs = RoundCard::new("gallery-runs", "Claude reads it")
        .works("40 s")
        .action(Button::new("gallery-stop", "Stop"))
        .child(round_steps([("Read 14 files".into(), false), ("Runs 1 command".into(), true)], cx));
    div().col().child(track).child(runs).child(round_part(
        "What holds",
        round_check("The split keeps each word", false, cx),
        cx,
    ))
}

pub fn comments(cx: &App) -> impl IntoElement {
    let c = cx.colors();
    let line = |number: u32, kind: LineKind, text: &'static str| ExcerptLine {
        number: Some(number),
        here: kind == LineKind::Removed,
        kind,
        text: text.into(),
        runs: None,
    };
    let code = vec![
        line(93, LineKind::Same, "\"part\": index,"),
        line(94, LineKind::Removed, "\"full_text\": page.text,"),
        line(94, LineKind::Added, "\"part_count\": len(parts),"),
    ];
    let blocks = (Icon::Alert, c.removed);
    let card = RemarkCard::new("gallery-card", "The node still reads this key", c.removed)
        .place("store.py:94", |_, _, _| {})
        .on_fold(|_, _, _| {})
        .code(code)
        .kind(remark_kind_still(blocks, "Blocks the merge"))
        .title("The node still reads this key")
        .child(remark_text("The search node still reads the key that the change removes."))
        .action(Button::new("gallery-keep", "Keep").small().key("Y"))
        .action(Button::new("gallery-leave", "Leave out").small().quiet().key("X"));
    let row = RemarkRow::new("gallery-row", (Icon::Ask, c.link), "The excerpt stops at 280 characters")
        .place("query.py:59")
        .waits(true)
        .on_click(|_, _, _| {});
    div().col().child(card).child(row)
}

pub fn send(cx: &App) -> impl IntoElement {
    let c = cx.colors();
    let verdicts = [
        VerdictCard::new("Approve", Icon::Check, c.added),
        VerdictCard::new("Comment", Icon::Message, c.text),
        VerdictCard::new("Request changes", Icon::Alert, c.removed).tag("Claude proposes"),
    ];
    let row = |id: &'static str, goes: bool| {
        SendRow::new(id, (Icon::Alert, c.removed), "The node still reads this key", "Ship the node first.", goes)
            .place("store.py:94")
            .on_flip(|_, _, _| {})
    };
    let bar = RoundBar::new("1 comment to send").child(Button::new("gallery-send", "Send 1 comment").primary());
    div()
        .col()
        .child(round_gate("Check before the send", [(Icon::Check, c.added, "Checks pass".into())], cx))
        .child(verdict_cards(Some(2), verdicts, |_, _, _| {}, cx))
        .child(round_rows([row("goes", true), row("stays", false)]))
        .child(bar)
}

pub fn talk(cx: &App) -> impl IntoElement {
    let said = Discussion::new("gallery-talk", "camille", "4h ago")
        .name("Camille")
        .waits(true)
        .action(text_action("gallery-reply", "Reply", |_, _, _| {}, cx))
        .child(discussion_text("The model counts tokens and not characters."));
    let file = |path: &'static str, notes: usize, is_read: bool| TreeFile {
        path: path.into(),
        change: FileChange::Modified,
        notes,
        is_read,
        is_open: notes > 0,
    };
    let tree = [
        tree_folder("gallery-folder", "pages", true, |_, _, _| {}, cx),
        file("pages/store.py", 3, false).draw("gallery-store", |_, _, _| {}, cx),
        file("pages/split.py", 0, true).draw("gallery-split", |_, _, _| {}, cx),
    ];
    div().col().gap(px(16.)).child(said).child(div().col().w(px(size::SIDEBAR)).children(tree))
}
