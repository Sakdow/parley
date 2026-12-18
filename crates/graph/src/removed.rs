use crate::changes::{Change, Read};
use crate::map::Other;
use crate::outline::{Name, NameKind};
use crate::part::{Part, is_searchable, part};
use crate::route;
use crate::words::{self, Needles};
use protocol::{Anchor, DiffSide, Reader};
use rayon::prelude::*;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

/// The map shows these readers. The count of a point has no limit.
const MAX_READERS: usize = 50;
const MAX_READERS_OF_A_FILE: usize = 20;
/// A larger file is data.
const MAX_SEARCHED_BYTES: usize = 2_000_000;

/// The names that the changed files defined before and that none of them defines after, with their old place.
pub fn removed_names(changes: &[Change]) -> BTreeMap<String, Anchor> {
    let outline = |read: &Read| read.lang.is_some() || part(&read.path) == Part::Sql;
    let after = changes.iter().filter_map(|change| change.after.as_ref()).filter(|read| outline(read));
    let kept: HashSet<Cow<str>> = after.flat_map(|read| &read.outline.names).map(shape).collect();

    let mut removed: BTreeMap<String, Anchor> = BTreeMap::new();
    for change in changes {
        for name in change.before.iter().filter(|read| outline(read)).flat_map(|read| &read.outline.names) {
            if !kept.contains(&shape(name)) && !removed.contains_key(&name.text) {
                removed.insert(name.text.clone(), change.anchor(DiffSide::Old, name.line));
            }
        }
        // A migration can delete a column that the changed files never named before.
        let known: HashSet<&str> =
            change.before.iter().flat_map(|read| &read.outline.statements).map(|one| one.body.as_str()).collect();
        let statements = change.after.iter().flat_map(|read| &read.outline.statements);
        for (name, line) in statements.filter(|one| !known.contains(one.body.as_str())).flat_map(|one| &one.drops) {
            if !kept.contains(name.as_str()) && !removed.contains_key(name) {
                removed.insert(name.clone(), change.anchor(DiffSide::New, *line));
            }
        }
    }
    removed
}

/// A route stays the same when only the names of its parameters change.
fn shape(name: &Name) -> Cow<'_, str> {
    if name.kind == NameKind::Route { Cow::Owned(route::shape(&name.text)) } else { Cow::Borrowed(&name.text) }
}

/// Who reads a name in the other repositories.
#[derive(Debug, Default, Clone)]
pub struct Found {
    /// The first ones. The tests come last.
    pub readers: Vec<Reader>,
    pub total: u32,
    pub outside_tests: u32,
    pub repos: u32,
}

#[tracing::instrument(skip_all, fields(names = needles.count(), repos = others.len()))]
pub fn search(needles: &Needles, others: &[Other]) -> Vec<Found> {
    let count = needles.count();
    let mut found = vec![Found::default(); count];
    if count == 0 {
        return found;
    }
    let mut tests: Vec<Vec<Reader>> = vec![Vec::new(); count];
    for other in others {
        let files: Vec<String> = other.source.files().into_iter().filter(|path| is_searchable(path)).collect();
        let hits: Vec<FileHits> = files.par_iter().filter_map(|path| search_file(needles, other, path)).collect();
        let mut readers_here = vec![false; count];
        for file in hits {
            for (name, lines) in file.lines {
                let one = &mut found[name];
                one.total += lines.count;
                if file.is_test {
                    tests[name].extend(lines.readers);
                } else {
                    one.outside_tests += lines.count;
                    one.readers.extend(lines.readers);
                }
                readers_here[name] = true;
            }
        }
        found.iter_mut().zip(readers_here).for_each(|(one, here)| one.repos += u32::from(here));
    }
    for (one, tests) in found.iter_mut().zip(tests) {
        one.readers.extend(tests);
        one.readers.truncate(MAX_READERS);
    }
    found
}

struct FileHits {
    is_test: bool,
    lines: BTreeMap<usize, Lines>,
}

#[derive(Default)]
struct Lines {
    count: u32,
    last: u32,
    readers: Vec<Reader>,
}

fn search_file(needles: &Needles, other: &Other, path: &str) -> Option<FileHits> {
    let text = other.source.read(path).filter(|text| text.len() <= MAX_SEARCHED_BYTES)?;
    let mut places = Vec::new();
    needles.find(&text, |name, at| places.push((at, name)));
    if places.is_empty() {
        return None;
    }
    places.sort_unstable();

    let mut lines: BTreeMap<usize, Lines> = BTreeMap::new();
    let (mut line, mut counted) = (1, 0);
    for (at, name) in places {
        line += text[counted..at].matches('\n').count() as u32;
        counted = at;
        let hits = lines.entry(name).or_default();
        if hits.last == line {
            continue;
        }
        hits.last = line;
        hits.count += 1;
        if hits.readers.len() < MAX_READERS_OF_A_FILE {
            let content = words::line_at(&text, at);
            hits.readers.push(Reader { repo: other.name.into(), path: path.into(), line, text: content.into() });
        }
    }
    Some(FileHits { is_test: part(path) == Part::Test, lines })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Memory;

    fn find(names: &[&str], repos: &[(&str, Memory)]) -> Vec<Found> {
        let others: Vec<Other> = repos.iter().map(|(name, source)| Other { name, source }).collect();
        search(&Needles::new(names.iter().copied()), &others)
    }

    #[test]
    fn gives_each_line_once_and_the_tests_last() {
        let repo = Memory::new([
            ("a/row.test.ts", "expect(row.full_text)\n"),
            ("src/row.ts", "a\nif (row.full_text) use(row.full_text)\r\nrow.full_texts\nrow.full_text\n"),
            ("node_modules/x/index.js", "row.full_text\n"),
            ("README.md", "full_text\n"),
        ]);
        let found = &find(&["full_text", "absent"], &[("nodes", repo)])[..];
        let lines: Vec<_> =
            found[0].readers.iter().map(|one| (one.path.as_str(), one.line, one.text.as_str())).collect();
        assert_eq!(
            lines,
            [
                ("src/row.ts", 2, "if (row.full_text) use(row.full_text)"),
                ("src/row.ts", 4, "row.full_text"),
                ("a/row.test.ts", 1, "expect(row.full_text)"),
            ]
        );
        assert_eq!((found[0].total, found[0].outside_tests, found[0].repos), (3, 2, 1));
        assert_eq!(found[1].total, 0);
    }

    #[test]
    fn the_list_has_a_limit_and_the_count_has_none() {
        let files = (0..10).map(|index| (format!("{index}.ts"), "row.full_text\n".repeat(100)));
        let found = find(&["full_text"], &[("nodes", Memory::new(files))]);
        assert_eq!(found[0].readers.len(), MAX_READERS);
        assert_eq!(found[0].total, 1000);
    }

    #[test]
    fn counts_the_repositories() {
        let one = Memory::new([("a.py", "row['full_text']")]);
        let found = find(&["full_text"], &[("a", one.clone()), ("b", Memory::default()), ("c", one)]);
        assert_eq!(found[0].repos, 2);
    }
}
