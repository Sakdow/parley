//! How a text compares with the words that the user types.

use std::ops::Range;

/// One letter for each letter of the text, so a position in one is a position in the other.
fn letters(text: &str) -> Vec<char> {
    let plain = |letter: char| match letter {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        '’' => '\'',
        other => other,
    };
    text.chars().map(|letter| plain(letter.to_lowercase().next().unwrap_or(letter))).collect()
}

/// The words of the query, with the place of each one in the text, counted in letters.
fn places(text: &[char], query: &str) -> Option<Vec<Range<usize>>> {
    let find = |word: &[char]| (0..=text.len().checked_sub(word.len())?).find(|at| text[*at..].starts_with(word));
    query.split_whitespace().map(letters).map(|word| find(&word).map(|at| at..at + word.len())).collect()
}

/// The parts of the text that match, in bytes.
pub fn marks(text: &str, query: &str) -> Vec<Range<usize>> {
    let mut found = places(&letters(text), query).unwrap_or_default();
    found.sort_by_key(|range| range.start);
    let mut marks: Vec<Range<usize>> = Vec::new();
    let byte = |at: usize| text.char_indices().nth(at).map_or(text.len(), |(byte, _)| byte);
    for range in found.into_iter().map(|range| byte(range.start)..byte(range.end)) {
        match marks.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => marks.push(range),
        }
    }
    marks
}

/// Lower is better. Each word of the query must be in the text, in any order.
pub fn rank(text: &str, query: &str) -> Option<usize> {
    let text = letters(text);
    let cost = |at: usize| match at {
        0 => 0,
        _ if !text[at - 1].is_alphanumeric() => 1,
        _ => 2,
    };
    Some(places(&text, query)?.into_iter().map(|range| cost(range.start)).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_matches_without_its_accents() {
        assert_eq!(rank("Réglages, apparence", "regl"), Some(0));
        assert_eq!(rank("Changer de thème", "theme"), Some(1));
        assert_eq!(rank("Changer de thème", "heme"), Some(2));
        assert_eq!(rank("Changer de thème", "theme changer"), Some(1));
        assert_eq!(rank("Changer de thème", "sombre"), None);
        assert_eq!(rank("Erreurs de l’app", "l'app"), Some(1));
    }

    #[test]
    fn the_marks_cover_the_words_of_the_query() {
        let label = "Réglages, thème";
        let marked = |query| marks(label, query).into_iter().map(|range| &label[range]).collect::<Vec<_>>();
        assert_eq!(marked("theme regl"), ["Régl", "thème"]);
        assert_eq!(marked("régla glages"), ["Réglages"]);
        assert!(marked("").is_empty());
    }
}
