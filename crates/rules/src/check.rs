use crate::{
    Config, Finding,
    source::{Comment, Source, Token},
};
use regex::Regex;
use std::{collections::BTreeMap, path::Path, sync::LazyLock};

struct Report<'a> {
    source: &'a Source,
    findings: &'a mut Vec<Finding>,
}

impl Report<'_> {
    fn add(&mut self, line: usize, rule: &str, message: impl Into<String>) {
        if !allowed(&self.source.comments, line, rule) {
            let path = self.source.path.clone();
            self.findings.push(Finding { path, line, rule: rule.into(), message: message.into() });
        }
    }
}

/// `// rules: allow(<rule>) <reason>` on the line, or on the line above.
fn allowed(comments: &[Comment], line: usize, rule: &str) -> bool {
    let near = comments.iter().filter(|c| c.line == line || c.line + c.lines == line);
    near.flat_map(|comment| comment.text.lines())
        .any(|text| text.strip_prefix(&format!("rules: allow({rule})")).is_some_and(|reason| reason.trim().len() > 5))
}

pub fn source(config: &Config, product: Option<&str>, source: &Source, findings: &mut Vec<Finding>) {
    let mut report = Report { source, findings };
    bans(config, source, &mut report);
    errors(config, source, &mut report);
    comments(config, source, &mut report);
    if source.package == "window" || source.package == "ui" {
        interface_text(source, &mut report);
    }

    let lines = source.lines_of_code();
    if lines > config.size.file && !source.for_tests {
        report.add(1, "size", format!("This file has {lines} lines. The maximum is {}. Divide it.", config.size.file));
    }
    if let Some(product) = product {
        for (index, text) in source.text.lines().enumerate() {
            let declares = source.package == "ui" && text.contains("const PRODUCT");
            if text.to_lowercase().contains(product) && !declares {
                report.add(index + 1, "product", "The name of the product can change. Use `ui::PRODUCT`.");
            }
        }
    }
    secrets(&source.path, &source.text, report.findings);
}

fn bans(config: &Config, source: &Source, report: &mut Report) {
    let uses = imports(&source.tokens);
    for ban in config.bans.iter().filter(|ban| ban.covers(&source.package)) {
        for text in &ban.code {
            let pattern = split(text);
            for (index, token) in source.code() {
                if matches(&source.tokens[index..], &pattern) && !part_of_longer_path(&source.tokens, index, &pattern) {
                    report.add(
                        token.line,
                        &ban.name,
                        format!("`{text}` is not permitted in `{}`. {}", source.package, ban.why),
                    );
                }
            }
            for (path, line, test) in &uses {
                if !*test && !source.for_tests && path.starts_with(&pattern) {
                    report.add(
                        *line,
                        &ban.name,
                        format!("`{text}` is not permitted in `{}`. {}", source.package, ban.why),
                    );
                }
            }
        }
    }
}

pub(crate) fn split(text: &str) -> Vec<String> {
    static PIECE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w+|[^\w\s]").expect("a correct pattern"));
    PIECE.find_iter(text).map(|piece| piece.as_str().to_string()).collect()
}

pub(crate) fn matches(tokens: &[Token], pattern: &[String]) -> bool {
    tokens.len() >= pattern.len() && pattern.iter().zip(tokens).all(|(wanted, token)| *wanted == token.text)
}

/// `rgb(` is not in `my::rgb(` or in `.rgb(`, and `fn rgb(` declares another function.
fn part_of_longer_path(tokens: &[Token], index: usize, pattern: &[String]) -> bool {
    let first_is_name = pattern.first().is_some_and(|first| first.starts_with(|c: char| c.is_alphabetic()));
    let before = index.checked_sub(1).and_then(|i| tokens.get(i)).map(|token| token.text.as_str());
    first_is_name && matches!(before, Some("." | "fn" | ":"))
}

/// Each path of each `use`, with the groups opened: `use a::{b, c::d}` gives `a::b` and `a::c::d`.
fn imports(tokens: &[Token]) -> Vec<(Vec<String>, usize, bool)> {
    let mut found = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if token.text != "use" || token.literal {
            continue;
        }
        let mut path: Vec<String> = Vec::new();
        let mut outer: Vec<usize> = Vec::new();
        for token in &tokens[index + 1..] {
            match token.text.as_str() {
                ";" | "," | "}" => {
                    if path.last().is_some_and(|last| last != ":") {
                        found.push((path.clone(), token.line, token.test));
                    }
                    if token.text == ";" {
                        break;
                    }
                    if token.text == "}" {
                        outer.pop();
                    }
                    path.truncate(outer.last().copied().unwrap_or(0));
                }
                "{" => outer.push(path.len()),
                text => path.push(text.to_string()),
            }
        }
    }
    found
}

fn arguments(tokens: &[Token], open: usize) -> &[Token] {
    let mut depth = 0;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &tokens[open + 1..index];
        }
    }
    &[]
}

fn error_calls<'a>(names: &'a [String], source: &'a Source) -> impl Iterator<Item = (&'a Token, &'a [Token])> {
    source.code().filter_map(move |(index, token)| {
        let next = |step: usize| source.tokens.get(index + step).map(|t| t.text.as_str());
        (names.contains(&token.text) && next(1) == Some("!") && next(2) == Some("("))
            .then(|| (token, arguments(&source.tokens, index + 2)))
    })
}

fn code_of(arguments: &[Token]) -> Option<&str> {
    let found = arguments.windows(3).find(|w| w[0].text == "code" && w[1].text == "=" && w[2].literal)?;
    Some(found[2].text.trim_matches('"'))
}

fn errors(config: &Config, source: &Source, report: &mut Report) {
    static FORM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_]*(\.[a-z0-9_]+)+$").expect("a correct pattern"));
    for (token, arguments) in error_calls(&config.errors.needs_code, source) {
        match code_of(arguments) {
            None => report.add(
                token.line,
                "error-code",
                "This error has no code. Write `error!(code = \"area.action\", %error, \"What failed\")`.",
            ),
            Some(code) if !FORM.is_match(code) => {
                report.add(token.line, "error-code", format!("The code `{code}` must look like `area.action`."));
            }
            Some(_) => {}
        }
        let message = arguments.iter().rev().find(|token| token.literal);
        if message.is_some_and(|message| message.text.contains('{')) {
            report.add(
                token.line,
                "error-code",
                "The message has a value in it, so two equal errors look different. Put the value in a field.",
            );
        }
    }
}

/// One code is one place, so that a fault always names its cause.
pub fn codes(sources: &[Source], findings: &mut Vec<Finding>) {
    let names = ["error".to_string()];
    let mut places: BTreeMap<String, Vec<(&Source, usize)>> = BTreeMap::new();
    for source in sources {
        for (token, arguments) in error_calls(&names, source) {
            if let Some(code) = code_of(arguments) {
                places.entry(code.into()).or_default().push((source, token.line));
            }
        }
    }
    for (code, places) in places.iter().filter(|(_, places)| places.len() > 1) {
        for (source, line) in &places[1..] {
            let (first, at) = places[0];
            let message = format!("The code `{code}` is already at {}:{at}. Use another code.", first.path.display());
            Report { source, findings }.add(*line, "error-code", message);
        }
    }
}

fn comments(config: &Config, source: &Source, report: &mut Report) {
    for comment in source.comments.iter().filter(|comment| !comment.text.starts_with("rules: allow(")) {
        let mut in_block = false;
        for (index, text) in comment.text.lines().enumerate() {
            if text.trim_start().starts_with("```") {
                in_block = !in_block;
            }
            if !in_block {
                prose(text, |message| report.add(comment.line + index, "prose", message));
            }
        }
        let lower = comment.text.to_lowercase();
        if let Some(word) = config.history.words.iter().find(|word| contains_word(&lower, word)) {
            report.add(
                comment.line,
                "history",
                format!("\"{word}\" tells how the code came to be. Say only what is true now."),
            );
        }
        if comment.lines > config.size.comment && !comment.header && !comment.text.contains("```") {
            report.add(
                comment.line,
                "size",
                format!("This comment has {} lines. Keep the reason, or move the text to docs/.", comment.lines),
            );
        }
    }
}

fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn prose(text: &str, mut add: impl FnMut(&str)) {
    static CODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"`[^`]*`|\]\([^)]*\)|&\w+;").expect("a correct pattern"));
    let text = CODE.replace_all(text, "");
    if text.contains('—') {
        add("No em dash. Write two sentences, or use parentheses.");
    }
    if text.contains(';') {
        add("No semicolon in a text. Write two sentences.");
    }
}

pub fn document(path: &Path, text: &str, findings: &mut Vec<Finding>) {
    let mut in_block = false;
    for (index, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            in_block = !in_block;
        }
        if !in_block {
            prose(line, |message| {
                let path = path.to_path_buf();
                findings.push(Finding { path, line: index + 1, rule: "prose".into(), message: message.into() });
            });
        }
    }
}

fn french(text: &str) -> bool {
    const LETTERS: [char; 15] = ['à', 'â', 'ç', 'é', 'è', 'ê', 'ë', 'î', 'ï', 'ô', 'û', 'ù', 'œ', '«', '»'];
    const WORDS: [&str; 12] = ["le", "la", "les", "des", "une", "est", "pas", "avec", "pour", "dans", "sur", "puis"];
    text.contains(LETTERS)
        || text.split(|letter: char| !letter.is_alphabetic()).any(|word| WORDS.contains(&word.to_lowercase().as_str()))
}

/// The user reads these strings, in short English.
fn interface_text(source: &Source, report: &mut Report) {
    static STRAIGHT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b[A-Za-zÀ-ÿ]+'[A-Za-zÀ-ÿ]").expect("a correct pattern"));
    for (_, token) in source.code().filter(|(_, token)| token.literal && token.text.starts_with('"')) {
        let text = &token.text;
        if !text.contains(' ') {
            continue;
        }
        if french(text) {
            report.add(token.line, "english", "Write the texts that the user reads in English.");
        }
        if STRAIGHT.is_match(text) {
            report.add(token.line, "english", "Use the typographic apostrophe ’ in a text that the user reads.");
        }
        if text.contains('—') {
            report.add(token.line, "english", "No em dash in a text that the user reads.");
        }
        if text.contains("...") {
            report.add(token.line, "english", "Use … and not three points.");
        }
    }
}

pub fn secrets(path: &Path, text: &str, findings: &mut Vec<Finding>) {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"sk-[A-Za-z0-9_-]{24,}|gh[pousr]_[A-Za-z0-9]{30,}|AKIA[0-9A-Z]{16}|xox[bap]-[0-9A-Za-z-]{20,}",
            r"|eyJ[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{10,}|-----BEGIN [A-Z ]*PRIVATE KEY",
        ))
        .expect("a correct pattern")
    });
    static MAIL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[A-Za-z0-9._-]+@([A-Za-z0-9-]+\.)+(com|fr|net|io|org|dev)\b").expect("a correct pattern")
    });
    let mut above = "";
    for (index, line) in text.lines().enumerate() {
        let before = std::mem::replace(&mut above, line);
        if line.contains("rules: allow(secret)") || before.contains("rules: allow(secret)") {
            continue;
        }
        let mut add = |message: &str| {
            let path = path.to_path_buf();
            findings.push(Finding { path, line: index + 1, rule: "secret".into(), message: message.into() });
        };
        if SECRET.is_match(line) {
            add("This looks like a secret. If it is real, revoke it. If it is an example, make it shorter.");
        }
        for mail in MAIL.find_iter(line) {
            if !mail.as_str().contains("@example.")
                && !mail.as_str().contains("@anthropic.com")
                && !mail.as_str().starts_with("git@")
            {
                add("No real address in the repository. Use `name@example.com`.");
            }
        }
    }
}

/// The file that declares the name of the product.
pub const PRODUCT_HOME: &str = "crates/ui/src/lib.rs";

pub fn product(sources: &[Source]) -> Option<String> {
    let source = sources.iter().find(|source| source.path == Path::new(PRODUCT_HOME))?;
    let at = source.tokens.iter().position(|token| token.text == "PRODUCT")?;
    let name = source.tokens[at..].iter().find(|token| token.literal)?;
    Some(name.text.trim_matches('"').to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
        [layers]
        [tests]
        can_use = []
        [size]
        file = 12
        comment = 3
        [errors]
        needs_code = ["error"]
        [history]
        words = ["formerly"]
        [[ban]]
        name = "color"
        code = ["rgb("]
        except = ["ui"]
        why = "Use a token."
        [[ban]]
        name = "frame"
        code = ["std::fs", "thread::sleep", ".block_on("]
        only = ["window"]
        why = "Too slow."
    "#;

    fn check(package: &str, text: &str) -> Vec<(usize, String)> {
        let config: Config = toml::from_str(CONFIG).unwrap();
        let file = Source::parse(format!("crates/{package}/src/a.rs").into(), package.into(), text.into()).unwrap();
        let mut findings = Vec::new();
        source(&config, Some("zorglub"), &file, &mut findings);
        findings.into_iter().map(|finding| (finding.line, finding.rule)).collect()
    }

    fn found(line: usize, rule: &str) -> Vec<(usize, String)> {
        vec![(line, rule.into())]
    }

    #[test]
    fn a_ban_sees_the_calls_and_the_imports() {
        assert_eq!(check("window", "fn a() { rgb(0xff); }"), found(1, "color"));
        assert_eq!(check("ui", "fn a() { rgb(0xff); }"), []);
        assert_eq!(check("window", "use std::{path::Path, fs::read};"), found(1, "frame"));
        assert_eq!(check("window", "fn a() { std::fs::read(b); }"), found(1, "frame"));
        assert_eq!(check("window", "fn a() { x.block_on(b); }"), found(1, "frame"));
        assert_eq!(check("core", "use std::fs;"), []);
    }

    #[test]
    fn a_ban_does_not_see_a_text_a_comment_a_test_or_another_name() {
        assert_eq!(check("window", "// rgb(1)\nconst A: &str = \"rgb(1)\";"), []);
        assert_eq!(check("window", "#[cfg(test)]\nmod tests { fn a() { rgb(1); } }"), []);
        assert_eq!(check("window", "fn rgb(a: u8) {}\nfn b() { my::rgb(1); }"), []);
    }

    #[test]
    fn a_line_can_have_a_reason() {
        let allowed = "// rules: allow(color) the logo of the forge has its own color\nfn a() { rgb(1); }";
        assert_eq!(check("window", allowed), []);
        assert_eq!(check("window", "// rules: allow(color)\nfn a() { rgb(1); }"), found(2, "color"));
    }

    #[test]
    fn an_error_has_a_code_and_a_fixed_message() {
        assert_eq!(check("a", "fn a() { error!(code = \"a.b\", %error, \"It failed\"); }"), []);
        assert_eq!(check("a", "fn a() { tracing::error!(%error, \"It failed\"); }"), found(1, "error-code"));
        assert_eq!(check("a", "fn a() { error!(code = \"A b\", \"It failed\"); }"), found(1, "error-code"));
        assert_eq!(check("a", "fn a() { error!(code = \"a.b\", \"It failed: {e}\"); }"), found(1, "error-code"));
    }

    #[test]
    fn two_places_cannot_share_a_code() {
        let text = "fn a() { error!(code = \"a.b\", \"x\"); }\nfn b() { error!(code = \"a.b\", \"y\"); }";
        let file = Source::parse("a.rs".into(), "a".into(), text.into()).unwrap();
        let mut findings = Vec::new();
        codes(&[file], &mut findings);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 2);
    }

    #[test]
    fn a_comment_speaks_of_now_in_short() {
        assert_eq!(check("a", "// It formerly reads the file.\nfn a() {}"), found(1, "history"));
        assert_eq!(check("a", "/// One thing; another.\nfn a() {}"), found(1, "prose"));
        assert_eq!(check("a", "/// The `a;b` form.\nfn a() {}"), []);
        assert_eq!(check("a", "// a\n// b\n// c\n// d\nfn a() {}"), found(1, "size"));
    }

    #[test]
    fn the_file_and_the_product_name() {
        assert_eq!(check("a", &"fn a() {}\n".repeat(13)), found(1, "size"));
        assert_eq!(check("a", "const A: &str = \"Zorglub\";"), found(1, "product"));
    }

    #[test]
    fn the_text_of_the_interface() {
        assert_eq!(check("window", "const A: &str = \"Don't stop now\";"), found(1, "english"));
        assert_eq!(check("window", "const A: &str = \"Don’t stop now\";"), []);
        assert_eq!(check("ui", "const A: &str = \"Relire la page\";"), found(1, "english"));
        assert_eq!(check("window", "const A: &str = \"Réglages du fil\";"), found(1, "english"));
        assert_eq!(check("window", "#[cfg(test)]\nmod tests { const A: &str = \"Réglages du fil\"; }"), []);
    }

    #[test]
    fn a_secret_and_an_address() {
        let mut findings = Vec::new();
        // rules: allow(secret) the test of this rule
        let text = "token = sk-abcdefghijklmnopqrstuvwxyz\nmail a@example.com\nmail bob@corp.com";
        secrets(Path::new("a.md"), text, &mut findings);
        assert_eq!(findings.iter().map(|f| f.line).collect::<Vec<_>>(), [1, 3]);
    }
}
