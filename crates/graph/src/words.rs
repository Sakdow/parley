use crate::route;
use aho_corasick::AhoCorasick;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// A word that more files contain says nothing about who reads it.
const MANY_FILES: u32 = 25;
const SHORT: usize = 4;

static USUAL: LazyLock<HashSet<&str>> = LazyLock::new(|| include_str!("usual.txt").split_whitespace().collect());

/// The rule for a name that is too common to prove that another repository reads it.
pub fn is_common(name: &str, files: u32) -> bool {
    let word = name.trim_matches('/').to_ascii_lowercase();
    word.len() < SHORT || files >= MANY_FILES || USUAL.contains(word.as_str())
}

/// Searches many names at once, as whole words.
pub struct Needles {
    count: usize,
    words: HashMap<String, usize>,
    /// Names that contain something else than letters, digits and `_`.
    phrases: Vec<(usize, Phrase)>,
    automaton: Option<AhoCorasick>,
}

enum Phrase {
    Plain(String),
    Route(route::Pattern),
}

impl Phrase {
    fn needle(&self) -> &str {
        match self {
            Self::Plain(text) => text,
            Self::Route(pattern) => &pattern.needle,
        }
    }
}

impl Needles {
    pub fn new<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut words = HashMap::new();
        let mut phrases = Vec::new();
        let mut count = 0;
        for (index, name) in names.into_iter().enumerate() {
            count += 1;
            if name.bytes().all(is_word) {
                words.insert(name.to_string(), index);
            } else if !name.starts_with('/') {
                phrases.push((index, Phrase::Plain(name.into())));
            } else if let Some(pattern) = route::Pattern::new(name) {
                phrases.push((index, Phrase::Route(pattern)));
            }
        }
        let automaton = (!phrases.is_empty())
            .then(|| AhoCorasick::new(phrases.iter().map(|(_, phrase)| phrase.needle())).ok())
            .flatten();
        Self { count, words, phrases, automaton }
    }

    pub fn count(&self) -> usize {
        self.count
    }

    /// Calls `hit` with the index of the name and the offset of each place where the text contains it.
    pub fn find(&self, text: &str, mut hit: impl FnMut(usize, usize)) {
        if !self.words.is_empty() {
            let bytes = text.as_bytes();
            let mut at = 0;
            while at < bytes.len() {
                let start = at;
                at += bytes[at..].iter().take_while(|byte| is_word(**byte)).count();
                if at > start
                    && let Some(index) = self.words.get(&text[start..at])
                {
                    hit(*index, start);
                }
                at += bytes[at..].iter().take_while(|byte| !is_word(**byte)).count();
            }
        }
        for found in self.automaton.iter().flat_map(|automaton| automaton.find_overlapping_iter(text)) {
            let (index, phrase) = &self.phrases[found.pattern().as_usize()];
            let is_hit = match phrase {
                Phrase::Plain(_) => is_alone(text, found.start(), found.end()),
                Phrase::Route(pattern) => pattern.is_in(line_at(text, found.start())),
            };
            if is_hit {
                hit(*index, found.start());
            }
        }
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

fn is_alone(text: &str, start: usize, end: usize) -> bool {
    let joins = |byte: &u8| is_word(*byte) || *byte == b'-';
    let bytes = text.as_bytes();
    !bytes[..start].last().is_some_and(joins) && !bytes.get(end).is_some_and(joins)
}

/// The line around an offset. A very long line gives only the part near the offset.
pub fn line_at(text: &str, at: usize) -> &str {
    const REACH: usize = 500;
    let from = text.floor_char_boundary(at.saturating_sub(REACH));
    let to = text.ceil_char_boundary((at + REACH).min(text.len()));
    let start = text[from..at].rfind('\n').map_or(from, |line| from + line + 1);
    let end = text[at..to].find('\n').map_or(to, |line| at + line);
    text[start..end].trim_end_matches('\r')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits(names: &[&str], text: &str) -> Vec<(usize, usize)> {
        let mut hits = Vec::new();
        Needles::new(names.iter().copied()).find(text, |index, at| hits.push((index, at)));
        hits.sort_unstable();
        hits
    }

    #[test]
    fn finds_whole_words_only() {
        assert_eq!(hits(&["full_text"], "row.full_text full_text_2 my_full_text ['full_text']"), [(0, 4), (0, 41)]);
        assert_eq!(hits(&["text", "full_text"], "full_text text"), [(0, 10), (1, 0)]);
        assert_eq!(hits(&["text"], "étext texté"), []);
    }

    #[test]
    fn finds_names_with_a_hyphen() {
        assert_eq!(hits(&["page-id"], "'page-id': 1, my-page-id, page-id-2"), [(0, 1)]);
    }

    #[test]
    fn finds_routes_in_their_line() {
        assert_eq!(hits(&["/pages/:id/lines"], "a\nfetch(`/pages/${id}/lines`)\nfetch('/lines')").len(), 1);
    }

    #[test]
    fn a_very_long_line_is_cut_around_the_name() {
        let text = format!("first\n{}full_text{}", "é".repeat(5_000), "é".repeat(5_000));
        let line = line_at(&text, text.find("full_text").unwrap());
        assert!(line.contains("full_text") && line.len() < 1_100);
        assert_eq!(line_at("a\r\nfull_text\r\nb", 3), "full_text");
    }

    #[test]
    fn a_common_name_is_short_usual_or_frequent() {
        for (name, files, expected) in [
            ("snippet", 0, true),
            ("Title", 0, true),
            ("/health", 0, true),
            ("uid", 0, true),
            ("full_text", 3, false),
            ("full_text", MANY_FILES, true),
            ("space_key", MANY_FILES - 1, false),
        ] {
            assert_eq!(is_common(name, files), expected, "{name}");
        }
    }
}
