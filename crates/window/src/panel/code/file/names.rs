//! The functions and the types of the file, or the titles of a page, to go from one to the other.

use super::{Changed, FileView, Way, preview::Sheet};
use crate::client::Ask as _;
use protocol::{Query, Reply, Symbol};
use ui::prelude::*;

impl FileView {
    /// Asks the names of the text in the editor. The engine parses it.
    pub fn find_names(&mut self, cx: &mut Context<Self>) {
        let text = self.dirty.then(|| self.editor.read(cx).text().to_string());
        let answer = cx.ask(Query::Symbols { repo: self.repo.clone(), path: self.path.clone(), text });
        self.naming = cx.spawn(async move |this, cx| {
            let Ok(Reply::Symbols(names)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.names != names {
                    this.names = names;
                    cx.emit(Changed);
                }
            });
        });
    }

    pub fn names(&self) -> &[Symbol] {
        &self.names
    }

    /// The name that holds the cursor. A page has no cursor.
    pub fn name_here(&self) -> Option<usize> {
        let line = self.row as u32 + 1;
        let above = self.names.partition_point(|name| name.line <= line);
        above.checked_sub(1).filter(|_| self.shows_text())
    }

    /// Goes to a name. A page stays a page and puts the title at its top.
    pub fn show_name(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.names.get(index).cloned() else { return };
        if let (Some(Way::Preview), Some(Sheet::Page(page))) = (self.way(), &self.sheet) {
            let before = self.names[..index].iter().filter(|other| other.name == name.name).count();
            page.update(cx, |page, cx| page.reveal_title(&name.name, before, cx));
            return;
        }
        self.go_to((name.line, 1), window, cx);
    }
}
