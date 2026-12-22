//! The hues, and the signs of a workspace.

use std::path::PathBuf;
use ui::prelude::*;

/// The hues tell people, repositories and changes apart. Each one comes with its word.
pub fn hues(cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let person = |name: &'static str| div().row().gap(px(6.)).child(Avatar::new(name)).child(name);
    let people = div()
        .row()
        .gap(px(16.))
        .children(["sacha", "camille", "robin"].map(person))
        .child(div().row().gap(px(6.)).child(Avatar::claude()).child("Claude"));
    let repo = |name: &'static str| div().row().gap(px(6.)).child(RepoMark::new(name)).child(name);
    let repos = div().row().gap(px(16.)).children(["nodes", "pages", "stack"].map(repo));
    let change =
        |change: FileChange, name: &'static str| div().row().gap(px(4.)).child(ChangeLetter::new(change)).child(name);
    let changes = div()
        .row()
        .gap(px(16.))
        .type_code()
        .child(change(FileChange::Added, "split.py"))
        .child(change(FileChange::Modified, "store.py"))
        .child(change(FileChange::Deleted, "old.py"))
        .child(change(FileChange::Renamed, "query.py"));
    let state = |dot: Dot, name: &'static str| div().row().gap(px(7.)).child(dot).child(name);
    let states = div()
        .row()
        .gap(px(16.))
        .child(state(Dot::new(Tone::Good), "Open"))
        .child(state(Dot::hue(c.hues.violet), "Merged"))
        .child(state(Dot::new(Tone::Bad), "Closed"))
        .child(state(Dot::new(Tone::Plain).hollow(), "Draft"));
    let tabs = Segmented::new("comment-filters", 0)
        .counted("All", 11)
        .counted("Drafts", 2)
        .counted("Mine", 4)
        .counted("Others", 5);
    div().col().gap(px(14.)).child(people).child(repos).child(changes).child(states).child(div().row().child(tabs))
}

/// A band and an emblem that show pictures of the user.
fn pictured() -> Sign {
    let picture = |name: &str, zoom, y| Framed {
        file: PathBuf::from(format!("{}/../demo/assets/{name}", env!("CARGO_MANIFEST_DIR"))),
        zoom,
        x: 0,
        y,
    };
    Sign {
        band_image: Some(picture("dunes.svg", 120, -6)),
        emblem_image: Some(picture("mark.svg", 100, 0)),
        ..Sign::of("Trips")
    }
}

/// The signs of workspaces: each drawing in its band, an open band, emblems and the choice of a hue.
pub fn signs(cx: &App) -> impl IntoElement {
    let sign = |name: &'static str, drawing: Drawing| Sign { drawing, ..Sign::of(name) };
    let band = |index: usize, sign: Sign, open: bool| {
        div().w(px(size::SIDEBAR)).child(Band::new(("band", index), &sign).detail("3 repos").open(open))
    };
    let bands = div()
        .row()
        .flex_wrap()
        .gap(px(12.))
        .child(band(0, sign("Orbit", Drawing::Waves), false))
        .child(band(1, sign("Atlas", Drawing::Contours), true))
        .child(band(2, sign("Lab", Drawing::Dots), false))
        .child(band(3, sign("Docs", Drawing::None), false))
        .child(band(4, pictured(), false));
    let names = ["Orbit", "Atlas", "Lab", "Infra", "Design", "Mobile", "Docs", "Data"];
    let emblems =
        |size: f32| div().row().gap(px(12.)).children(names.map(|name| Emblem::new(&Sign::of(name)).size(size)));
    let shuffled =
        div().row().gap(px(12.)).children((0..8).map(|emblem| Emblem::new(&Sign { emblem, ..Sign::of("Lab") })));
    let rose = Sign { hue: 2, ..sign("Atlas", Drawing::Contours) };
    let emblem = [
        Button::new("look-shuffle", "Shuffle").small().before(Icon::Shuffle),
        Button::new("look-reset", "Reset").small().quiet().disabled(true),
    ];
    let editor = look_editor(Band::new("look-band", &rose).detail("1 repo"), cx)
        .child(label_line("Color", [HuePicker::new("hue-rose", Some(2))], cx))
        .child(label_line("Emblem", emblem, cx));
    let more = Button::new("panel-more", "Name and repos").small().quiet().after(Icon::ChevronRight);
    let lines = [
        label_line("Color", [HuePicker::new("panel-hue", None)], cx),
        label_line("Band", [Button::new("panel-image", "Image…").small().quiet()], cx),
        sub_line("Zoom", [Stepper::new("panel-zoom", "Zoom", "120 %")], cx),
    ];
    let panel = look_panel(|_, _, _| {}, lines, more, cx);
    div()
        .col()
        .gap(px(14.))
        .child(bands)
        .child(emblems(size::EMBLEM))
        .child(emblems(size::EMBLEM_SMALL))
        .child(shuffled)
        .child(HuePicker::new("hue-auto", None))
        .child(editor)
        .child(panel)
        .text_color(cx.colors().text)
}
