use crate::pattern::{self, Columns, Error, Lines};
use crate::{Cancel, RepoRoot};
use grep::matcher::{Captures, Matcher};
use grep::regex::RegexMatcher;
use grep::searcher::Searcher;
use protocol::{Grep, RepoId, TextEdit};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Replaced {
    /// The edits of each repository that has some. All the positions are those of the files before the replacement.
    pub repos: Vec<(RepoId, Vec<TextEdit>)>,
    /// The files that stay unchanged because of an error, with its cause.
    pub failed: Vec<(RepoId, String, String)>,
}

struct Edit {
    bytes: Range<usize>,
    /// The hash of the file that has these bytes.
    content: u64,
    edit: TextEdit,
}

/// Replaces the matches of `query`. If `dry` is true, no file changes. The same call with `dry` false then does the same
/// edits, at most `query.limit`. With `query.regex`, `$1` and `${name}` give the text of a group and `$$` gives a dollar.
/// A file that is not UTF-8 stays unchanged. A cancelled call changes nothing.
#[tracing::instrument(skip_all, fields(roots = roots.len(), dry, files))]
pub fn replace(
    roots: &[RepoRoot],
    query: &Grep,
    replacement: &str,
    dry: bool,
    cancel: &Cancel,
) -> Result<Replaced, Error> {
    let limit = query.limit as usize;
    if query.pattern.is_empty() || limit == 0 {
        return Ok(Replaced::default());
    }
    let matcher = pattern::matcher(query)?;
    let files = pattern::files(roots, &query.globs, cancel)?;
    let found = pattern::search(&files, limit, cancel, |searcher, file| {
        let Ok(content) = std::fs::read(roots[file.root].1.join(&file.path)) else { return Vec::new() };
        edits(searcher, &matcher, &file.path, &content, (replacement, query.regex), limit)
    });
    tracing::Span::current().record("files", found.len());
    if cancel.is_cancelled() {
        return Ok(Replaced::default());
    }

    let mut replaced = Replaced::default();
    for (index, edits) in found {
        let file = &files[index];
        let (repo, root) = &roots[file.root];
        if !dry && let Err(error) = write(&root.join(&file.path), &edits) {
            replaced.failed.push((repo.clone(), file.path.clone(), error.to_string()));
            continue;
        }
        let edits = edits.into_iter().map(|edit| edit.edit);
        match replaced.repos.last_mut() {
            Some((last, all)) if last == repo => all.extend(edits),
            _ => replaced.repos.push((repo.clone(), edits.collect())),
        }
    }
    Ok(replaced)
}

fn edits(
    searcher: &mut Searcher,
    matcher: &RegexMatcher,
    path: &str,
    content: &[u8],
    (replacement, groups): (&str, bool),
    limit: usize,
) -> Vec<Edit> {
    let mut edits = Vec::new();
    if content.contains(&0) || std::str::from_utf8(content).is_err() {
        return edits;
    }
    let hash = hash(content);
    let Ok(mut captures) = matcher.new_captures() else { return edits };
    let mut lines = Lines::new(|number, offset, line: &[u8]| {
        let mut columns = Columns::new(line);
        let _ = matcher.captures_iter(line, &mut captures, |captures| {
            let Some(found) = captures.get(0) else { return true };
            let mut text = Vec::new();
            if groups {
                captures.interpolate(|name| matcher.capture_index(name), line, replacement.as_bytes(), &mut text);
            } else {
                text.extend(replacement.bytes());
            }
            let (from, to) = (columns.at(found.start()), columns.at(found.end()));
            edits.push(Edit {
                bytes: offset + found.start()..offset + found.end(),
                content: hash,
                edit: TextEdit {
                    path: path.into(),
                    from: (number, from),
                    to: (number, to),
                    text: String::from_utf8_lossy(&text).into_owned(),
                },
            });
            edits.len() < limit
        });
        edits.len() < limit
    });
    if let Err(error) = searcher.search_slice(matcher, content, &mut lines) {
        tracing::debug!(%error, "The replacement left a file out.");
    }
    edits
}

/// Writes a new file and gives it the name of the old one, so a failure leaves the old one complete.
fn write(path: &Path, edits: &[Edit]) -> io::Result<()> {
    let content = std::fs::read(path)?;
    let hash = hash(&content);
    let mut new = Vec::with_capacity(content.len());
    let mut end = 0;
    for edit in edits {
        if edit.content != hash {
            return Err(io::Error::other("The file changed during the replacement. Start the replacement again."));
        }
        new.extend_from_slice(&content[end..edit.bytes.start]);
        new.extend_from_slice(edit.edit.text.as_bytes());
        end = edit.bytes.end;
    }
    new.extend_from_slice(&content[end..]);

    let folder = path.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(&new)?;
    file.as_file().set_permissions(std::fs::metadata(path)?.permissions())?;
    file.persist(path)?;
    Ok(())
}

fn hash(content: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(content);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use grep::regex::RegexMatcherBuilder;

    fn result(pattern: &str, replacement: &str, regex: bool, content: &str) -> (String, Vec<TextEdit>) {
        let query =
            Grep { repos: vec![], pattern: pattern.into(), regex, case: true, word: false, globs: vec![], limit: 100 };
        let matcher = pattern::matcher(&query).unwrap();
        let edits = edits(&mut pattern::searcher(), &matcher, "a", content.as_bytes(), (replacement, regex), 100);
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), content).unwrap();
        write(file.path(), &edits).unwrap();
        (std::fs::read_to_string(file.path()).unwrap(), edits.into_iter().map(|edit| edit.edit).collect())
    }

    #[test]
    fn plain_text_has_no_groups() {
        let (text, edits) = result("a.b", "$1", false, "a.b axb\n\nééa.b");
        assert_eq!(text, "$1 axb\n\néé$1");
        assert_eq!((edits[0].from, edits[0].to), ((1, 1), (1, 4)));
        assert_eq!((edits[1].from, edits[1].to), ((3, 3), (3, 6)));
    }

    #[test]
    fn groups_names_and_dollars() {
        assert_eq!(result(r"(\w+)_(?<kind>id|key)", "${kind}_$1$$", true, "user_id, api_key").0, "id_user$, key_api$");
        assert_eq!(result(r"(\w+)-(\w+)", "$2-$1", true, "a-b").0, "b-a");
    }

    #[test]
    fn line_ends_and_empty_matches() {
        assert_eq!(result("$", ";", true, "a\r\nb\n").0, "a;\r\nb;\n");
        assert_eq!(result("^", "// ", true, "a\nb").0, "// a\n// b");
        assert_eq!(result("a", "", true, "banana").0, "bnn");
    }

    #[test]
    fn a_file_that_changed_stays_unchanged() {
        let matcher = RegexMatcherBuilder::new().crlf(true).build("a").unwrap();
        let edits = edits(&mut pattern::searcher(), &matcher, "x", b"a", ("b", false), 9);
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "xa").unwrap();
        assert!(write(file.path(), &edits).unwrap_err().to_string().contains("changed"));
        assert_eq!(std::fs::read(file.path()).unwrap(), b"xa");
    }

    #[test]
    fn binary_and_other_encodings_stay_unchanged() {
        assert!(result("a", "b", true, "a\0a").1.is_empty());
        let matcher = RegexMatcherBuilder::new().crlf(true).build("a").unwrap();
        assert!(edits(&mut pattern::searcher(), &matcher, "x", b"a\xff", ("b", false), 9).is_empty());
    }
}
