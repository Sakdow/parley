use serde_json::Value;

/// Reads JSON with comments and commas at the end of lists, as `tsconfig.json` allows.
pub fn parse(text: &str) -> Option<Value> {
    serde_json::from_str(text).or_else(|_| serde_json::from_str(&strip(text))).ok()
}

fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(letter) = rest.next() {
        match (letter, rest.peek()) {
            ('"', _) => {
                out.push('"');
                while let Some(inside) = rest.next() {
                    out.push(inside);
                    match inside {
                        '\\' => out.extend(rest.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            ('/', Some('/')) => while rest.next_if(|next| *next != '\n').is_some() {},
            ('/', Some('*')) => {
                rest.next();
                let mut last = ' ';
                for next in rest.by_ref() {
                    if last == '*' && next == '/' {
                        break;
                    }
                    last = next;
                }
            }
            ('}' | ']', _) => {
                let kept = out.trim_end();
                if kept.ends_with(',') {
                    out.truncate(kept.len() - 1);
                }
                out.push(letter);
            }
            _ => out.push(letter),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_comments_and_final_commas() {
        let text = "// first\n{\n  /* many\n lines */ \"a\": \"http://x/*y*/\", // end\n  \"b\": [1, 2,],\n}\n";
        assert_eq!(parse(text), Some(json!({ "a": "http://x/*y*/", "b": [1, 2] })));
    }

    #[test]
    fn keeps_escaped_quotes() {
        assert_eq!(parse(r#"{"a": "\" // no",}"#), Some(json!({ "a": "\" // no" })));
    }

    #[test]
    fn a_broken_file_gives_nothing() {
        assert_eq!(parse("{ a: 1"), None);
        assert_eq!(parse(""), None);
    }
}
