use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// A candidate that has the letters of the text in the same order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// The position in the list of the candidates.
    pub index: usize,
    /// Comparable only inside one call.
    pub score: u32,
    /// Byte ranges to highlight, in order.
    pub hits: Vec<(u32, u32)>,
}

/// Ranks the candidates that match, best first. Spaces divide the text into words, and each word must match. The search
/// ignores the case and prefers consecutive letters, the start of a word and the start of the candidate. An empty text
/// gives all the candidates in their order.
pub fn fuzzy<T: AsRef<str>>(text: &str, candidates: &[T]) -> Vec<Match> {
    let mut scorer = Scorer::new(text);
    let mut matches: Vec<Match> = candidates
        .iter()
        .enumerate()
        .filter_map(|(index, candidate)| {
            let mut chars = Vec::new();
            let score = scorer.score_with_hits(candidate.as_ref(), &mut chars)?;
            Some(Match { index, score, hits: ranges(candidate.as_ref(), &mut chars) })
        })
        .collect();
    if !scorer.words().is_empty() {
        matches.sort_by_key(|found| (std::cmp::Reverse(found.score), candidates[found.index].as_ref().len()));
    }
    matches
}

/// Points for each letter after the first one if the candidate has the word as it is. Without them, some starts of words
/// far from each other win against a part of a word.
const LITERAL: usize = 6;

pub(crate) struct Scorer {
    pattern: Pattern,
    words: Vec<String>,
    matcher: Matcher,
    buffer: Vec<char>,
}

impl Scorer {
    pub fn new(text: &str) -> Self {
        let mut config = Config::DEFAULT;
        config.prefer_prefix = true;
        let pattern = Pattern::new(text, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
        Self {
            words: pattern.atoms.iter().map(|word| word.needle_text().to_string()).collect(),
            pattern,
            matcher: Matcher::new(config),
            buffer: Vec::new(),
        }
    }

    /// The words of the text, in lower case.
    pub fn words(&self) -> &[String] {
        &self.words
    }

    /// The score of one word of the text.
    pub fn word(&mut self, word: usize, text: &str) -> Option<u32> {
        let score = self.pattern.atoms[word].score(haystack(text, &mut self.buffer), &mut self.matcher)?;
        Some(u32::from(score) + self.literal(word, text))
    }

    /// Adds the numbers of the matched characters to `chars`.
    pub fn word_hits(&mut self, word: usize, text: &str, chars: &mut Vec<u32>) -> Option<u32> {
        let score = self.pattern.atoms[word].indices(haystack(text, &mut self.buffer), &mut self.matcher, chars)?;
        Some(u32::from(score) + self.literal(word, text))
    }

    fn score_with_hits(&mut self, text: &str, chars: &mut Vec<u32>) -> Option<u32> {
        (0..self.words.len()).map(|word| self.word_hits(word, text, chars)).sum()
    }

    fn literal(&self, word: usize, text: &str) -> u32 {
        let word = self.words[word].as_bytes();
        let found = word.len() > 1 && text.as_bytes().windows(word.len()).any(|part| part.eq_ignore_ascii_case(word));
        if found { (LITERAL * (word.len() - 1)) as u32 } else { 0 }
    }
}

/// One element for each `char`, so an index of the matcher is the number of a `char`.
fn haystack<'a>(text: &'a str, buffer: &'a mut Vec<char>) -> Utf32Str<'a> {
    if text.is_ascii() {
        return Utf32Str::Ascii(text.as_bytes());
    }
    buffer.clear();
    buffer.extend(text.chars());
    Utf32Str::Unicode(buffer)
}

/// The byte ranges of some characters.
pub(crate) fn ranges(text: &str, chars: &mut Vec<u32>) -> Vec<(u32, u32)> {
    chars.sort_unstable();
    chars.dedup();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    let mut wanted = chars.iter().peekable();
    for (number, (start, char)) in (0..).zip(text.char_indices()) {
        if wanted.next_if(|wanted| **wanted == number).is_none() {
            if wanted.peek().is_none() {
                break;
            }
            continue;
        }
        let (start, end) = (start as u32, (start + char.len_utf8()) as u32);
        match ranges.last_mut() {
            Some(last) if last.1 == start => last.1 = end,
            _ => ranges.push((start, end)),
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(text: &str, candidates: &[&'static str]) -> Vec<&'static str> {
        fuzzy(text, candidates).into_iter().map(|found| candidates[found.index]).collect()
    }

    #[test]
    fn best_first() {
        assert_eq!(order("new", &["Renew", "Open a window", "New thread", "Delete"]), ["New thread", "Renew"]);
        assert_eq!(order("ot", &["Boat", "Open terminal"]), ["Open terminal", "Boat"]);
        assert_eq!(order("set", &["Reset", "Settings", "Set"]), ["Set", "Settings", "Reset"]);
        assert_eq!(order("order", &["Open a recorder", "Open rules, do every repair"])[0], "Open a recorder");
        assert_eq!(order("gc", &["magic", "git commit", "GitCheckout"]), ["git commit", "GitCheckout", "magic"]);
    }

    #[test]
    fn an_empty_text_keeps_the_list() {
        for text in ["", "  "] {
            assert_eq!(order(text, &["b", "aaa", "a"]), ["b", "aaa", "a"]);
        }
        assert!(fuzzy("a", &[] as &[&str]).is_empty());
    }

    #[test]
    fn each_word_must_match_in_any_order() {
        assert_eq!(order("thread new", &["New thread", "New file"]), ["New thread"]);
    }

    #[test]
    fn hits_are_byte_ranges() {
        assert_eq!(fuzzy("opter", &["Open terminal"])[0].hits, [(0, 2), (5, 8)]);
        let found = fuzzy("ete", &["Été passé"]);
        assert_eq!(found[0].hits, [(0, 5)], "a letter without an accent finds a letter with one");
        assert_eq!(fuzzy("b a", &["ab"])[0].hits, [(0, 2)]);
        assert!(fuzzy("é", &["e"]).is_empty());
    }

    #[test]
    fn ranges_join_neighbours() {
        assert_eq!(ranges("abcdef", &mut vec![4, 1, 0, 1]), [(0, 2), (4, 5)]);
        assert_eq!(ranges("", &mut vec![]), []);
    }
}
