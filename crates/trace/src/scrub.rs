const LENGTH: usize = 400;
const SECRET_LENGTH: usize = 24;

/// Removes from an error text what belongs to the user: the home folder, addresses, mails and all that
/// looks like a key. The app sends the result to a Claude session, so the text must be safe to share.
pub fn scrub(text: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let text = if home.len() > 1 { text.replace(&home, "~") } else { text.to_string() };
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let cleaned = |word: &mut String, out: &mut String| {
        out.push_str(&clean(word));
        word.clear();
    };
    for c in text.chars() {
        if c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '(' | ')' | '<' | '>' | ',') {
            cleaned(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    cleaned(&mut word, &mut out);
    if out.len() > LENGTH {
        out.truncate(out.floor_char_boundary(LENGTH));
        out.push('…');
    }
    out
}

fn clean(word: &str) -> String {
    if let Some((scheme, _)) = word.split_once("://") {
        return format!("{scheme}://…");
    }
    if let Some((_, host)) = word.split_once('@')
        && host.contains('.')
    {
        return "<mail>".into();
    }
    let is_key = |part: &str| {
        part.len() >= SECRET_LENGTH
            && part.bytes().any(|b| b.is_ascii_digit())
            && part.bytes().any(|b| b.is_ascii_alphabetic())
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
    };
    if word.split(['=', ':', '/']).any(is_key) { "<key>".into() } else { word.into() }
}

#[cfg(test)]
mod tests {
    use super::scrub;

    #[test]
    fn an_error_keeps_its_sense() {
        let text = "No such file or directory (os error 2), crates/store/src/lib.rs:40";
        assert_eq!(scrub(text), text);
    }

    #[test]
    fn what_belongs_to_the_user_goes_away() {
        let key = "ab12".repeat(10);
        assert_eq!(scrub(&format!("token={key} refused")), "<key> refused");
        assert_eq!(scrub("GET https://forge.test/team/repo?x=1 failed"), "GET https://… failed");
        assert_eq!(scrub("no account for someone@mail.test"), "no account for <mail>");
        let home = std::env::var("HOME").unwrap();
        assert_eq!(scrub(&format!("cannot open \"{home}/code/a\"")), "cannot open \"~/code/a\"");
    }
}
