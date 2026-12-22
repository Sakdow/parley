//! The files of a pull request on its first page: read, with comments, and at the root of the repository. The icons of
//! all the kinds of files, then those of the files that Git ignores.

use ui::prelude::*;

pub fn files() -> impl IntoElement {
    plain_rows([
        FileLine::new("file-read", "crates/editor/src/buffer.rs", 188, 41)
            .read(true)
            .comments(1)
            .on_click(|_, _, _| {}),
        FileLine::new("file-new", "crates/editor/src/parts.rs", 71, 0).on_click(|_, _, _| {}),
        FileLine::new("file-root", "CHANGELOG.md", 3, 0).comments(2).on_click(|_, _, _| {}),
    ])
}

pub fn file_icons() -> impl IntoElement {
    let ignored = ["node_modules", ".env", "debug.log"].map(|name| match name {
        "node_modules" => FileIcon::folder(name, false),
        _ => FileIcon::of(name),
    });
    let all = FileIcon::ALL.iter().map(|glyph| file_icon(*glyph, false));
    div().row().flex_wrap().gap(px(14.)).children(all).children(ignored.map(|glyph| file_icon(glyph, true)))
}
