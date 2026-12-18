//! The parts of a text that the user can fold: a node of the syntax tree that covers many rows.

use gpui_kit::component::input::{FoldRange, InputEdit, Rope};
use ropey::LineType;
use tree_sitter::{Node, Point, Tree};

/// At most one for each first row, in their order.
pub fn folds(tree: &Tree, text: &Rope) -> Vec<FoldRange> {
    let mut folds = Vec::new();
    collect(tree.root_node(), text, &mut folds);
    folds.sort_by_key(|fold| fold.start_line);
    folds.dedup_by_key(|fold| fold.start_line);
    folds
}

fn collect(node: Node, text: &Rope, folds: &mut Vec<FoldRange>) {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.start_position().row < child.end_position().row {
            folds.extend(fold(child, text));
            collect(child, text, folds);
        }
    }
}

/// The last row stays visible if it closes the bracket of the first row, or if more code follows the node on it. A node
/// that ends at the start of a row has nothing on this row.
fn fold(node: Node, text: &Rope) -> Option<FoldRange> {
    let (start, end) = (node.start_position().row, node.end_position());
    let stays = end.column == 0 || {
        let (first, last) = (row(text, start)?, row(text, end.row)?);
        closes(&first, &last) || has_code(last.get(end.column..)?)
    };
    let end = if stays { end.row } else { end.row + 1 };
    (end - start >= 2).then(|| FoldRange::new(start, end))
}

fn row(text: &Rope, row: usize) -> Option<String> {
    text.get_line(row, LineType::LF).map(|line| line.to_string())
}

fn closes(first: &str, last: &str) -> bool {
    let close = match first.trim_end().chars().last() {
        Some('(') => ')',
        Some('[') => ']',
        Some('{') => '}',
        _ => return false,
    };
    last.trim_start().starts_with(close)
}

fn has_code(rest: &str) -> bool {
    let rest = rest.trim_start_matches(|letter: char| letter.is_whitespace() || letter == ';' || letter == ',');
    !rest.is_empty() && !["--", "//", "#"].iter().any(|comment| rest.starts_with(comment))
}

/// The same change in the words of the parser.
pub fn edit(edit: &InputEdit) -> tree_sitter::InputEdit {
    let point = |point: gpui_kit::component::input::Point| Point::new(point.row, point.column);
    tree_sitter::InputEdit {
        start_byte: edit.start_byte,
        old_end_byte: edit.old_end_byte,
        new_end_byte: edit.new_end_byte,
        start_position: point(edit.start_position),
        old_end_position: point(edit.old_end_position),
        new_end_position: point(edit.new_end_position),
    }
}

#[cfg(test)]
mod tests {
    use super::super::grammar::Grammar;
    use gpui_kit::component::input::Rope;

    fn folds(language: &str, text: &str) -> Vec<(usize, usize)> {
        let mut grammar = Grammar::take(language);
        grammar.read(&Rope::from(text));
        let folds = grammar.folds().iter().map(|fold| (fold.start_line, fold.end_line)).collect();
        grammar.give_back();
        folds
    }

    #[test]
    fn the_row_that_closes_a_bracket_stays() {
        assert_eq!(folds("rust", "fn main() {\n    let x = 1;\n}\n"), [(0, 2)]);
        assert_eq!(folds("json", "{\n  \"a\": 1,\n  \"b\": 2\n}"), [(0, 3)]);
    }

    #[test]
    fn a_text_without_brackets_hides_its_last_row() {
        assert_eq!(folds("sql", "SELECT id\nFROM users\nWHERE id = 1; -- done\n"), [(0, 3), (1, 3)]);
        assert_eq!(folds("sql", "SELECT 1\nFROM t\nWHERE a = 1; SELECT 3\n"), [(0, 2)]);
    }

    #[test]
    fn a_title_keeps_the_next_one_visible() {
        let text = "## Test\n\n### Level 3\n\n## Next Week\n\n### Thursday\n";
        assert_eq!(folds("markdown", text), [(0, 4), (2, 4), (4, 7)]);
    }

    #[test]
    fn one_row_is_not_a_fold() {
        assert!(folds("sql", "SELECT 1;\n").is_empty());
    }
}
