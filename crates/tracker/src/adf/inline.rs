use super::blocks::{attr, children, kind};
use serde_json::Value;
use time::OffsetDateTime;

/// The order is the one of the signs, from the outside.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Mark {
    Link(String),
    /// A color often says something, such as the lines to delete in red. The window shows only the words.
    Behind(&'static str),
    Color(&'static str),
    Strong,
    Strike,
    Em,
    /// Markdown has no sign for them, so they are tags of HTML.
    Above,
    Below,
}

impl Mark {
    fn opening(&self) -> String {
        match self {
            Self::Link(_) => "[".into(),
            Self::Behind(color) => format!("<span style=\"background: {color}\">"),
            Self::Color(color) => format!("<span style=\"color: {color}\">"),
            Self::Strong => "**".into(),
            Self::Strike => "~~".into(),
            Self::Em => "*".into(),
            Self::Above => "<sup>".into(),
            Self::Below => "<sub>".into(),
        }
    }

    fn closing(&self) -> String {
        match self {
            // A parenthesis or a space ends the address, except between these signs.
            Self::Link(url) if url.contains([' ', '(', ')']) => format!("](<{url}>)"),
            Self::Link(url) => format!("]({url})"),
            Self::Behind(_) | Self::Color(_) => "</span>".into(),
            Self::Above => "</sup>".into(),
            Self::Below => "</sub>".into(),
            _ => self.opening(),
        }
    }
}

/// The marks of a text, and `true` for a code.
fn marks(node: &Value) -> (Vec<Mark>, bool) {
    let (mut marks, mut code) = (Vec::new(), false);
    for mark in node["marks"].as_array().into_iter().flatten() {
        match kind(mark) {
            "link" if !attr(mark, "href").is_empty() => marks.push(Mark::Link(attr(mark, "href").into())),
            "strong" => marks.push(Mark::Strong),
            "strike" => marks.push(Mark::Strike),
            "em" => marks.push(Mark::Em),
            "subsup" => marks.push(if attr(mark, "type") == "sub" { Mark::Below } else { Mark::Above }),
            "textColor" => marks.extend(hue(attr(mark, "color"), 80).map(Mark::Color)),
            "backgroundColor" => marks.extend(hue(attr(mark, "color"), 24).map(Mark::Behind)),
            "code" => code = true,
            _ => {}
        }
    }
    // A link has its own color.
    if marks.iter().any(|mark| matches!(mark, Mark::Link(_))) {
        marks.retain(|mark| !matches!(mark, Mark::Color(_)));
    }
    marks.sort();
    marks.dedup();
    (marks, code)
}

/// The name of a color such as `#ff5630`. A color whose parts differ by less than `least` is a grey, and says nothing.
fn hue(color: &str, least: i32) -> Option<&'static str> {
    let parts =
        color.strip_prefix('#').filter(|hex| hex.len() == 6).and_then(|hex| u32::from_str_radix(hex, 16).ok())?;
    let [_, red, green, blue] = parts.to_be_bytes().map(i32::from);
    let (most, few) = (red.max(green).max(blue), red.min(green).min(blue));
    let wide = most - few;
    if wide < least {
        return None;
    }
    let angle = match most {
        _ if most == red => (60 * (green - blue) / wide).rem_euclid(360),
        _ if most == green => 120 + 60 * (blue - red) / wide,
        _ => 240 + 60 * (red - green) / wide,
    };
    Some(match angle {
        20..45 => "orange",
        45..70 => "yellow",
        70..165 => "green",
        165..195 => "teal",
        195..245 => "blue",
        245..335 => "purple",
        _ => "red",
    })
}

pub fn is_inline(node: &Value) -> bool {
    match kind(node) {
        "text" | "hardBreak" | "mention" | "emoji" | "date" | "status" | "inlineCard" | "mediaInline"
        | "placeholder" | "inlineExtension" => true,
        "paragraph" | "codeBlock" | "rule" | "media" | "blockCard" | "embedCard" | "extension" | "syncBlock" => false,
        // An unknown node without children is a word of the line.
        _ => node["content"].is_null(),
    }
}

/// The Markdown of the texts of one line.
pub fn line(nodes: &[Value]) -> String {
    let mut line = Line::default();
    nodes.iter().for_each(|node| line.push(node));
    line.close(0);
    line.out.truncate(line.out.trim_end().len());
    line.out
}

#[derive(Default)]
struct Line {
    out: String,
    open: Vec<Mark>,
}

impl Line {
    fn push(&mut self, node: &Value) {
        if kind(node) == "text" {
            return self.text(node);
        }
        self.close(0);
        match kind(node) {
            "hardBreak" => {
                self.out.truncate(self.out.trim_end_matches(' ').len());
                self.out.push_str("  \n");
            }
            "mention" => {
                let name = attr(node, "text").trim_start_matches('@');
                let name = if name.is_empty() { attr(node, "id") } else { name };
                self.out.push('@');
                self.words(name);
            }
            "emoji" => {
                let text = attr(node, "text");
                self.out.push_str(if text.is_empty() { attr(node, "shortName") } else { text });
            }
            "date" => self.out.push_str(&day(&node["attrs"]["timestamp"])),
            "inlineCard" => self.out.push_str(&card(node)),
            "mediaInline" => self.out.push_str(&image(node)),
            _ if children(node).is_empty() && own_text(node).is_empty() => self.out.push_str(&nameless(node)),
            _ if children(node).is_empty() => self.words(own_text(node)),
            _ => children(node).iter().for_each(|child| self.push(child)),
        }
    }

    fn is_at_start(&self) -> bool {
        let words = self.out.trim_end_matches(|c: char| c != '\n' && c.is_whitespace());
        words.is_empty() || words.ends_with('\n')
    }

    fn text(&mut self, node: &Value) {
        let text = node["text"].as_str().unwrap_or_default();
        let text = if self.is_at_start() {
            let words = text.trim_start();
            self.move_right(&text[..text.len() - words.len()]);
            words
        } else {
            text
        };
        if text.trim().is_empty() {
            return self.out.push_str(text);
        }
        let (mut marks, code) = marks(node);
        if let [Mark::Link(url)] = &marks[..]
            && url == text
            && url.contains("://")
            && !url.contains(char::is_whitespace)
        {
            self.close(0);
            return self.out.push_str(&format!("<{url}>"));
        }
        if code {
            marks.retain(|mark| matches!(mark, Mark::Link(_)));
        }
        let shared = self.open.iter().zip(&marks).take_while(|(a, b)| a == b).count();
        self.close(shared);
        // A sign of Markdown must touch the word, so the spaces go outside.
        let word = text.trim_start();
        self.out.push_str(&text[..text.len() - word.len()]);
        for mark in marks.drain(shared..) {
            self.out.push_str(&mark.opening());
            self.open.push(mark);
        }
        if code { self.out.push_str(&code_span(word)) } else { self.words(word) }
    }

    /// The spaces at the start of a line, such as the ones of a code that someone wrote in a paragraph. In the first
    /// line, four of them make a code of Markdown.
    fn move_right(&mut self, spaces: &str) {
        if !self.out.is_empty() {
            self.out.extend(spaces.chars().filter(|c| !matches!(c, '\n' | '\r')));
        }
    }

    fn close(&mut self, keep: usize) {
        while self.open.len() > keep {
            let Some(mark) = self.open.pop() else { return };
            let spaces = self.out.split_off(self.out.trim_end().len());
            self.out.push_str(&mark.closing());
            self.out.push_str(&spaces);
        }
    }

    /// Adds a plain text, with a `\` before each character that Markdown would read as a sign.
    fn words(&mut self, text: &str) {
        let in_link = self.open.iter().any(|mark| matches!(mark, Mark::Link(_)));
        let mut before = self.out.chars().last();
        for (at, letter) in text.char_indices() {
            let rest = &text[at + letter.len_utf8()..];
            let next = rest.chars().next();
            let starts = self.is_at_start();
            if starts && letter.is_whitespace() {
                self.move_right(letter.encode_utf8(&mut [0; 4]));
                continue;
            }
            let hidden = is_sign(letter, before, next, rest, in_link)
                || starts && opens_block(letter, rest)
                || matches!(letter, '.' | ')') && ends(rest) && self.is_after_a_number();
            if hidden {
                self.out.push('\\');
            }
            self.out.push(letter);
            before = Some(letter);
        }
    }

    /// `1. ` at the start of a line makes a list.
    fn is_after_a_number(&self) -> bool {
        let line = self.out.rsplit('\n').next().unwrap_or_default().trim_start();
        !line.is_empty() && line.chars().all(|c| c.is_ascii_digit())
    }
}

fn is_sign(letter: char, before: Option<char>, next: Option<char>, rest: &str, in_link: bool) -> bool {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
    match letter {
        '\\' => next.is_none_or(|c| c == '\n' || c.is_ascii_punctuation()),
        '*' => !(space(before) && space(next)),
        '`' => true,
        '_' => !(word(before) && word(next)) && !(space(before) && space(next)),
        // Two of them make a pair, so the last one alone needs nothing.
        '~' => rest.contains('~'),
        '<' => next.is_some_and(|c| c.is_ascii_alphabetic() || "/!?".contains(c)),
        '[' => in_link || rest.contains("]("),
        ']' => in_link,
        '&' => rest
            .split_once(';')
            .is_some_and(|(name, _)| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#')),
        _ => false,
    }
}

/// Nothing or a space follows.
fn ends(rest: &str) -> bool {
    rest.is_empty() || rest.starts_with(char::is_whitespace)
}

/// At the start of a line, this character makes a title, a quote, a list, a rule, or the address of a link that never
/// shows, such as `[WARN]: text`.
fn opens_block(letter: char, rest: &str) -> bool {
    match letter {
        '>' => true,
        '[' => rest.contains("]:"),
        '#' => ends(rest.trim_start_matches('#')),
        '-' | '+' | '*' | '=' => ends(rest) || rest.starts_with(letter),
        _ => false,
    }
}

/// A code can hold the sign that surrounds it. The fence is then longer.
pub fn code_span(text: &str) -> String {
    let fence = "`".repeat(longest_run(text) + 1);
    let space = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    format!("{fence}{space}{text}{space}{fence}")
}

/// The longest series of backticks.
pub fn longest_run(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

fn day(timestamp: &Value) -> String {
    let millis = timestamp.as_str().and_then(|t| t.parse::<i64>().ok()).or(timestamp.as_i64());
    let at = millis.and_then(|m| OffsetDateTime::from_unix_timestamp(m.div_euclid(1000)).ok());
    at.map(|at| at.date().to_string()).unwrap_or_default()
}

/// A link that Jira shows as a card.
pub fn card(node: &Value) -> String {
    let data = &node["attrs"]["data"];
    let url = Some(attr(node, "url")).filter(|url| !url.is_empty()).or(data["url"].as_str()).unwrap_or_default();
    match data["name"].as_str() {
        _ if url.is_empty() => nameless(node),
        _ if url.contains(char::is_whitespace) => url.into(),
        Some(name) => format!("[{}]({url})", name.replace(['[', ']'], "")),
        None => format!("<{url}>"),
    }
}

/// A file of the ticket has only a name here. An image of another site keeps its address too, and so does an image that
/// opens a page.
pub fn image(node: &Value) -> String {
    let (marks, _) = marks(node);
    let page = marks.iter().find_map(|mark| match mark {
        Mark::Link(url) => Some(format!(" to <{url}>")),
        _ => None,
    });
    drawing(node) + &page.unwrap_or_default()
}

fn drawing(node: &Value) -> String {
    let url = attr(node, "url");
    let is_address = (url.starts_with("https://") || url.starts_with("http://")) && !url.contains(['<', '>', '\n']);
    let path = url.split(['?', '#']).next().filter(|_| !url.starts_with("data:")).unwrap_or_default();
    let name = Some(attr(node, "alt")).filter(|alt| !alt.is_empty()).or(path.rsplit('/').next());
    let name = name.map(str::trim).filter(|name| !name.is_empty());
    if is_address {
        let name = name.map(|name| format!(": {}", name.replace(['[', ']', '\n'], ""))).unwrap_or_default();
        return format!("[image{name}{}", Mark::Link(url.into()).closing());
    }
    name.map_or_else(|| "[image]".into(), |name| format!("[image: {name}]"))
}

/// Says that something is there when a node has no text. The reader can then open the ticket.
pub fn nameless(node: &Value) -> String {
    let key = attr(node, "extensionKey");
    match kind(node) {
        "" => String::new(),
        // A column or a block that nobody filled.
        _ if key.is_empty() && node["content"].is_array() => String::new(),
        kind if key.is_empty() => format!("[{kind}: only in the tracker]"),
        kind => format!("[{kind} {key}: only in the tracker]"),
    }
}

/// The text that a node without children carries.
pub fn own_text(node: &Value) -> &str {
    let texts = [&node["text"], &node["attrs"]["text"], &node["attrs"]["title"]];
    texts.into_iter().filter_map(Value::as_str).find(|text| !text.is_empty()).unwrap_or_default()
}
