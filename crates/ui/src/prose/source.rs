//! Gives to the parser of the toolkit the parts of a text that it does not know: the facts at the top of a file and the
//! parts that fold. Each one becomes a block of code with a language that only this module writes.

use std::{borrow::Cow, collections::HashMap, ops::Range};

pub const HEAD: &str = "document:head";
pub const FOOT: &str = "document:foot";
pub const FOLD: &str = "document:fold";
pub const OPEN_FOLD: &str = "document:fold-open";

/// A file in Markdown, ready for the toolkit.
#[derive(Debug, Default, PartialEq)]
pub struct Page {
    pub text: String,
    /// The name of each title in a link, and its place in `text`.
    pub anchors: Vec<(String, Range<usize>)>,
}

struct Line<'a> {
    /// The line with its end.
    raw: &'a str,
    start: usize,
    /// A fence, or a line between two fences.
    is_code: bool,
}

/// The lines of a text, and whether its last block of code has no end.
fn lines(text: &str) -> (Vec<Line<'_>>, bool) {
    let mut fence: Option<(char, usize)> = None;
    let mut start = 0;
    let lines = text.split_inclusive('\n').map(|raw| {
        let line = raw.trim();
        let mark = line.chars().next().filter(|first| matches!(first, '`' | '~'));
        let count = mark.map_or(0, |mark| line.chars().take_while(|letter| *letter == mark).count());
        let after = line.get(count..).unwrap_or_default();
        let was_code = fence.is_some();
        match (fence, mark) {
            (Some((open, long)), Some(mark)) if mark == open && count >= long && after.is_empty() => fence = None,
            (None, Some(mark)) if count >= 3 && !(mark == '`' && after.contains('`')) => fence = Some((mark, count)),
            _ => {}
        }
        let line = Line { raw, start, is_code: was_code || fence.is_some() };
        start += raw.len();
        line
    });
    let lines = lines.collect();
    (lines, fence.is_some())
}

pub fn page(text: &str) -> Page {
    let text = text.trim_start_matches('\u{feff}');
    let (facts, body) = front_matter(text).unwrap_or((Vec::new(), text));
    let mut out = String::with_capacity(text.len() + 128);
    let facts = facts.into_iter().map(|(name, value)| format!("{name}\t{value}\n")).collect::<String>();
    out.push_str(&format!("```{HEAD}\n{facts}```\n\n"));
    out.push_str(&folded(body));
    if !lines(&out).1 {
        out.push_str(&format!("\n\n```{FOOT}\n```\n"));
    }
    Page { anchors: anchors(&out), text: out }
}

type Facts = Vec<(String, String)>;

/// The facts between two `---` at the top of a file, then the text after them.
fn front_matter(text: &str) -> Option<(Facts, &str)> {
    let mut lines = text.split_inclusive('\n');
    let mut end = lines.next().filter(|first| first.trim_end() == "---")?.len();
    let mut facts: Facts = Vec::new();
    for raw in lines {
        end += raw.len();
        let line = raw.trim();
        if raw.trim_end() == "---" || raw.trim_end() == "..." {
            return text.get(end..).map(|body| (facts, body));
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let is_first_level = !raw.starts_with([' ', '\t', '-']);
        match line.split_once(':').filter(|_| is_first_level) {
            Some((name, value)) => facts.push((name.trim().into(), bare(value).into())),
            // A list or a long value goes on under its name.
            None => {
                let (_, value) = facts.last_mut()?;
                let more = bare(line.trim_start_matches("- "));
                let gap = if value.is_empty() { "" } else { ", " };
                value.push_str(&format!("{gap}{more}"));
            }
        }
    }
    None
}

fn bare(value: &str) -> &str {
    let value = value.trim().trim_matches(['"', '\'', '[', ']']);
    if matches!(value, "|" | ">" | "|-" | ">-") { "" } else { value }
}

/// Each `<details>` of the text becomes one block, which folds.
pub fn folded(text: &str) -> Cow<'_, str> {
    if !text.contains("<details") {
        return Cow::Borrowed(text);
    }
    let (lines, _) = lines(text);
    let mut out = String::with_capacity(text.len() + 64);
    let mut rest = lines.as_slice();
    while let Some((line, after)) = rest.split_first() {
        match fold(rest) {
            Some((block, after)) => {
                out.push_str(&block);
                rest = after;
            }
            None => {
                out.push_str(line.raw);
                rest = after;
            }
        }
    }
    Cow::Owned(out)
}

/// The block for the `<details>` that opens on the first line, then the lines after it.
fn fold<'a, 'b>(lines: &'b [Line<'a>]) -> Option<(String, &'b [Line<'a>])> {
    let first = lines.first().filter(|line| !line.is_code && line.raw.trim_start().starts_with("<details"))?;
    let mut depth = 0_usize;
    let count = lines.iter().position(|line| {
        if !line.is_code {
            depth += line.raw.matches("<details").count();
            depth = depth.saturating_sub(line.raw.matches("</details>").count());
        }
        depth == 0
    })?;
    let (inside, after) = lines.split_at_checked(count + 1)?;
    let text: String = inside.iter().map(|line| line.raw).collect();
    let (tag, text) = text.split_once('>')?;
    let (text, tail) = text.rsplit_once("</details>")?;
    let (title, body) = match text.split_once("</summary>") {
        Some((title, body)) => (title.split_once("<summary").and_then(|(_, title)| title.split_once('>'))?.1, body),
        None => ("Details", text),
    };
    let name = if tag.split_whitespace().any(|word| word.starts_with("open")) { OPEN_FOLD } else { FOLD };
    let body = body.trim_matches(['\n', '\r']);
    let fence = "`".repeat(longest_run(body).max(2) + 1);
    let gap = if first.start == 0 { "" } else { "\n" };
    Some((format!("{gap}{fence}{name}\n{}\n{body}\n{fence}\n\n{}", without_marks(title), tail.trim_start()), after))
}

fn longest_run(text: &str) -> usize {
    text.split(|letter| letter != '`').map(str::len).max().unwrap_or(0)
}

/// A title in HTML or in Markdown, as plain words.
fn without_marks(title: &str) -> String {
    let mut words = String::new();
    let mut is_tag = false;
    for letter in title.chars() {
        match letter {
            '<' => is_tag = true,
            '>' if is_tag => is_tag = false,
            '`' | '*' => {}
            _ if is_tag => {}
            _ => words.push(letter),
        }
    }
    let words = words.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn anchors(text: &str) -> Vec<(String, Range<usize>)> {
    let (lines, _) = lines(text);
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut anchors = Vec::new();
    let mut before: Option<&Line> = None;
    for line in &lines {
        let title = title(line).or_else(|| underlined(before?, line));
        if let Some(place) = title {
            let name = slug(text.get(place.clone()).unwrap_or_default());
            let count = seen.entry(name.clone()).or_default();
            let name = if *count == 0 { name } else { format!("{name}-{count}") };
            *count += 1;
            anchors.push((name, place));
        }
        before = Some(line);
    }
    anchors
}

/// `## Title`
fn title(line: &Line) -> Option<Range<usize>> {
    let text = line.raw.trim();
    let level = text.chars().take_while(|letter| *letter == '#').count();
    let words = text.get(level..).filter(|words| words.starts_with([' ', '\t']))?.trim().trim_end_matches('#').trim();
    ((1..=6).contains(&level) && !line.is_code && !words.is_empty()).then(|| place(line, words))
}

/// A title with a line of `=` or `-` under it.
fn underlined(line: &Line, under: &Line) -> Option<Range<usize>> {
    let mark = under.raw.trim();
    let is_line = !mark.is_empty() && (mark.chars().all(|c| c == '=') || mark.chars().all(|c| c == '-'));
    let words = line.raw.trim();
    let is_text = !words.is_empty() && !words.starts_with(['#', '-', '=', '|', '>', '<']);
    (is_line && is_text && !line.is_code && !under.is_code).then(|| place(line, words))
}

fn place(line: &Line, words: &str) -> Range<usize> {
    let start = line.start + line.raw.find(words).unwrap_or(0);
    start..start + words.len()
}

/// The name that GitHub gives to a title in a link.
pub(super) fn slug(title: &str) -> String {
    let mut words = String::new();
    let mut rest = title;
    // A link counts for its words only.
    while let Some((text, after)) = rest.split_once("](") {
        words.push_str(text);
        rest = after.split_once(')').map_or("", |(_, after)| after);
    }
    words.push_str(rest);
    let letters = words.trim().chars().flat_map(char::to_lowercase);
    let letters = letters.filter(|letter| letter.is_alphanumeric() || matches!(letter, ' ' | '-' | '_'));
    letters.map(|letter| if letter == ' ' { '-' } else { letter }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        page(text).anchors.into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn the_facts_at_the_top_leave_the_text() {
        let page = page("---\ntitle: \"A page\"\ntags:\n  - one\n  - two\n# not a fact\nseen: [a, b]\n---\n# Hello\n");
        let head = "```document:head\ntitle\tA page\ntags\tone, two\nseen\ta, b\n```\n\n# Hello\n";
        assert!(page.text.starts_with(head), "{}", page.text);
        assert_eq!(super::page("---\nA line, not a fact\n\nText").anchors, []);
        assert!(super::page("---\n\nText\n\n---\n").text.contains("---\n"), "two rules are not facts");
    }

    #[test]
    fn a_part_that_folds_becomes_one_block() {
        let text =
            "Before\n<details open>\n<summary><b>The `log`</b></summary>\n\n```sh\nrun\n```\n\n</details>\nAfter\n";
        let expected = "Before\n\n````document:fold-open\nThe log\n```sh\nrun\n```\n````\n\nAfter\n";
        assert_eq!(folded(text), expected);
        let nested = "<details><summary>A</summary>\n<details><summary>B</summary>b</details>\n</details>\n";
        assert_eq!(folded(nested), "```document:fold\nA\n<details><summary>B</summary>b</details>\n```\n\n");
    }

    #[test]
    fn a_fold_without_an_end_or_in_a_code_stays_as_it_is() {
        for text in ["<details>\n<summary>A</summary>\n", "```html\n<details>\n</details>\n```\n", "No fold"] {
            assert_eq!(folded(text), text);
        }
    }

    #[test]
    fn a_title_has_the_name_that_github_gives() {
        let text = "# Où ça marche ?\n## `a.b` & [c](https://x.y/z)\n## Same\n## Same\nUnder\n---\n```\n# code\n```\n";
        assert_eq!(names(text), ["où-ça-marche-", "ab--c", "same", "same-1", "under"]);
        let page = page("# One\n\ntext\n\n## Two ##\n");
        let titles: Vec<_> = page.anchors.iter().map(|(_, place)| &page.text[place.clone()]).collect();
        assert_eq!(titles, ["One", "Two"]);
    }

    #[test]
    fn a_code_without_an_end_keeps_its_last_line() {
        assert!(!page("```rust\nfn main() {").text.contains(FOOT));
        assert!(page("```rust\nfn main() {}\n```").text.contains(FOOT));
    }
}
