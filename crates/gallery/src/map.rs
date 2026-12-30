//! The map of a pull request: all the looks of a part, of a line and of a mark, then the cards beside it.

use ui::prelude::*;

const CAMERA: MapCamera = MapCamera { x: 24., y: 34., zoom: 1. };

fn line(points: &[(f32, f32)], shape: MapShape, ink: MapInk, word: Option<&'static str>) -> MapLine {
    MapLine { points: points.into(), shape, ink, is_lit: true, word: word.map(Into::into) }
}

pub fn surface(cx: &App) -> impl IntoElement {
    use MapShape::{Across, Down};
    let node = |id: usize, name: &'static str, at: (f32, f32)| MapNode::new(("map-node", id), name, at, CAMERA);
    let lines = vec![
        line(&[(200., 26.), (290., 26.)], Across, MapInk::New, None),
        line(&[(200., 26.), (290., 136.)], Across, MapInk::Changed, None),
        line(&[(200., 136.), (290., 136.)], Across, MapInk::Plain, None),
        line(&[(636., 26.), (490., 26.)], Across, MapInk::Removed, Some("still read")),
        line(&[(100., 110.), (100., 52.)], Down, MapInk::Walk, None),
    ];
    let nodes = [
        node(0, "query.py", (0., 0.)).under("pages").counts(18, 3).picked(true),
        node(1, "store.py", (290., 0.)).under("pages").counts(5, 2),
        node(2, "nodes", (636., 0.)).under("Another repo").outside(true).same(true),
        node(3, "cli.py", (0., 110.)).under("pages").same(true),
        node(4, "merge", (290., 110.)).under("query.py").line(62).fresh(true),
        node(5, "test_split.py", (636., 110.)).under("tests").counts(12, 2).muted(true),
    ];
    let marks = [
        MapBadge::comments(3, true, (290., 0.), CAMERA),
        MapBadge::comments(1, false, (290., 110.), CAMERA),
        MapBadge::steps("1, 2", (0., 0.), CAMERA),
    ];
    let kinds = [(MapInk::New, "New"), (MapInk::Changed, "Changed"), (MapInk::Removed, "Removed")];
    let board =
        map_surface("Map", false, cx).child(map_lines(CAMERA, lines, cx)).children(nodes).children(marks).child(
            map_foot(12., [map_legend(kinds, cx).into_any_element()], ["The map can’t read Ruby yet.".into()], cx),
        );
    div().relative().h(px(260.)).rounded(px(size::RADIUS_CARD)).overflow_hidden().child(board)
}

fn code() -> ExcerptLine {
    ExcerptLine {
        number: Some(12),
        kind: ui::code::LineKind::Added,
        text: "from pages.split import nearest_heading".into(),
        runs: None,
        here: false,
    }
}

pub fn cards(cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let blocking = (Icon::Warning, c.removed);
    let still_read = MapChange::new("change-read", MapInk::Removed, "full_text removed but still read").open(true);
    let still_read = still_read
        .detail("1 line of another repo reads it.")
        .child(map_code(&code(), cx))
        .child(map_place("change-line", "query.py:12", |_, _, _| {}, cx))
        .child(MapReader::new("change-reader", "nodes · db.ts:18", "row.full_text").on_click(|_, _, _| {}))
        .on_click(|_, _, _| {});
    let new = MapChange::new("change-new", MapInk::New, "The search loads the page splitting").on_click(|_, _, _| {});
    let changes =
        map_changes("2 changes between the parts", None, [still_read, new].map(IntoElement::into_any_element), cx);
    let close = Button::icon("map-part-close", Icon::Close, "Close").small().quiet();
    let title = map_title("split.py", "pages/split.py", "Cuts the text of a page.", close, cx);
    let comment = MapComment::new("map-part-comment", blocking, "The node still reads this key", true, |_, _, _| {});
    let link = text_link("map-part-link", "query.py", None, cx).into_any_element();
    let part = [
        title.into_any_element(),
        map_group([comment.into_any_element()]).into_any_element(),
        map_group([map_reads("Read by", [link], cx).into_any_element()]).into_any_element(),
        map_actions([Button::new("map-part-code", "Open the code").small().into_any_element()]).into_any_element(),
    ];
    let step = |number: usize, who: &'static str, says: &'static str, place: &'static str| {
        MapStep::new(("map-way-step", number), number, who, says).place(place).on_click(|_, _, _| {})
    };
    let steps = [
        step(1, "ingest_page", "calls insert_parts", "ingest.py:96"),
        step(2, "insert_parts", "has the comment", "store.py:94").here(Some(code())),
    ];
    let way = map_way(
        "gallery-way".into(),
        (blocking.0, blocking.1, "Blocks the merge"),
        "The node still reads this key",
        [Button::icon("map-way-close", Icon::Close, "Close the way").small().quiet().into_any_element()],
        steps.map(IntoElement::into_any_element),
        cx,
    );
    let card = |content: AnyElement| div().w(px(328.)).floating(cx).child(content);
    let part = map_picked("gallery-part".into(), part, cx);
    div().flex().items_start().gap(px(16.)).children([changes.into_any_element(), part, way].map(card))
}
