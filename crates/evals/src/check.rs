//! What an answer must be. A check reads the answer only, so the same answer always gets the same result.

use serde::Deserialize;

/// One condition on an answer. A case file writes it as `{ max_words = 60 }`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// The answer holds this exact text.
    Contains(String),
    /// The answer does not hold this exact text.
    Absent(String),
    /// The answer does not start with this text, for example a quotation mark.
    NotStartsWith(String),
    MaxWords(usize),
    /// Only the lines with text count.
    MaxLines(usize),
    MaxChars(usize),
    /// A sentence ends at `.`, `!` or `?` before a space or the end. Code between backticks does not count.
    MaxSentences(usize),
}

impl Check {
    /// Why the answer fails, or `None` if it passes.
    pub fn failure(&self, answer: &str) -> Option<String> {
        let over = |name: &str, found: usize, max: usize| (found > max).then(|| format!("{name}: {found} > {max}"));
        match self {
            Self::Contains(text) => (!answer.contains(text.as_str())).then(|| format!("contains: {text:?} is missing")),
            Self::Absent(text) => answer.contains(text.as_str()).then(|| format!("absent: {text:?} is in the answer")),
            Self::NotStartsWith(text) => {
                answer.starts_with(text.as_str()).then(|| format!("not_starts_with: the answer starts with {text:?}"))
            }
            Self::MaxWords(max) => over("max_words", answer.split_whitespace().count(), *max),
            Self::MaxLines(max) => {
                over("max_lines", answer.lines().filter(|line| !line.trim().is_empty()).count(), *max)
            }
            Self::MaxChars(max) => over("max_chars", answer.chars().count(), *max),
            Self::MaxSentences(max) => over("max_sentences", sentences(answer), *max),
        }
    }
}

fn sentences(text: &str) -> usize {
    let mut count = 0;
    let mut in_code = false;
    let mut open = false;
    let mut chars = text.chars().peekable();
    while let Some(letter) = chars.next() {
        if letter == '`' {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let end = matches!(letter, '.' | '!' | '?') && chars.peek().is_none_or(|next| next.is_whitespace());
        if end {
            count += usize::from(open);
            open = false;
        } else if !letter.is_whitespace() {
            open = true;
        }
    }
    count + usize::from(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passes(check: Check, answer: &str) -> bool {
        check.failure(answer).is_none()
    }

    #[test]
    fn a_text_must_be_there_or_not_be_there() {
        assert!(passes(Check::Contains("retry_after".into()), "Read `retry_after` in seconds."));
        assert!(!passes(Check::Contains("Retry_after".into()), "Read `retry_after` in seconds."), "the case counts");
        assert!(passes(Check::Absent("Here is".into()), "Read it in seconds."));
        assert_eq!(
            Check::Absent("Here is".into()).failure("Here is the text: read it."),
            Some(r#"absent: "Here is" is in the answer"#.into())
        );
        assert!(!passes(Check::NotStartsWith("\"".into()), "\"Read it.\""));
        assert!(passes(Check::NotStartsWith("\"".into()), "Read the \"limit\" key."));
    }

    #[test]
    fn a_size_has_a_maximum_that_it_can_reach() {
        assert!(passes(Check::MaxWords(3), "one  two\nthree"));
        assert_eq!(Check::MaxWords(2).failure("one two three"), Some("max_words: 3 > 2".into()));
        assert!(passes(Check::MaxLines(2), "one\n\n  \ntwo\n"), "a blank line does not count");
        assert!(!passes(Check::MaxLines(1), "one\ntwo"));
        assert!(passes(Check::MaxChars(4), "été!"), "a letter counts once");
        assert!(!passes(Check::MaxChars(3), "four"));
    }

    #[test]
    fn a_sentence_ends_before_a_space_or_the_end() {
        assert_eq!(sentences(""), 0);
        assert_eq!(sentences("No end"), 1);
        assert_eq!(sentences("One. Two! Three?"), 3);
        assert_eq!(sentences("Read config.toml and 3.5 times the value."), 1);
        assert_eq!(sentences("Call `a. b. c` once."), 1, "code is not a sentence");
        assert_eq!(sentences("Wait... why?!"), 2);
        assert_eq!(sentences("Use this.\n```\nlet a = 1. b\n```\nThen stop."), 2);
        assert_eq!(sentences("`retry_after`"), 0, "code alone is not a sentence");
        assert!(!passes(Check::MaxSentences(2), "One. Two. Three."));
    }

    #[test]
    fn a_case_file_writes_a_check_as_a_table_of_one_key() {
        #[derive(Deserialize)]
        struct File {
            checks: Vec<Check>,
        }
        let file: File =
            toml::from_str(r#"checks = [{ contains = "a" }, { max_words = 3 }, { not_starts_with = '"' }]"#).unwrap();
        let expected = [Check::Contains("a".into()), Check::MaxWords(3), Check::NotStartsWith("\"".into())];
        assert_eq!(file.checks, expected);
    }
}
