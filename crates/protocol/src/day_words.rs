//! The day that a person writes in a sentence, in English and in French: "tomorrow", "lundi", "12/01", "in 3 days".

use crate::{Day, limits::DAY_WORDS};
use std::ops::Range;

/// A day in a text. `words` is the place of the words that say it, in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayWords {
    pub day: Day,
    pub words: Range<usize>,
    /// The sentence stays correct without the words.
    pub can_go: bool,
    /// What takes the place of the words: "tomorrow morning" leaves "in the morning".
    part: Option<&'static str>,
}

const WEEKDAYS: [[&str; 2]; 7] = [
    ["monday", "lundi"],
    ["tuesday", "mardi"],
    ["wednesday", "mercredi"],
    ["thursday", "jeudi"],
    ["friday", "vendredi"],
    ["saturday", "samedi"],
    ["sunday", "dimanche"],
];

const MONTHS: [&[&str]; 12] = [
    &["january", "janvier", "jan", "janv"],
    &["february", "fevrier", "feb", "fev", "fevr"],
    &["march", "mars", "mar"],
    &["april", "avril", "apr", "avr"],
    &["may", "mai"],
    &["june", "juin", "jun"],
    &["july", "juillet", "jul", "juil"],
    &["august", "aout", "aug"],
    &["september", "septembre", "sep", "sept"],
    &["october", "octobre", "oct"],
    &["november", "novembre", "nov"],
    &["december", "decembre", "dec"],
];

/// A part of a day after its name, and how a sentence says it without this name.
const PARTS: [(&[&str], &str); 9] = [
    (&["morning"], "in the morning"),
    (&["afternoon"], "in the afternoon"),
    (&["evening"], "in the evening"),
    (&["night"], "at night"),
    (&["matin"], "le matin"),
    (&["midi"], "à midi"),
    (&["apres-midi"], "l’après-midi"),
    (&["apres", "midi"], "l’après-midi"),
    (&["soir"], "le soir"),
];

/// The words before a day that go with it.
const LEADS: [&str; 7] = ["pour", "le", "ce", "for", "on", "next", "this"];
/// After one of these words, "1/2" is a part of a whole.
const COUNTED: [&str; 14] = [
    "part", "partie", "step", "etape", "page", "lot", "chapter", "chapitre", "phase", "volume", "tome", "episode",
    "section", "round",
];
/// How far a weekday looks for its number: "Monday 28".
const NUMBERED: i32 = 62;
/// After one of these words, the day says when something was, not when to do it.
const PAST: [&str; 8] = ["du", "of", "from", "since", "depuis", "last", "every", "chaque"];
/// After one of these words, the sentence needs the day.
const NEEDS: [&str; 12] =
    ["before", "avant", "until", "till", "jusqu'a", "by", "d'ici", "after", "apres", "the", "de", "a"];

struct Word {
    /// In lower case, without accents and without the punctuation around it.
    plain: String,
    at: Range<usize>,
}

fn plain(word: &str) -> String {
    let letter = |letter: char| match letter {
        'à' | 'â' => 'a',
        'é' | 'è' | 'ê' => 'e',
        'î' => 'i',
        'ô' => 'o',
        'û' | 'ù' => 'u',
        '’' => '\'',
        letter => letter,
    };
    word.to_lowercase().chars().map(letter).collect()
}

fn words(text: &str) -> Vec<Word> {
    let around = |letter: char| matches!(letter, '.' | ',' | '!' | '?' | ':' | ';' | '(' | ')' | '"');
    let of = |word: &str| {
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let inside = word.trim_start_matches(around);
        let start = start + word.len() - inside.len();
        let inside = inside.trim_end_matches(around);
        Word { plain: plain(inside), at: start..start + inside.len() }
    };
    let mut words: Vec<Word> = text.split_whitespace().take(DAY_WORDS).map(of).collect();
    for at in 0..words.len() {
        let after = words.get(at + 1).filter(|after| number(&after.plain).is_none() && year_of(&after.plain).is_none());
        let goes_on = after.zip(words.get(at)).and_then(|(after, word)| text.get(word.at.end..after.at.start));
        let Some(word) = words.get_mut(at) else { continue };
        // "Step 2 may fail": the month has a capital, or it ends its part of the sentence.
        if goes_on.is_some_and(|between| between.trim().is_empty()) && text.get(word.at.clone()) == Some("may") {
            word.plain.clear();
        }
    }
    words
}

/// The first day that the text says. A day without a year is the next one of the calendar.
pub fn day_in(text: &str, today: Day) -> Option<DayWords> {
    let words = words(text);
    let plain: Vec<&str> = words.iter().map(|word| word.plain.as_str()).collect();
    (0..plain.len()).find_map(|at| {
        let (day, mut count) = at_start(plain.get(at..)?, today)?;
        let mut earlier = plain.iter().take(at).rev().peekable();
        let mut start = at;
        while earlier.next_if(|word| LEADS.contains(word)).is_some() {
            start -= 1;
        }
        let before = earlier.next().copied().unwrap_or_default();
        let after = plain.get(at + count).copied().unwrap_or_default();
        let is_share = COUNTED.contains(&before) && plain.get(at).is_some_and(|word| word.contains('/'));
        if PAST.contains(&before) || is_share || matches!(after, "dernier" | "derniere") {
            return None;
        }
        count += usize::from(matches!(after, "prochain" | "prochaine"));
        let rest = plain.get(at + count..).unwrap_or_default();
        let part = PARTS.iter().find(|(part, _)| rest.starts_with(part));
        count += part.map_or(0, |(part, _)| part.len());
        // "Monday 5 people come": the number is not the one of the day, so the sentence keeps all its words.
        let is_odd =
            count == 1 && is_weekday(plain.get(at)?) && rest.first().is_some_and(|word| number(word).is_some());
        let words = words.get(start)?.at.start..words.get(at + count - 1)?.at.end;
        Some(DayWords { day, words, can_go: !NEEDS.contains(&before) && !is_odd, part: part.map(|(_, said)| *said) })
    })
}

fn is_weekday(word: &str) -> bool {
    WEEKDAYS.iter().any(|names| names.contains(&word))
}

/// The day that the first words say, and how many words say it.
fn at_start(words: &[&str], today: Day) -> Option<(Day, usize)> {
    let first = *words.first()?;
    let second = words.get(1).copied().unwrap_or_default();
    let is = |sentence: &[&str]| words.starts_with(sentence);
    let near: [(&[&str], i32); 11] = [
        (&["today"], 0),
        (&["aujourd'hui"], 0),
        (&["tomorrow"], 1),
        (&["demain"], 1),
        (&["the", "day", "after", "tomorrow"], 2),
        (&["day", "after", "tomorrow"], 2),
        (&["apres-demain"], 2),
        (&["apres", "demain"], 2),
        (&["next", "week"], 7),
        (&["la", "semaine", "prochaine"], 7),
        (&["semaine", "prochaine"], 7),
    ];
    if let Some((sentence, days)) = near.into_iter().find(|(sentence, _)| is(sentence)) {
        return Some((today.plus(days), sentence.len()));
    }
    if matches!(first, "in" | "dans") {
        let count: i32 = if matches!(second, "a" | "one" | "un" | "une") { 1 } else { second.parse().ok()? };
        let days = match words.get(2).copied()? {
            "day" | "days" | "jour" | "jours" => 1,
            "week" | "weeks" | "semaine" | "semaines" => 7,
            _ => return None,
        };
        return (0..=3650).contains(&count).then(|| (today.plus(count * days), 3));
    }
    if let Some(weekday) = WEEKDAYS.iter().position(|names| names.contains(&first)) {
        // "Monday 12 January" and "Monday 12" are the date.
        let date = date(words.get(1..)?, today).map(|(day, count)| (day, count + 1));
        let is_it = |day: &Day, number: u32| day.weekday() == weekday as u32 && day.parts().2 == number;
        let numbered = || {
            let number = number(second)?;
            let day = (0..NUMBERED).map(|days| today.plus(days)).find(|day| is_it(day, number))?;
            Some((day, 2))
        };
        return date.or_else(numbered).or(Some((today.next_weekday(weekday as u32), 1)));
    }
    date(words, today)
}

fn date(words: &[&str], today: Day) -> Option<(Day, usize)> {
    let first = *words.first()?;
    if let Ok(day) = first.parse::<Day>() {
        return Some((day, 1));
    }
    if let Some((day, month)) = first.split_once('/') {
        let (month, year) = month.split_once('/').map_or((month, None), |(month, year)| (month, Some(year)));
        let short = [day, month].iter().all(|part| (1..=2).contains(&part.len()));
        // "24/7" is not the 24th of July.
        if !short || first == "24/7" {
            return None;
        }
        let year = match year {
            Some(year) => Some(year_of(year)?),
            None => None,
        };
        return coming(day.parse().ok()?, month.parse().ok()?, year, today).map(|day| (day, 1));
    }
    let second = *words.get(1)?;
    let (day, month) = match (number(first), month(second)) {
        (Some(day), Some(month)) => (day, month),
        _ => (number(second)?, month(first).filter(|_| first.len() > 3 || first == "may")?),
    };
    let year = words.get(2).filter(|year| year.len() == 4).and_then(|year| year_of(year));
    coming(day, month, year, today).map(|day| (day, 2 + usize::from(year.is_some())))
}

/// The number of a day: "1", "1er", "2nd".
fn number(word: &str) -> Option<u32> {
    let digits = ["er", "st", "nd", "rd", "th"].iter().find_map(|end| word.strip_suffix(end)).unwrap_or(word);
    digits.parse().ok().filter(|_| digits.len() <= 2)
}

fn month(word: &str) -> Option<u32> {
    MONTHS.iter().position(|names| names.contains(&word)).map(|at| at as u32 + 1)
}

fn year_of(word: &str) -> Option<i32> {
    let year: i32 = word.parse().ok()?;
    match word.len() {
        2 => Some(2000 + year),
        4 => Some(year).filter(|year| (1970..=2200).contains(year)),
        _ => None,
    }
}

/// Without a year, the first time that this date comes, today included.
fn coming(day: u32, month: u32, year: Option<i32>, today: Day) -> Option<Day> {
    match year {
        Some(year) => Day::new(year, month, day),
        // The 29th of February comes after eight years at most.
        None => (0..=8).filter_map(|years| Day::new(today.parts().0 + years, month, day)).find(|day| *day >= today),
    }
}

impl DayWords {
    /// The text without the words that say the day.
    pub fn taken_out(&self, text: &str) -> String {
        let (Some(before), Some(after)) = (text.get(..self.words.start), text.get(self.words.end..)) else {
            return text.trim().to_string();
        };
        let before = before.trim_end();
        match (before.strip_suffix('('), after.strip_prefix(')')) {
            _ if self.part.is_some() => {
                let part = self.part.unwrap_or_default();
                let mut letters = part.chars();
                match letters.next().filter(|_| before.is_empty()) {
                    Some(first) => format!("{}{}{after}", first.to_uppercase(), letters.as_str()),
                    None if before.ends_with('(') => format!("{before}{part}{after}"),
                    None => format!("{before} {part}{after}"),
                }
            }
            (Some(before), Some(after)) => format!("{}{after}", before.trim_end()),
            _ if before.is_empty() => after.trim_start_matches([',', ':', '.', ' ']).to_string(),
            _ => format!("{before}{after}"),
        }
        .trim()
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Thursday.
    const TODAY: (i32, u32, u32) = (2026, 12, 17);

    fn read(text: &str) -> Option<(String, String)> {
        let found = day_in(text, Day::new(TODAY.0, TODAY.1, TODAY.2).unwrap())?;
        let rest = if found.can_go { found.taken_out(text) } else { text.to_string() };
        Some((found.day.to_string(), rest))
    }

    #[test]
    fn a_day_in_english_leaves_the_title() {
        for (text, day, rest) in [
            ("Call the bank tomorrow", "2026-12-18", "Call the bank"),
            ("Tomorrow, call the bank", "2026-12-18", "call the bank"),
            ("Call the bank TODAY!", "2026-12-17", "Call the bank!"),
            ("Call the bank the day after tomorrow", "2026-12-19", "Call the bank"),
            ("Call the bank in 3 days", "2026-12-20", "Call the bank"),
            ("Call the bank in a week", "2026-12-24", "Call the bank"),
            ("Call the bank in 2 weeks, then write", "2026-12-31", "Call the bank, then write"),
            ("Call the bank next week", "2026-12-24", "Call the bank"),
            ("Call the bank on Monday.", "2026-12-21", "Call the bank."),
            ("Call the bank next Friday", "2026-12-18", "Call the bank"),
            ("Call the bank Thursday", "2026-12-24", "Call the bank"),
            ("Call the bank on January 15th", "2027-01-15", "Call the bank"),
            ("Call the bank on 15 January 2028", "2028-01-15", "Call the bank"),
            ("Call the bank Monday 11 January", "2027-01-11", "Call the bank"),
            ("Call the bank (tomorrow)", "2026-12-18", "Call the bank"),
            ("Call the bank 2027-02-03", "2027-02-03", "Call the bank"),
            ("Call the bank this Friday", "2026-12-18", "Call the bank"),
            ("Call the bank Monday 28", "2026-12-28", "Call the bank"),
            ("Call the bank on 2 May 2027", "2027-05-02", "Call the bank"),
            ("Call the bank on 2 may", "2027-05-02", "Call the bank"),
            ("Call the bank on may 5", "2027-05-05", "Call the bank"),
            ("Call the bank tomorrow morning", "2026-12-18", "Call the bank in the morning"),
            (
                "Call the bank Monday 28 afternoon, then write",
                "2026-12-28",
                "Call the bank in the afternoon, then write",
            ),
            ("Tomorrow evening, call the bank", "2026-12-18", "In the evening, call the bank"),
            ("Call the bank (tomorrow night)", "2026-12-18", "Call the bank (at night)"),
        ] {
            assert_eq!(read(text), Some((day.into(), rest.into())), "{text}");
        }
    }

    #[test]
    fn a_day_in_french_leaves_the_title() {
        for (text, day, rest) in [
            ("Appeler la banque demain", "2026-12-18", "Appeler la banque"),
            ("Appeler la banque aujourd’hui", "2026-12-17", "Appeler la banque"),
            ("Appeler la banque pour après-demain", "2026-12-19", "Appeler la banque"),
            ("Appeler la banque dans 3 jours", "2026-12-20", "Appeler la banque"),
            ("Appeler la banque dans une semaine", "2026-12-24", "Appeler la banque"),
            ("Appeler la banque la semaine prochaine", "2026-12-24", "Appeler la banque"),
            ("Appeler la banque lundi", "2026-12-21", "Appeler la banque"),
            ("Appeler la banque lundi prochain", "2026-12-21", "Appeler la banque"),
            ("Pour lundi, appeler la banque", "2026-12-21", "appeler la banque"),
            ("Appeler la banque pour le 12/01", "2027-01-12", "Appeler la banque"),
            ("Appeler la banque le 17/12", "2026-12-17", "Appeler la banque"),
            ("Appeler la banque le 16/12", "2027-12-16", "Appeler la banque"),
            ("Appeler la banque le 12/01/2028", "2028-01-12", "Appeler la banque"),
            ("Appeler la banque le 1er février", "2027-02-01", "Appeler la banque"),
            ("Appeler la banque le 29 février", "2028-02-29", "Appeler la banque"),
            ("Appeler la banque lundi 11 janvier", "2027-01-11", "Appeler la banque"),
            ("Appeler la banque ce lundi", "2026-12-21", "Appeler la banque"),
            ("Lundi 28 appeler la banque", "2026-12-28", "appeler la banque"),
            ("Appeler la banque le lundi 4", "2027-01-04", "Appeler la banque"),
            ("Appeler la banque demain matin", "2026-12-18", "Appeler la banque le matin"),
            ("Appeler la banque lundi après-midi", "2026-12-21", "Appeler la banque l’après-midi"),
            ("Appeler la banque lundi soir", "2026-12-21", "Appeler la banque le soir"),
        ] {
            assert_eq!(read(text), Some((day.into(), rest.into())), "{text}");
        }
    }

    #[test]
    fn a_sentence_that_needs_its_day_stays_whole() {
        for (text, day) in [
            ("Finish before Monday", "2026-12-21"),
            ("Prepare the Monday meeting", "2026-12-21"),
            ("Préparer la réunion de demain", "2026-12-18"),
            ("Finir avant le 12/01", "2027-01-12"),
            ("Monday 5 people come", "2026-12-21"),
            ("Finish before Monday morning", "2026-12-21"),
        ] {
            assert_eq!(read(text), Some((day.into(), text.into())), "{text}");
        }
    }

    #[test]
    fn a_text_without_a_day_has_none() {
        for text in [
            "",
            "   ",
            "Call the bank",
            "Read the report of 12/01",
            "Relire le rapport du 12/01",
            "Read the notes from last Monday",
            "Relire les notes de lundi dernier",
            "Support 24/7",
            "Fix 40/50 tests",
            "Read a/b",
            "Read 12/01/x",
            "Look at 31/02",
            "In 3 files",
            "in 99999999999 days",
            "dans",
            "15",
            "Mondays",
            "We may read it",
            "Look why step 2 may fail",
            "Write the guide, part 1/2",
            "Relire la partie 2/3",
            "La demaine",
            "é’à 日本語 👍",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn the_first_day_wins() {
        assert_eq!(
            read("Monday, write to Ada for Friday"),
            Some(("2026-12-21".into(), "write to Ada for Friday".into()))
        );
    }
}
