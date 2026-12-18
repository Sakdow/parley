//! The `paths` patterns of Claude Code: a `.gitignore` dialect with brace expansion, where the letter case is free.

use regex::Regex;

/// Claude Code stops the expansion of the braces of one list at this number of patterns.
const MAX_EXPANDED: usize = 1000;

/// The patterns of one rule.
#[derive(Debug, Clone)]
pub struct Globs {
    patterns: Vec<Pattern>,
    /// One expression for all the patterns. `None` if a negation makes the order matter.
    joined: Option<Regex>,
    always: bool,
}

#[derive(Debug, Clone)]
struct Pattern {
    parts: Vec<String>,
    rooted: bool,
    negative: bool,
    folder_only: bool,
    regex: Regex,
}

impl Globs {
    /// `raw` is the list of the front matter. An item can hold many patterns with commas between them.
    pub fn new<S: AsRef<str>>(raw: &[S]) -> Self {
        let mut budget = MAX_EXPANDED;
        let expanded: Vec<String> = raw
            .iter()
            .flat_map(|item| split_list(item.as_ref()))
            .flat_map(|item| expand(&item, &mut budget))
            .map(|item| item.strip_suffix("/**").map(String::from).unwrap_or(item))
            .filter(|item| !item.is_empty())
            .collect();
        let always = expanded.iter().all(|item| item == "**");
        let patterns: Vec<Pattern> = expanded.iter().filter_map(|item| Pattern::new(item)).collect();
        let joined = if patterns.iter().any(|p| p.negative) {
            None
        } else {
            let parts: Vec<String> = patterns.iter().filter_map(Pattern::with_children).collect();
            if parts.is_empty() { None } else { full(&parts.join("|")) }
        };
        Self { patterns, joined, always }
    }

    /// The rule has no condition, so Claude Code loads it at the start.
    pub fn always(&self) -> bool {
        self.always
    }

    /// `path` is a file relative to the folder of the rule, with `/` between the parts.
    pub fn matches(&self, path: &str) -> bool {
        if self.always {
            return true;
        }
        if let Some(joined) = &self.joined {
            return joined.is_match(path);
        }
        path.match_indices('/').any(|(end, _)| self.covers(&path[..end], true)) || self.covers(path, false)
    }

    fn covers(&self, path: &str, folder: bool) -> bool {
        self.patterns
            .iter()
            .rev()
            .find(|p| (folder || !p.folder_only) && p.regex.is_match(path))
            .is_some_and(|p| !p.negative)
    }

    /// The folders of the list that the patterns name: `src/api` for `src/api/**/*.ts`, the root for `*.ts`.
    pub(crate) fn folders<'a>(&self, all: &'a [String]) -> Vec<&'a str> {
        self.patterns.iter().filter(|p| !p.negative).flat_map(|p| p.folders(all)).collect()
    }
}

impl Pattern {
    fn new(text: &str) -> Option<Self> {
        let text = trim_end(text);
        if text.is_empty() || text.starts_with('#') {
            return None;
        }
        let (negative, text) = text.strip_prefix('!').map_or((false, text), |rest| (true, rest));
        let (folder_only, body) = text.strip_suffix('/').map_or((false, text), |rest| (true, rest));
        let (slash, body) = body.strip_prefix('/').map_or((false, body), |rest| (true, rest));
        if body.is_empty() {
            return None;
        }
        let parts: Vec<String> = body.split('/').map(String::from).collect();
        let rooted = slash || parts.len() > 1;
        let regex = full(&translate(&parts, rooted, folder_only)?)?;
        Some(Self { parts, rooted, negative, folder_only, regex })
    }

    fn with_children(&self) -> Option<String> {
        let own = translate(&self.parts, self.rooted, self.folder_only)?;
        Some(format!("(?:{own}){}", if self.folder_only { "/.*" } else { "(?:/.*)?" }))
    }

    fn folders<'a>(&self, all: &'a [String]) -> Vec<&'a str> {
        let Some(last) = self.parts.iter().rposition(|part| !part.contains(['*', '?', '['])) else {
            return vec![""];
        };
        let pick = |count: usize| -> Vec<&'a str> {
            let Some(regex) = translate(&self.parts[..count], self.rooted, true).and_then(|s| full(&s)) else {
                return vec![""];
            };
            all.iter().map(String::as_str).filter(|folder| regex.is_match(folder)).collect()
        };
        let named = pick(last + 1);
        let names_a_file = named.is_empty() && last + 1 == self.parts.len() && !self.folder_only;
        if !names_a_file {
            named
        } else if last == 0 {
            vec![""]
        } else {
            pick(last)
        }
    }
}

fn full(source: &str) -> Option<Regex> {
    Regex::new(&format!("(?is)^(?:{source})$")).ok()
}

/// `None` if a part can match nothing.
fn translate(parts: &[String], rooted: bool, folder_only: bool) -> Option<String> {
    let mut out = String::from(if rooted { "" } else { "(?:.*/)?" });
    let mut slash = false;
    for (at, part) in parts.iter().enumerate() {
        let last = at + 1 == parts.len();
        if part == "**" {
            out.push_str(match (at, last) {
                (0, true) => ".+",
                (0, false) => "(?:.*/)?",
                (_, true) if !folder_only => "/.+",
                _ => "(?:/[^/]+)*",
            });
            slash = at > 0;
            continue;
        }
        if slash {
            out.push('/');
        }
        out.push_str(&segment(part)?);
        slash = true;
    }
    (!out.is_empty()).then_some(out)
}

fn segment(part: &str) -> Option<String> {
    if !part.is_empty() && part.chars().all(|c| c == '*') {
        return Some("[^/]+".into());
    }
    let mut out = String::new();
    let mut chars = part.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => push_literal(&mut out, chars.next().unwrap_or('\\')),
            '*' => {
                while chars.next_if_eq(&'*').is_some() {}
                out.push_str("[^/]*");
            }
            '?' => out.push_str("[^/]"),
            '[' => out.push_str(&class(&mut chars)?),
            _ => push_literal(&mut out, c),
        }
    }
    Some(out)
}

/// Claude Code gives no special meaning to `!` and `^` at the start of a bracket expression.
fn class(chars: &mut std::iter::Peekable<std::str::Chars>) -> Option<String> {
    let mut items: Vec<(char, bool)> = Vec::new();
    loop {
        match chars.next()? {
            ']' => break,
            '\\' => items.push((chars.next()?, true)),
            c => items.push((c, false)),
        }
    }
    let mut out = String::from("[");
    let mut at = 0;
    while at < items.len() {
        let (from, _) = items[at];
        let range = items.get(at + 1) == Some(&('-', false));
        if let (true, Some(&(to, _))) = (range, items.get(at + 2)) {
            if from <= to {
                push_literal(&mut out, from);
                out.push('-');
                push_literal(&mut out, to);
            }
            at += 3;
        } else {
            push_literal(&mut out, from);
            at += 1;
        }
    }
    (out.len() > 1).then(|| out + "]")
}

fn push_literal(out: &mut String, c: char) {
    if !c.is_alphanumeric() && c.is_ascii() && !c.is_ascii_control() {
        out.push('\\');
        if matches!(c, '/' | ' ' | '\'' | '"' | '%' | ',' | ':' | ';' | '<' | '=' | '>' | '@' | '_' | '`' | '!') {
            out.pop();
        }
    }
    out.push(c);
}

fn trim_end(text: &str) -> &str {
    let trimmed = text.trim_end();
    let slashes = trimmed.bytes().rev().take_while(|b| *b == b'\\').count();
    if slashes % 2 == 1 && trimmed.len() < text.len() { &text[..=trimmed.len()] } else { trimmed }
}

/// Splits at the commas that are outside of braces.
pub(crate) fn split_list(text: &str) -> Vec<String> {
    let mut depth = 0usize;
    let mut out = vec![String::new()];
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out.iter().map(|item| item.trim().to_string()).filter(|item| !item.is_empty()).collect()
}

/// A pattern that does not fit in the budget stays as it is and its braces match no file.
fn expand(text: &str, budget: &mut usize) -> Vec<String> {
    let mut done = Vec::new();
    let mut queue = vec![text.to_string()];
    while let Some(next) = queue.pop() {
        let Some((from, to)) = first_group(&next) else {
            done.push(next);
            continue;
        };
        let (head, tail) = (&next[..from], &next[to + 1..]);
        let choices = split_choices(&next[from + 1..to]);
        if done.len() + queue.len() + choices.len() > *budget {
            return vec![text.replace('{', "\\{").replace('}', "\\}")];
        }
        queue.extend(choices.iter().rev().map(|choice| format!("{head}{choice}{tail}")));
    }
    if done.len() > 1 {
        *budget -= done.len();
    }
    done
}

fn first_group(text: &str) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut from = None;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => {
                from.get_or_insert(at);
                depth += 1;
            }
            '}' if depth == 1 => return from.map(|from| (from, at)),
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

fn split_choices(text: &str) -> Vec<&str> {
    let mut depth = 0usize;
    let mut from = 0;
    let mut out = Vec::new();
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    out.push(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// What Claude Code 2.1.348 loads, recorded with its `InstructionsLoaded` hook and a local server in place of the
    /// model. One entry for each pattern, with the files that load the rule.
    #[derive(serde::Deserialize)]
    struct Recorded {
        always: Vec<String>,
        files: Vec<String>,
        matches: BTreeMap<String, Vec<String>>,
    }

    #[test]
    fn same_answers_as_claude_code() {
        let recorded: Recorded = serde_json::from_str(include_str!("../tests/fixtures/globs.json")).unwrap();
        let mut wrong = Vec::new();
        for (glob, expected) in &recorded.matches {
            let globs = Globs::new(&[glob]);
            assert_eq!(globs.always(), recorded.always.contains(glob), "{glob}");
            if globs.always() {
                continue;
            }
            let found: Vec<&String> = recorded.files.iter().filter(|file| globs.matches(file)).collect();
            if found != expected.iter().collect::<Vec<_>>() {
                wrong.push(format!("{glob}: found {found:?}, expected {expected:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn one_item_can_hold_a_list() {
        let globs = Globs::new(&["src/**/*.{ts,tsx}, docs/*.md"]);
        assert!(globs.matches("src/a/b.tsx") && globs.matches("docs/x.md"));
        assert!(!globs.matches("docs/a/x.md"));
    }

    #[test]
    fn a_negation_cannot_reopen_a_folder_that_is_covered() {
        assert!(Globs::new(&["src", "!src/deep"]).matches("src/deep/b.ts"));
        assert!(!Globs::new(&["src/**/*", "!src/a.ts"]).matches("src/a.ts"));
        assert!(Globs::new(&["!src/a.ts", "src/**/*"]).matches("src/a.ts"));
    }

    #[test]
    fn an_empty_list_has_no_condition() {
        assert!(Globs::new::<String>(&[]).always());
        assert!(!Globs::new(&["**", "src/**"]).always());
        assert!(Globs::new(&["**", "src/**"]).matches("any/file"));
    }

    #[test]
    fn an_expansion_over_the_budget_matches_nothing() {
        let huge = "{a,b,c,d,e,f,g,h,i,j}".repeat(4);
        let globs = Globs::new(&[huge.as_str(), "src/*.ts"]);
        assert!(!globs.matches("aaaa") && globs.matches("src/a.ts"));
    }

    #[test]
    fn broken_patterns_match_nothing() {
        for glob in ["[", "a[b", "[]", "!", "/", "//", "\\", "{", "}", "{{", "[z-a]"] {
            assert!(!Globs::new(&[glob]).matches("src/a.ts"), "{glob}");
        }
    }

    #[test]
    fn folders_that_a_pattern_names() {
        let all: Vec<String> =
            ["", "docs", "pkg", "pkg/one", "pkg/one/src", "src", "src/api", "src/api/v1"].map(String::from).to_vec();
        let named = |glob: &str| Globs::new(&[glob]).folders(&all);
        assert_eq!(named("src/api/**/*.ts"), ["src/api"]);
        assert_eq!(named("src/**"), ["pkg/one/src", "src"]);
        assert_eq!(named("/src/**"), ["src"]);
        assert_eq!(named("pkg/*/src/**/*"), ["pkg/one/src"]);
        assert_eq!(named("docs/*.md"), ["docs"]);
        assert_eq!(named("docs/guide.md"), ["docs"]);
        assert_eq!(named("*.ts"), [""]);
        assert_eq!(named("guide.md"), [""]);
        assert!(named("gone/**/*").is_empty());
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_safe(glob in ".{0,40}", path in "[a-z/.]{1,30}") {
            let globs = Globs::new(&[glob]);
            globs.matches(&path);
            globs.folders(&["".into(), path]);
        }
    }
}
