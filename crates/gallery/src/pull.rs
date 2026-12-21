//! The files of a pull request on its first page: read, with comments, and at the root of the repository.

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
