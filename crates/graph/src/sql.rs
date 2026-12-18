use regex::Regex;
use std::sync::LazyLock;

/// What a text of SQL defines.
#[derive(Debug, Default)]
pub struct Found {
    pub columns: Vec<(String, u32)>,
    pub statements: Vec<Statement>,
}

/// A statement that changes the schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    /// The statement in one short line.
    pub subject: String,
    /// The statement without its comments and its layout.
    pub body: String,
    pub line: u32,
    /// Existing data or existing readers can break.
    pub destructive: bool,
    /// Columns that the statement deletes or renames.
    pub drops: Vec<(String, u32)>,
}

const MAX_SUBJECT: usize = 80;

static SQL: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?x)\b(?:
            (?:SELECT|select)\s | (?:INSERT\s+INTO|insert\s+into)\s | (?:UPDATE|update)\s | (?:WITH|with)\s
            | (?:CREATE|create|ALTER|alter|DROP|drop)\s+[A-Za-z]
        )",
    )
    .ok()
});

pub fn may_be_sql(text: &str) -> bool {
    const SHORTEST: usize = 12;
    text.len() > SHORTEST && SQL.as_ref().is_some_and(|sql| sql.is_match(text))
}

pub fn read(text: &str, first_line: u32) -> Found {
    let mut found = Found::default();
    let tokens = tokens(text, first_line);
    for statement in tokens.split(|token| token.is(";")) {
        read_statement(statement, &mut found);
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Word,
    Quoted,
    Text,
    Mark,
}

#[derive(Debug, Clone)]
struct Token<'a> {
    kind: Kind,
    text: &'a str,
    line: u32,
    depth: u32,
}

impl Token<'_> {
    fn is(&self, text: &str) -> bool {
        matches!(self.kind, Kind::Word | Kind::Mark) && self.text.eq_ignore_ascii_case(text)
    }

    fn is_any(&self, words: &[&str]) -> bool {
        words.iter().any(|word| self.is(word))
    }

    fn is_name(&self) -> bool {
        matches!(self.kind, Kind::Word | Kind::Quoted)
            && !self.text.starts_with(|first: char| first.is_ascii_digit() || first == '{')
            && !self.is_any(RESERVED)
    }
}

const RESERVED: &[&str] = &[
    "select",
    "distinct",
    "from",
    "where",
    "null",
    "as",
    "on",
    "and",
    "or",
    "not",
    "case",
    "end",
    "true",
    "false",
    "all",
    "default",
    "returning",
    "values",
    "set",
    "into",
    "by",
];

fn tokens(text: &str, first_line: u32) -> Vec<Token<'_>> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let (mut at, mut line, mut depth) = (0, first_line, 0_u32);
    while at < bytes.len() {
        let start = at;
        let mut kind = Kind::Mark;
        let mut inner = None;
        match bytes[at] {
            b'\n' => {
                line += 1;
                at += 1;
                continue;
            }
            b'-' if bytes.get(at + 1) == Some(&b'-') => {
                at = text[at..].find('\n').map_or(bytes.len(), |end| at + end);
                continue;
            }
            b'/' if bytes.get(at + 1) == Some(&b'*') => {
                let end = text[at..].find("*/").map_or(bytes.len(), |end| at + end + 2);
                line += newlines(&text[at..end]);
                at = end;
                continue;
            }
            b'\\' => {
                at += if matches!(bytes.get(at + 1), Some(b'n' | b't' | b'r')) { 2 } else { 1 };
                continue;
            }
            byte if byte.is_ascii_whitespace() => {
                at += 1;
                continue;
            }
            b'{' => {
                let end = text[at..].find('}').map_or(bytes.len(), |end| at + end + 1);
                let name = text[at + 1..end].trim_end_matches('}').trim();
                inner = (!name.is_empty()).then_some(name);
                kind = Kind::Word;
                at = end;
            }
            quote @ (b'"' | b'`' | b'\'') => {
                let end = text[at + 1..].find(quote as char).map_or(bytes.len(), |end| at + end + 2);
                inner = Some(text[at + 1..end].trim_end_matches(quote as char));
                kind = if quote == b'\'' { Kind::Text } else { Kind::Quoted };
                at = end;
            }
            byte if is_word(byte) => {
                at += bytes[at..].iter().take_while(|byte| is_word(**byte)).count();
                kind = Kind::Word;
            }
            _ => at += text[at..].chars().next().map_or(1, char::len_utf8),
        }
        let raw = &text[start..at];
        if raw == ")" {
            depth = depth.saturating_sub(1);
        }
        tokens.push(Token { kind, text: inner.unwrap_or(raw), line, depth });
        if raw == "(" {
            depth += 1;
        }
        line += newlines(raw);
    }
    tokens
}

fn newlines(text: &str) -> u32 {
    text.matches('\n').count() as u32
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}

fn read_statement(tokens: &[Token], found: &mut Found) {
    let Some(first) = tokens.first() else { return };
    // A sentence starts with one capital letter. SQL is all in capitals or all in small letters.
    if first.kind != Kind::Word || (first.text != first.text.to_uppercase() && first.text != first.text.to_lowercase())
    {
        return;
    }
    let second = tokens.get(1);
    let next = |words: &[&str]| second.is_some_and(|token| token.is_any(words));
    if first.is("create") || first.is("drop") || first.is("alter") {
        schema(tokens, found);
    } else if first.is("insert") && next(&["into"]) {
        inserted(tokens, found);
        queries(tokens, found);
    } else if first.is("select") && tokens.iter().any(|token| token.is("from"))
        || first.is("with") && tokens.iter().any(|token| token.is("as"))
    {
        queries(tokens, found);
    } else if first.is("update") && tokens.iter().take(6).any(|token| token.is("set")) {
        assignments(tokens, found);
        queries(tokens, found);
    }
}

/// The columns that a query gives back. The reader sees the alias, not the expression.
fn queries(tokens: &[Token], found: &mut Found) {
    for (start, token) in tokens.iter().enumerate().filter(|(_, token)| token.is_any(&["select", "returning"])) {
        let depth = token.depth;
        let inside = tokens[start + 1..]
            .iter()
            .take_while(|token| token.depth > depth || (token.depth == depth && !token.is("from")));
        let inside: Vec<&Token> = inside.filter(|token| !token.is("distinct")).collect();
        for item in inside.split(|token| token.depth == depth && token.is(",")) {
            let alias = item.iter().rposition(|token| token.depth == depth && token.is("as"));
            let column = match alias {
                Some(at) => item.get(at + 1),
                None if item
                    .iter()
                    .enumerate()
                    .all(|(at, token)| if at % 2 == 1 { token.is(".") } else { token.is_name() }) =>
                {
                    item.last()
                }
                None => None,
            };
            found.columns.extend(column.filter(|token| token.is_name()).map(|token| (token.text.into(), token.line)));
        }
    }
}

fn inserted(tokens: &[Token], found: &mut Found) {
    let Some(open) = tokens.iter().take(6).position(|token| token.is("(")) else { return };
    let inside = tokens[open + 1..].iter().take_while(|token| !token.is(")"));
    found.columns.extend(inside.filter(|token| token.is_name()).map(|token| (token.text.into(), token.line)));
    assignments(&tokens[open..], found);
}

fn assignments(tokens: &[Token], found: &mut Found) {
    let Some(set) = tokens.iter().position(|token| token.is("set")) else { return };
    let depth = tokens[set].depth;
    for (at, token) in tokens.iter().enumerate().skip(set + 1) {
        if token.is_any(&["where", "from", "returning"]) && token.depth == depth {
            return;
        }
        let starts = at == set + 1 || (tokens[at - 1].is(",") && token.depth == depth);
        if starts && token.is_name() && tokens.get(at + 1).is_some_and(|next| next.is("=")) {
            found.columns.push((token.text.into(), token.line));
        }
    }
}

fn schema(tokens: &[Token], found: &mut Found) {
    const FILLERS: &[&str] = &["or", "replace", "temp", "temporary", "unlogged", "unique", "materialized", "external"];
    const OBJECTS: &[&str] = &[
        "table",
        "index",
        "view",
        "type",
        "schema",
        "extension",
        "function",
        "procedure",
        "trigger",
        "sequence",
        "column",
        "domain",
        "policy",
        "role",
        "database",
        "constraint",
    ];
    let Some(at) = tokens.iter().skip(1).position(|token| !token.is_any(FILLERS)).map(|at| at + 1) else { return };
    let object = &tokens[at];
    let has = |words: &[&str]| tokens[at..].iter().any(|token| token.is_any(words));
    let creates_table = tokens[0].is("create") && object.is("table");
    if !object.is_any(OBJECTS)
        || tokens.len() < at + 2
        || (creates_table && !has(&["(", "as"]))
        || (tokens[0].is("create") && object.is("index") && !has(&["on"]))
    {
        return;
    }

    let mut drops = Vec::new();
    if creates_table {
        created_columns(&tokens[at..], found);
    } else if tokens[0].is("alter") && object.is("table") {
        altered_columns(&tokens[at..], found, &mut drops);
    }
    let destroys = tokens[0].is("drop") && object.is_any(&["table", "view", "type", "schema", "column", "database"]);
    let changes = tokens[0].is("alter") && has(&["drop", "rename", "type"]) && !object.is("index");
    let end = if creates_table {
        tokens.iter().position(|token| token.is("(")).unwrap_or(tokens.len())
    } else {
        tokens.len()
    };
    found.statements.push(Statement {
        subject: short(&text(&tokens[..end])),
        body: text(tokens),
        line: tokens[0].line,
        destructive: destroys || changes,
        drops,
    });
}

fn created_columns(tokens: &[Token], found: &mut Found) {
    const RULES: &[&str] = &["primary", "foreign", "unique", "constraint", "check", "index", "key", "exclude", "like"];
    let Some(open) = tokens.iter().position(|token| token.is("(")) else { return };
    let depth = tokens[open].depth + 1;
    for (at, token) in tokens.iter().enumerate().skip(open + 1) {
        if token.depth < depth {
            return;
        }
        let starts =
            at == open + 1 || (token.depth == depth && tokens[at - 1].is(",") && tokens[at - 1].depth == depth);
        if starts && token.is_name() && !(token.kind == Kind::Word && token.is_any(RULES)) {
            found.columns.push((token.text.into(), token.line));
        }
    }
}

fn altered_columns(tokens: &[Token], found: &mut Found, drops: &mut Vec<(String, u32)>) {
    const NOT_COLUMNS: &[&str] = &["constraint", "primary", "foreign", "unique", "check", "index", "key", "partition"];
    for (at, token) in tokens.iter().enumerate().filter(|(_, token)| token.is_any(&["add", "drop", "rename"])) {
        let mut rest = tokens[at + 1..]
            .iter()
            .skip_while(|token| token.is_any(&["column", "if", "not", "exists"]))
            .take_while(|token| !token.is(","));
        let Some(name) = rest.next().filter(|name| name.is_name() && !name.is_any(NOT_COLUMNS) && !name.is("to"))
        else {
            continue;
        };
        let column = (name.text.to_string(), name.line);
        match token.text.to_ascii_lowercase().as_str() {
            "add" => found.columns.push(column),
            // `ALTER COLUMN x DROP NOT NULL` deletes a rule, not a column.
            "drop" if !tokens[..at].iter().rev().take(3).any(|token| token.is("alter")) => drops.push(column),
            "rename" if rest.next().is_some_and(|token| token.is("to")) => {
                drops.push(column);
                found.columns.extend(rest.next().map(|name| (name.text.to_string(), name.line)));
            }
            _ => {}
        }
    }
}

fn text(tokens: &[Token]) -> String {
    let mut out = String::new();
    let mut last: Option<&Token> = None;
    for token in tokens {
        let is_mark = token.kind == Kind::Mark;
        let is_operator = |token: &Token| token.kind == Kind::Mark && !matches!(token.text, "," | ")" | "(" | ".");
        let is_tight = (is_mark && matches!(token.text, "," | ")" | "." | "("))
            || last.is_some_and(|last| matches!(last.text, "(" | ".") && last.kind == Kind::Mark)
            || (is_operator(token) && last.is_some_and(is_operator));
        if last.is_some() && !is_tight {
            out.push(' ');
        }
        match token.kind {
            Kind::Text => out.extend(["'", token.text, "'"]),
            _ => out.push_str(token.text),
        }
        last = Some(token);
    }
    out
}

fn short(text: &str) -> String {
    match text.char_indices().nth(MAX_SUBJECT) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns(text: &str) -> Vec<String> {
        read(text, 1).columns.into_iter().map(|(name, line)| format!("{name} {line}")).collect()
    }

    fn statement(text: &str) -> Statement {
        let mut found = read(text, 1).statements;
        assert_eq!(found.len(), 1, "{text}");
        found.remove(0)
    }

    #[test]
    fn columns_that_a_query_gives_back() {
        assert_eq!(
            columns(
                "SELECT DISTINCT p.id, title,\n  metadata->>'space' AS space_key, count(*) AS total, 1\nFROM pages p"
            ),
            ["id 1", "title 1", "space_key 2", "total 2"]
        );
        assert_eq!(
            columns("with hits as (select id, (a + b) as rank from x) select hits.rank from hits"),
            ["id 1", "rank 1", "rank 1"]
        );
        assert_eq!(columns("DELETE FROM pages WHERE id = 1").len(), 0);
    }

    #[test]
    fn columns_that_a_query_writes() {
        assert_eq!(
            columns(
                "INSERT INTO pages (id, body) VALUES (%s, %s) ON CONFLICT (id) DO UPDATE SET body = EXCLUDED.body RETURNING id"
            ),
            ["id 1", "body 1", "body 1", "id 1"]
        );
        assert_eq!(columns("UPDATE pages SET a = f(x, y = 1), \"b\" = 2 WHERE c = 3"), ["a 1", "b 1"]);
    }

    #[test]
    fn a_sentence_is_not_a_query() {
        for text in [
            "Select a page from the list",
            "Update the page and set a title",
            "create a table from the list",
            "create table of contents",
            "drop the mic",
            "with love",
        ] {
            let found = read(text, 1);
            assert!(found.columns.is_empty() && found.statements.is_empty(), "{text}: {found:?}");
        }
    }

    #[test]
    fn a_created_table_gives_its_columns() {
        let text = "-- pages\nCREATE TABLE IF NOT EXISTS {TABLE} (\n  id bigint PRIMARY KEY,\n  embedding vector(1536),\n  text_tsv tsvector GENERATED ALWAYS AS (to_tsvector('simple', text)) STORED,\n  UNIQUE (id, embedding)\n)";
        assert_eq!(columns(text), ["id 3", "embedding 4", "text_tsv 5"]);
        let statement = statement(text);
        assert_eq!(statement.subject, "CREATE TABLE IF NOT EXISTS TABLE");
        assert_eq!(statement.line, 2);
        assert!(!statement.destructive);
    }

    #[test]
    fn an_altered_table_adds_deletes_and_renames() {
        let add = statement("ALTER TABLE pages ADD COLUMN IF NOT EXISTS text_tsv tsvector");
        assert_eq!(add.subject, "ALTER TABLE pages ADD COLUMN IF NOT EXISTS text_tsv tsvector");
        assert!(!add.destructive && add.drops.is_empty());

        let drop = statement("alter table pages drop column full_text, add column body text");
        assert!(drop.destructive);
        assert_eq!(drop.drops, [("full_text".to_string(), 1)]);

        let rename = statement("ALTER TABLE pages RENAME COLUMN a1 TO b1");
        assert_eq!(rename.drops, [("a1".to_string(), 1)]);
        assert_eq!(columns("ALTER TABLE pages RENAME COLUMN a1 TO b1"), ["b1 1"]);

        assert!(statement("ALTER TABLE pages ALTER COLUMN a1 DROP NOT NULL").drops.is_empty());
        assert!(statement("ALTER TABLE pages DROP CONSTRAINT pages_key").drops.is_empty());
        assert!(statement("ALTER TABLE pages RENAME TO sheets").drops.is_empty());
    }

    #[test]
    fn several_statements_in_one_text() {
        let found = read("CREATE INDEX a ON t (b);\nDROP TABLE old;\nDROP INDEX c;\n", 10);
        let seen: Vec<_> =
            found.statements.iter().map(|one| (one.subject.as_str(), one.line, one.destructive)).collect();
        assert_eq!(
            seen,
            [("CREATE INDEX a ON t(b)", 10, false), ("DROP TABLE old", 11, true), ("DROP INDEX c", 12, false)]
        );
    }

    #[test]
    fn the_subject_keeps_the_places_that_the_code_fills() {
        assert_eq!(
            statement("CREATE INDEX IF NOT EXISTS {} ON {table} ((metadata->>'page_id'))").subject,
            "CREATE INDEX IF NOT EXISTS {} ON table((metadata ->> 'page_id'))"
        );
        assert_eq!(statement("ALTER TABLE {} ADD COLUMN body text").subject, "ALTER TABLE {} ADD COLUMN body text");
    }

    #[test]
    fn the_layout_and_the_comments_do_not_change_the_body() {
        let a = statement("CREATE TABLE t (\n  id int -- the key\n)");
        let b = statement("CREATE TABLE t (id int)");
        assert_eq!(a.body, b.body);
    }

    #[test]
    fn a_broken_text_does_not_stop_the_reader() {
        for text in
            ["SELECT 'a FROM b", "CREATE TABLE t (\"id", "SELECT {", "ALTER TABLE", "UPDATE é SET ï = 1", "/* SELECT"]
        {
            read(text, 1);
        }
    }
}
