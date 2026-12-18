use crate::pattern::{self, Columns, Error, Lines};
use crate::{Cancel, RepoRoot};
use grep::searcher::Searcher;
use protocol::{Grep, Place};
use std::io::{self, Read};

/// The text of a result has at most this number of bytes. The column stays correct.
const LONGEST_TEXT: usize = 500;

/// The places of a text, in the order of `roots`, of the paths and of the lines. A line with two matches gives two places.
/// The search stops at `query.limit`. It reads the repositories of `roots`, not those of `query.repos`.
/// A cancelled search gives an incomplete list.
#[tracing::instrument(skip_all, fields(roots = roots.len(), files, places))]
pub fn grep(roots: &[RepoRoot], query: &Grep, cancel: &Cancel) -> Result<Vec<Place>, Error> {
    let limit = query.limit as usize;
    if query.pattern.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let matcher = pattern::matcher(query)?;
    let files = pattern::files(roots, &query.globs, cancel)?;

    let places = pattern::search(&files, limit, cancel, |searcher: &mut Searcher, file| {
        let (repo, root) = &roots[file.root];
        let mut places = Vec::new();
        let Ok(reader) = std::fs::File::open(root.join(&file.path)) else { return places };
        let mut lines = Lines::new(|number, _, line: &[u8]| {
            let mut columns = Columns::new(line);
            let text = cut(line);
            places.extend(pattern::offsets(&matcher, line, limit - places.len()).into_iter().map(|offset| Place {
                repo: repo.clone(),
                path: file.path.clone(),
                line: number,
                column: columns.at(offset),
                text: text.clone(),
            }));
            places.len() < limit
        });
        let result = searcher.search_reader(&matcher, Stoppable { reader, cancel }, &mut lines);
        let binary = lines.binary;
        if let Err(error) = result {
            tracing::debug!(%error, "The search left a file out.");
        }
        if binary { Vec::new() } else { places }
    });
    let places: Vec<_> = places.into_iter().flat_map(|(_, places)| places).collect();
    tracing::Span::current().record("files", files.len()).record("places", places.len());
    Ok(places)
}

fn cut(line: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(&line[..line.len().min(LONGEST_TEXT + 4)]).into_owned();
    text.truncate(text.floor_char_boundary(LONGEST_TEXT));
    text
}

/// A large file without a match never calls the sink, so only its reader can stop the search.
struct Stoppable<'a, R> {
    reader: R,
    cancel: &'a Cancel,
}

impl<R: Read> Read for Stoppable<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() { Ok(0) } else { self.reader.read(buffer) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_cut_at_a_character() {
        assert_eq!(cut(b"short"), "short");
        assert_eq!(cut("é".repeat(1_000).as_bytes()), "é".repeat(LONGEST_TEXT / 2));
        assert_eq!(cut(format!("a{}", "日".repeat(1_000)).as_bytes()).len(), 499);
        assert_eq!(cut(b"a\xffb"), "a\u{fffd}b");
    }
}
