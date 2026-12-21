//! The files of the last turn that changed files, on one line under its last text. Their diff, the revert of a block
//! and the remarks on lines are in the panel.

use super::ThreadView;
use crate::{
    go::{self, Target},
    words,
};
use protocol::FileStat;
use ui::prelude::*;

/// The largest files show by name. A line of more files names one less and counts the others.
const CHIPS: usize = 5;

impl ThreadView {
    pub(super) fn changes(&mut self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx) else { return div().into_any_element() };
        let Some(first) = turn.changed.first() else { return div().into_any_element() };
        let review = Target::Changes { repo: first.repo.clone(), path: None, turn: true };
        let (added, removed) = turn.changed.iter().fold((0, 0), |sum, file| (sum.0 + file.added, sum.1 + file.removed));
        let named = largest(&turn.changed);
        let more = turn.changed.len() - named.len();
        let chips = named.into_iter().enumerate().map(|(index, file)| {
            let target = Target::Changes { repo: file.repo.clone(), path: Some(file.path.clone()), turn: true };
            FileChip::new(("turn-file", index), words::file_name(&file.path).to_string(), file.added, file.removed)
                .on_click(go::go(target))
        });
        let more = (more > 0)
            .then(|| FileChip::new("turn-more", format!("{more} more"), 0, 0).on_click(go::go(review.clone())));
        TurnFiles::new(("changes", at as usize), turn.changed.len(), added, removed)
            .chips(chips.chain(more))
            .on_review(go::go(review))
            .into_any_element()
    }
}

/// The files that the line names, the largest first.
fn largest(files: &[FileStat]) -> Vec<&FileStat> {
    let mut sorted: Vec<&FileStat> = files.iter().collect();
    sorted.sort_by_key(|file| std::cmp::Reverse(file.added + file.removed));
    let shown = if files.len() > CHIPS { CHIPS - 1 } else { CHIPS };
    sorted.truncate(shown);
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, added: u32) -> FileStat {
        FileStat { repo: "repo".into(), path: path.into(), added, removed: 0 }
    }

    #[test]
    fn the_line_names_the_largest_files_and_counts_the_others() {
        let files: Vec<FileStat> = (1..=7).map(|size| file(&format!("f{size}.rs"), size)).collect();
        let named: Vec<&str> = largest(&files).iter().map(|file| file.path.as_str()).collect();
        assert_eq!(named, ["f7.rs", "f6.rs", "f5.rs", "f4.rs"]);
        assert_eq!(largest(&files[..5]).len(), 5, "five files fit without a count");
    }
}
