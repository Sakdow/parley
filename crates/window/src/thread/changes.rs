//! The files of the last turn that changed files, on one line under its last text. Their diff, the revert of a block
//! and the remarks on lines are in the panel. An earlier turn has only the size of its changes.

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
        let turn = self.turn(at, cx).and_then(|turn| Some((turn, turn.changed.first()?)));
        let Some((turn, first)) = turn else { return div().into_any_element() };
        let review = Target::Changes { repo: first.repo.clone(), path: None, turn: true };
        let (added, removed) = lines(&turn.changed);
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

    pub(super) fn past_changes(&mut self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let turn = self.turn(at, cx).and_then(|turn| Some((turn, turn.changed.first()?)));
        let Some((turn, first)) = turn else { return div().into_any_element() };
        let faint = cx.colors().text_faint;
        let (added, removed) = lines(&turn.changed);
        let target = Target::Changes { repo: first.repo.clone(), path: Some(first.path.clone()), turn: false };
        Row::new(("past-changes", at as usize))
            .px(px(0.))
            .text_color(faint)
            .start(icon(Icon::Changes).size(px(size::ICON_SMALL)))
            .child(format!("Changed {}", words::size_of(turn.changed.len(), added, removed)))
            .end(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)))
            .on_click(go::go(target))
            .into_any_element()
    }
}

/// The lines that the files add and remove.
fn lines(files: &[FileStat]) -> (u32, u32) {
    files.iter().fold((0, 0), |sum, file| (sum.0 + file.added, sum.1 + file.removed))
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
        FileStat { repo: "repo".into(), path: path.into(), old_path: None, added, removed: 0 }
    }

    #[test]
    fn the_line_names_the_largest_files_and_counts_the_others() {
        let files: Vec<FileStat> = (1..=7).map(|size| file(&format!("f{size}.rs"), size)).collect();
        let named: Vec<&str> = largest(&files).iter().map(|file| file.path.as_str()).collect();
        assert_eq!(named, ["f7.rs", "f6.rs", "f5.rs", "f4.rs"]);
        assert_eq!(largest(&files[..5]).len(), 5, "five files fit without a count");
    }
}
