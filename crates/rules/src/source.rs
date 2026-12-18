use anyhow::{Context as _, Result};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::{path::PathBuf, str::FromStr as _};

/// A piece of code, with the groups opened: `f(x)` gives `f`, `(`, `x` and `)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub text: String,
    pub line: usize,
    /// In a `#[cfg(test)]` item.
    pub test: bool,
    pub literal: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Comment {
    pub text: String,
    pub line: usize,
    pub lines: usize,
    /// `//!`
    pub header: bool,
}

/// A Rust file of the repository.
pub struct Source {
    pub path: PathBuf,
    pub package: String,
    pub text: String,
    pub tokens: Vec<Token>,
    pub comments: Vec<Comment>,
    /// A file outside the app: in `tests/`, `benches/` or `examples/`, or a module named `tests`.
    pub for_tests: bool,
}

impl Source {
    pub fn parse(path: PathBuf, package: String, text: String) -> Result<Self> {
        let stream = TokenStream::from_str(&text).map_err(|e| anyhow::anyhow!("{e}"));
        let stream = stream.with_context(|| format!("{} is not correct Rust", path.display()))?;
        let mut reader = Reader { tokens: Vec::new(), spans: Vec::new() };
        reader.read(stream, false);
        let comments = comments(&text, &reader.spans);
        let for_tests = path.components().any(|part| {
            ["tests", "benches", "examples", "tests.rs", "fixtures.rs"]
                .contains(&part.as_os_str().to_string_lossy().as_ref())
        });
        Ok(Self { path, package, text, tokens: reader.tokens, comments, for_tests })
    }

    pub fn code(&self) -> impl Iterator<Item = (usize, &Token)> {
        self.tokens.iter().enumerate().filter(|(_, token)| !token.test && !self.for_tests)
    }

    /// The lines outside the `#[cfg(test)]` items.
    pub fn lines_of_code(&self) -> usize {
        let first_test = self.tokens.iter().find(|token| token.test).map_or(usize::MAX, |token| token.line);
        self.text.lines().count().min(first_test)
    }
}

struct Reader {
    tokens: Vec<Token>,
    /// The bytes of each token, for the search of the comments between them.
    spans: Vec<(usize, usize)>,
}

impl Reader {
    fn push(&mut self, text: String, span: proc_macro2::Span, test: bool, literal: bool) {
        let bytes = span.byte_range();
        self.spans.push((bytes.start, bytes.end));
        self.tokens.push(Token { text, line: span.start().line, test, literal });
    }

    fn read(&mut self, stream: TokenStream, test: bool) {
        let mut in_test = false;
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (index, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Group(group) => {
                    let (open, close) = match group.delimiter() {
                        Delimiter::Parenthesis => ("(", ")"),
                        Delimiter::Brace => ("{", "}"),
                        Delimiter::Bracket => ("[", "]"),
                        Delimiter::None => ("", ""),
                    };
                    let is_attribute =
                        matches!(trees.get(index.wrapping_sub(1)), Some(TokenTree::Punct(p)) if p.as_char() == '#');
                    if is_attribute && group.stream().to_string().replace(' ', "").starts_with("cfg(test") {
                        in_test = true;
                    }
                    self.push(open.into(), group.span_open(), test || in_test, false);
                    self.read(group.stream(), test || in_test);
                    self.push(close.into(), group.span_close(), test || in_test, false);
                    if group.delimiter() == Delimiter::Brace {
                        in_test = false;
                    }
                }
                TokenTree::Ident(ident) => self.push(ident.to_string(), ident.span(), test || in_test, false),
                TokenTree::Punct(punct) => {
                    self.push(punct.as_char().to_string(), punct.span(), test || in_test, false);
                    if punct.as_char() == ';' {
                        in_test = false;
                    }
                }
                TokenTree::Literal(literal) => self.push(literal.to_string(), literal.span(), test || in_test, true),
            }
        }
    }
}

/// The parser drops the comments, so they are the text between two tokens. A doc comment is a token that
/// starts with `/`.
fn comments(text: &str, spans: &[(usize, usize)]) -> Vec<Comment> {
    let mut pieces: Vec<(usize, &str)> = Vec::new();
    let mut spans = spans.to_vec();
    spans.sort_unstable();
    spans.dedup();
    let mut at = 0;
    let mut docs = usize::MAX;
    for (start, end) in spans {
        if start > at {
            pieces.push((at, &text[at..start]));
        }
        let token = text.get(start..end).unwrap_or_default();
        if start != docs && (token.starts_with("//") || token.starts_with("/*")) {
            pieces.push((start, token));
            docs = start;
        }
        at = at.max(end);
    }
    pieces.push((at, text.get(at..).unwrap_or_default()));

    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
    let mut found: Vec<Comment> = Vec::new();
    for (offset, piece) in pieces.into_iter().filter(|(_, piece)| piece.contains("//")) {
        let first = starts.partition_point(|start| *start <= offset);
        let after_code = !text[starts[first - 1]..offset].trim().is_empty();
        for (index, line) in piece.lines().enumerate() {
            let Some(content) = line.trim_start().strip_prefix("//") else { continue };
            let header = content.starts_with('!');
            let content = content.trim_start_matches(['/', '!']).trim();
            let number = first + index;
            match found.last_mut() {
                Some(last)
                    if last.line + last.lines == number && last.header == header && !(index == 0 && after_code) =>
                {
                    last.text.push('\n');
                    last.text.push_str(content);
                    last.lines += 1;
                }
                _ => found.push(Comment { text: content.into(), line: number, lines: 1, header }),
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(text: &str) -> Source {
        Source::parse("a.rs".into(), "a".into(), text.into()).unwrap()
    }

    #[test]
    fn a_comment_is_not_a_string() {
        let file = source(
            "//! The crate.\n\n/// Two lines\n/// of docs.\nfn a() {\n    // why\n    let url = \"http://x\"; // end\n}\n",
        );
        let found: Vec<_> = file.comments.iter().map(|c| (c.line, c.lines, c.text.as_str())).collect();
        assert_eq!(found, [(1, 1, "The crate."), (3, 2, "Two lines\nof docs."), (6, 1, "why"), (7, 1, "end")]);
    }

    #[test]
    fn the_test_items_are_known() {
        let file = source("fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() {}\n}\nfn c() {}\n");
        let names: Vec<_> = file.code().map(|(_, t)| t.text.clone()).filter(|t| t.len() == 1).collect();
        assert!(names.contains(&"a".into()) && names.contains(&"c".into()) && !names.contains(&"b".into()));
    }
}
