//! Splits a Markdown text in prose and code.

/// The text with each code span, each code block and each HTML comment replaced by spaces. Lines keep their numbers.
pub(crate) fn prose(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fence: Option<&str> = None;
    let mut comment = false;
    for line in text.split_inclusive('\n') {
        let mark = fence_of(line);
        match (fence, mark) {
            (Some(open), Some(close)) if close.starts_with(open) => fence = None,
            (None, Some(open)) => fence = Some(open),
            (None, None) => {
                inline(line, &mut comment, &mut out);
                continue;
            }
            _ => {}
        }
        blank(line, &mut out);
    }
    out
}

/// The ``` or ~~~ at the start of a line.
pub(crate) fn fence_of(line: &str) -> Option<&str> {
    let line = line.trim_start();
    ["`", "~"].iter().find_map(|c| {
        let length = line.len() - line.trim_start_matches(c).len();
        (length >= 3).then(|| &line[..length])
    })
}

/// The code spans of a line.
pub(crate) fn spans(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(from) = rest.find('`') {
        let ticks = rest[from..].len() - rest[from..].trim_start_matches('`').len();
        let body = &rest[from + ticks..];
        let Some(to) = closing(body, ticks) else {
            rest = body;
            continue;
        };
        out.push(body[..to].trim());
        rest = &body[to + ticks..];
    }
    out
}

fn closing(body: &str, ticks: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(next) = body[at..].find('`') {
        let start = at + next;
        let run = body[start..].len() - body[start..].trim_start_matches('`').len();
        if run == ticks {
            return Some(start);
        }
        at = start + run;
    }
    None
}

fn inline(line: &str, comment: &mut bool, out: &mut String) {
    let mut rest = line;
    while !rest.is_empty() {
        if *comment {
            let end = rest.find("-->").map(|at| at + 3);
            blank(&rest[..end.unwrap_or(rest.len())], out);
            rest = &rest[end.unwrap_or(rest.len())..];
            *comment = end.is_none();
            continue;
        }
        let next = rest.find(['`', '<']).unwrap_or(rest.len());
        out.push_str(&rest[..next]);
        rest = &rest[next..];
        if rest.starts_with("<!--") {
            *comment = true;
        } else if rest.starts_with('`') {
            let ticks = rest.len() - rest.trim_start_matches('`').len();
            let end = closing(&rest[ticks..], ticks).map_or(ticks, |at| at + 2 * ticks);
            blank(&rest[..end], out);
            rest = &rest[end..];
        } else if let Some(c) = rest.chars().next() {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
}

fn blank(text: &str, out: &mut String) {
    out.extend(text.chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_becomes_spaces_and_lines_stay() {
        let text = "a `b` c\n```sh\nd\n```\ne <!-- f\ng --> h\n~~~~\n~~~\ni\n~~~~\nj";
        let out = prose(text);
        assert_eq!(out.lines().count(), text.lines().count());
        assert_eq!(out.split_whitespace().collect::<Vec<_>>(), ["a", "c", "e", "h", "j"]);
    }

    #[test]
    fn spans_with_many_ticks_and_lost_ticks() {
        assert_eq!(spans("use `a b` and ``c`d`` then `e"), ["a b", "c`d"]);
        assert_eq!(spans("no code"), Vec::<&str>::new());
        assert_eq!(prose("a ` b").trim_end(), "a   b");
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_safe(text in "[`~<>!a \n-]{0,60}") {
            let out = prose(&text);
            proptest::prop_assert_eq!(out.lines().count(), text.lines().count());
            for line in text.lines() { spans(line); }
        }
    }
}
