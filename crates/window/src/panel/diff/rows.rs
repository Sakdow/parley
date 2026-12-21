//! What the list shows, in order. It only counts and places, so it stays fast for a very large diff.

use super::file::{Block, File};
use protocol::{DiffSide, FileStatus};
use std::{collections::HashMap, ops::Range};
use ui::prelude::SharedString;

/// The lines that an excerpt shows before and after its line.
const BEFORE: usize = 3;
const AFTER: usize = 2;

/// A line of a file, before or after the change.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spot {
    pub path: SharedString,
    pub side: DiffSide,
    pub line: u32,
}

/// The number that the view gives to a key or to a title. It stays the same when the list changes.
pub type Name = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    File(u32),
    Gap {
        file: u32,
        block: u32,
    },
    Line {
        file: u32,
        block: u32,
        line: u32,
    },
    /// The head of a block of changed lines, with its actions.
    Block {
        file: u32,
        block: u32,
    },
    /// What the owner draws.
    Note(Name),
    /// Why a file shows no line.
    Quiet(u32),
    End(u32),
    Title(Name),
    /// The line that an excerpt shows.
    Excerpt(Name),
}

impl Row {
    /// The keyboard stops on these rows. A note has its own buttons.
    pub fn takes_cursor(self) -> bool {
        matches!(self, Self::File(_) | Self::Gap { .. } | Self::Line { .. })
    }
}

/// One part of the short view, in the order of the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Title(Name),
    Note(Name),
    /// A note with the lines around its place.
    Excerpt(Name),
}

type Places<'a> = HashMap<(&'a str, DiffSide, u32), Vec<Name>>;

fn places<'a>(notes: &'a [(Name, Spot)]) -> Places<'a> {
    let mut places = Places::new();
    for (name, spot) in notes {
        places.entry((spot.path.as_ref(), spot.side, spot.line)).or_default().push(*name);
    }
    places
}

/// All the files, one below the other.
pub fn all(files: &[impl AsRef<File>], notes: &[(Name, Spot)], is_folded: impl Fn(u32) -> bool) -> Vec<Row> {
    let mut places = places(notes);
    let mut rows = Vec::new();
    for (index, file) in files.iter().map(AsRef::as_ref).enumerate() {
        let index = index as u32;
        rows.push(Row::File(index));
        if is_folded(index) {
            continue;
        }
        let mut place = |rows: &mut Vec<Row>, side: DiffSide, line: Option<u32>| {
            if places.is_empty() {
                return;
            }
            if let Some(names) = line.and_then(|line| places.remove(&(file.path.as_ref(), side, line))) {
                rows.extend(names.into_iter().map(Row::Note));
            }
        };
        for (block_index, block) in file.blocks.iter().enumerate() {
            let block_index = block_index as u32;
            match block {
                Block::Lines(lines) => {
                    for (line_index, line) in lines.iter().enumerate() {
                        rows.push(Row::Line { file: index, block: block_index, line: line_index as u32 });
                        place(&mut rows, DiffSide::Old, line.old);
                        place(&mut rows, DiffSide::New, line.new);
                    }
                }
                Block::Gap(_) => rows.push(Row::Gap { file: index, block: block_index }),
            }
        }
        if quiet(file).is_some() {
            rows.push(Row::Quiet(index));
        }
        let mut lost: Vec<_> = notes
            .iter()
            .filter(|(_, spot)| spot.path == file.path)
            .filter(|(_, spot)| places.contains_key(&(spot.path.as_ref(), spot.side, spot.line)))
            .map(|(name, spot)| (spot.line, *name))
            .collect();
        lost.sort_unstable();
        rows.extend(lost.into_iter().map(|(_, name)| Row::Note(name)));
        rows.push(Row::End(index));
    }
    rows
}

/// Only the parts that the owner chose.
pub fn short(files: &[impl AsRef<File>], notes: &[(Name, Spot)], parts: &[Part]) -> Vec<Row> {
    let mut rows = Vec::new();
    for part in parts {
        match *part {
            Part::Title(name) => rows.push(Row::Title(name)),
            Part::Note(name) => rows.push(Row::Note(name)),
            Part::Excerpt(name) => {
                rows.push(Row::Excerpt(name));
                let spot = notes.iter().find(|(other, _)| *other == name).map(|(_, spot)| spot);
                match spot.and_then(|spot| find(files, spot)) {
                    Some((file, block, line, count)) => {
                        let row = |line: usize| Row::Line { file, block, line: line as u32 };
                        rows.extend((line.saturating_sub(BEFORE)..=line).map(row));
                        rows.push(Row::Note(name));
                        rows.extend((line + 1..count.min(line + 1 + AFTER)).map(row));
                    }
                    None => rows.push(Row::Note(name)),
                }
            }
        }
    }
    rows
}

/// The file, the block and the line of a spot, with the number of lines of the block.
pub fn find(files: &[impl AsRef<File>], spot: &Spot) -> Option<(u32, u32, usize, usize)> {
    let index = files.iter().position(|file| file.as_ref().path == spot.path)?;
    files[index].as_ref().blocks.iter().enumerate().find_map(|(block, content)| match content {
        Block::Lines(lines) => {
            let line = lines.iter().position(|line| {
                Some(spot.line)
                    == match spot.side {
                        DiffSide::Old => line.old,
                        DiffSide::New => line.new,
                    }
            })?;
            Some((index as u32, block as u32, line, lines.len()))
        }
        Block::Gap(_) => None,
    })
}

/// The row of a line that the owner knows only by its number. A line of the new file wins.
pub fn row_of(rows: &[Row], files: &[impl AsRef<File>], file: u32, line: u32) -> Option<usize> {
    let content = files.get(file as usize)?.as_ref();
    let start = rows.iter().position(|row| *row == Row::File(file))?;
    let of_file = || rows.iter().enumerate().skip(start).take_while(|(_, row)| !matches!(row, Row::End(_)));
    let at = |matches: &dyn Fn(Row) -> bool| of_file().find(|(_, row)| matches(**row)).map(|(index, _)| index);
    let is_line = |row: Row, side: DiffSide| match row {
        Row::Line { block, line: index, .. } => content.line(block, index).is_some_and(|found| match side {
            DiffSide::New => found.new == Some(line),
            DiffSide::Old => found.old == Some(line),
        }),
        _ => false,
    };
    let in_gap = |row: Row| match row {
        Row::Gap { block, .. } => content
            .gap(block)
            .is_some_and(|gap| line >= gap.new && gap.count.is_none_or(|count| line < gap.new + count)),
        _ => false,
    };
    at(&|row| is_line(row, DiffSide::New)).or_else(|| at(&|row| is_line(row, DiffSide::Old))).or_else(|| at(&in_gap))
}

/// Why a file has no line to show.
pub fn quiet(file: &File) -> Option<&'static str> {
    if file.binary {
        Some("Not a text file.")
    } else if file.cut {
        Some("Too many changes to show here.")
    } else if !file.blocks.is_empty() {
        None
    } else if file.status == FileStatus::Renamed {
        Some("Renamed. Content unchanged.")
    } else {
        Some("Content unchanged.")
    }
}

/// Puts a head over each block of changed lines.
pub fn with_heads(rows: Vec<Row>, files: &[impl AsRef<File>]) -> Vec<Row> {
    let mut all = Vec::with_capacity(rows.len() + files.len() * 2);
    for row in rows {
        if let Row::Line { file, block, line: 0 } = row
            && files.get(file as usize).is_some_and(|found| found.as_ref().start(block).is_some())
        {
            all.push(Row::Block { file, block });
        }
        all.push(row);
    }
    all
}

/// The part that changed between two lists of rows, and its new length.
pub fn changed(old: &[Row], new: &[Row]) -> Option<(Range<usize>, usize)> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let range = start..old.len() - end;
    let count = new.len() - end - start;
    (!range.is_empty() || count > 0).then_some((range, count))
}

#[cfg(test)]
mod tests {
    use super::{
        super::file::tests::{diff, hunk},
        *,
    };
    use std::sync::Arc;
    use ui::prelude::test;

    fn files() -> Vec<Arc<File>> {
        let a = diff("a.py", vec![hunk(1, 1, "", &[" a", "-b", "+B", " c", " d", " e"])]);
        let mut b = diff("b.png", Vec::new());
        b.binary = true;
        [a, b].into_iter().map(|diff| Arc::new(File::new(diff))).collect()
    }

    fn spot(path: &str, side: DiffSide, line: u32) -> Spot {
        Spot { path: path.to_string().into(), side, line }
    }

    fn line(line: u32) -> Row {
        Row::Line { file: 0, block: 0, line }
    }

    #[test]
    fn a_note_sits_under_its_line() {
        let notes = [(7, spot("a.py", DiffSide::Old, 2)), (8, spot("a.py", DiffSide::New, 2))];
        let rows = all(&files(), &notes, |_| false);
        assert_eq!(rows[..6], [Row::File(0), line(0), line(1), Row::Note(7), line(2), Row::Note(8)]);
        assert_eq!(rows[rows.len() - 3..], [Row::File(1), Row::Quiet(1), Row::End(1)]);
        let headed = with_heads(rows.clone(), &files());
        assert_eq!(headed[..3], [Row::File(0), Row::Block { file: 0, block: 0 }, line(0)], "a head over each block");
        assert_eq!(headed.len(), rows.len() + 1);
    }

    #[test]
    fn a_note_on_a_hidden_line_stays_in_its_file() {
        let rows = all(&files(), &[(7, spot("a.py", DiffSide::New, 400))], |_| false);
        let end = rows.iter().position(|row| *row == Row::End(0)).unwrap_or_default();
        assert_eq!(rows[end - 1], Row::Note(7));
    }

    #[test]
    fn a_folded_file_is_one_row() {
        let rows = all(&files(), &[(7, spot("a.py", DiffSide::New, 2))], |file| file == 0);
        assert_eq!(rows[..2], [Row::File(0), Row::File(1)]);
    }

    #[test]
    fn an_excerpt_has_the_lines_around_its_note() {
        let notes = [(7, spot("a.py", DiffSide::New, 2)), (8, spot("gone.py", DiffSide::New, 2))];
        let rows = short(&files(), &notes, &[Part::Note(1), Part::Excerpt(7), Part::Title(2), Part::Excerpt(8)]);
        let expected = [
            Row::Note(1),
            Row::Excerpt(7),
            line(0),
            line(1),
            line(2),
            Row::Note(7),
            line(3),
            line(4),
            Row::Title(2),
            Row::Excerpt(8),
            Row::Note(8),
        ];
        assert_eq!(rows, expected);
    }

    #[test]
    fn a_line_number_finds_its_row() {
        let files = files();
        let rows = all(&files, &[], |_| false);
        assert_eq!(row_of(&rows, &files, 0, 2), Some(3));
        assert_eq!(row_of(&rows, &files, 0, 900), rows.iter().position(|row| matches!(row, Row::Gap { .. })));
        assert_eq!(row_of(&rows, &files, 1, 1), None);
    }

    #[test]
    fn only_the_new_part_changes() {
        let files = files();
        let before = all(&files, &[], |_| false);
        let after = all(&files, &[(7, spot("a.py", DiffSide::New, 2))], |_| false);
        assert_eq!(changed(&before, &after), Some((4..4, 1)));
        assert_eq!(changed(&after, &after), None);
    }
}
