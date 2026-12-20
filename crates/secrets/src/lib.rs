//! Finds the personal data and the secrets of a text, and hides them.

#[cfg(test)]
mod testing;

use regex::{Captures, Regex};
use std::sync::LazyLock;

/// Each kind of data starts in its own group. The leftmost match wins, then the first group.
static SENSITIVE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?x)
        (?P<pem>-----BEGIN\ [A-Z0-9\ ]{0,40}PRIVATE\ KEY(?:\ BLOCK)?-----)
        |(?P<jwt>eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?)
        |(?P<url>://[^\s:/@"'<>]*:)(?P<url_secret>[^\s/@"'<>]+)@
        |(?P<scheme>(?i-u:\b(?:bearer|basic))[\ \t]+)(?P<scheme_secret>[A-Za-z0-9._~+/=-]{12,})
        |(?P<hook>hooks\.slack\.com/(?:services|workflows|triggers)/)(?P<hook_secret>[A-Za-z0-9/_-]+)
        |(?P<token>(?-u:\b)(?:
            (?:sk|pk|rk)[-_][A-Za-z0-9_-]{16,}
            |gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{16,}
            |xox[a-z]-[A-Za-z0-9-]{10,}|xapp-[A-Za-z0-9-]{10,}
            |(?:AKIA|ASIA)[A-Z0-9]{16}|AIza[A-Za-z0-9_-]{30,}|ya29\.[A-Za-z0-9_-]{20,}
            |npm_[A-Za-z0-9]{30,}|shp(?:at|ca|pa|ss)_[a-fA-F0-9]{32}|hf_[A-Za-z0-9]{20,}|dop_v1_[a-f0-9]{64}
            |SG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}
        ))
        |(?P<key>(?i-u:
            (?P<header>authorization|cookie)
            |(?P<strong>passwords?|passwd|passphrase|pwd|secrets?|credentials?)
            |tokens?|api[_-]?keys?|access[_-]?keys?|private[_-]?keys?|signing[_-]?keys?|encryption[_-]?keys?|session[_-]?id|signature|client[_-]?id
        )(?P<rest>[A-Za-z0-9_-]{0,24}))(?P<mark>\\?["']?(?:
            [\ \t]*(?:=>|:=|[:=])
            # A variable of a container: `name: DB_PASSWORD`, then `value: ...`.
            |,?\s{0,60}\\?["']?value\\?["']?[\ \t]*:
        )[\ \t]*)
        |(?P<email>[A-Za-z0-9._%+-]{1,64}(?:@|%40)(?P<domain>(?:[A-Za-z0-9-]{1,63}\.){1,6}[A-Za-z]{2,24}))
        |(?P<phone>\+[1-9][0-9\ .()-]{7,20}[0-9]|00[1-9][0-9\ .-]{8,16}[0-9]|0[1-9](?:[\ .-]?[0-9]{2}){4}
            |\([2-9][0-9]{2}\)\ ?[0-9]{3}-[0-9]{4}|[2-9][0-9]{2}-[0-9]{3}-[0-9]{4})
        |(?P<card>[2-6][0-9]{3}(?:[0-9]{10,15}|(?:\ [0-9]{4}){3}|(?:-[0-9]{4}){3}|[\ -][0-9]{6}[\ -][0-9]{5}))
        "#,
    )
    .expect("a valid expression")
});
/// What [`mask`] writes in the place of a hidden part.
const LABELS: [&str; 5] = ["[email]", "[phone]", "[card]", "[token]", "[secret]"];
const MAX_SECRET: usize = 4 << 10;
const MAX_KEY: usize = 16 << 10;
/// The bytes that tell if a value is random.
const JUDGED: usize = 256;

/// Replaces the sensitive parts with `[email]`, `[phone]`, `[card]`, `[token]` and `[secret]`. Gives the number of parts.
///
/// A second call changes nothing. The hashes of commits, the names of pods, the UUIDs and the dates stay.
#[tracing::instrument(skip_all, fields(bytes = text.len()))]
pub fn mask(text: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = SENSITIVE.captures_at(text, from) {
        let whole = found.get_match();
        // A part that is already hidden separates two numbers like a space does.
        let before =
            if count > 0 && whole.start() == copied { None } else { text[..whole.start()].bytes().next_back() };
        match hide(text, &found, before) {
            Some((start, end, label)) => {
                out.push_str(&text[copied..start]);
                out.push_str(label);
                count += 1;
                copied = end;
                from = end;
            }
            None => from = after(text, &found),
        }
    }
    out.push_str(&text[copied..]);
    (out, count)
}

/// Where the search starts again after a text that is not sensitive.
fn after(text: &str, found: &Captures) -> usize {
    let whole = found.get_match();
    if let Some(inner) = found.name("domain").or(found.name("scheme_secret")) {
        return inner.start();
    }
    if found.name("key").is_some() {
        return whole.end();
    }
    // The rest of the word can hold another kind of data, but its digits are not the start of a new number. A long word
    // is read one time only.
    let digits = whole.as_str().bytes().take_while(u8::is_ascii_digit).count();
    let next = (whole.start() + digits.max(1)).max(whole.end().saturating_sub(64));
    text.ceil_char_boundary(next)
}

/// A key without its last line is hidden up to the next empty line.
fn end_of_key(text: &str, start: usize) -> usize {
    let tail = &text[start..text.floor_char_boundary(start + MAX_KEY)];
    let last_line = tail.find("-----END ").map(|at| at + tail[at..].find('\n').unwrap_or(tail.len() - at));
    start + last_line.or_else(|| tail.find("\n\n")).unwrap_or(tail.len())
}

/// The place to hide and its label.
fn hide(text: &str, found: &Captures, before: Option<u8>) -> Option<(usize, usize, &'static str)> {
    let place = |name: &str| found.name(name).map(|part| (part.start(), part.end()));
    let whole = |label| Some((found.get_match().start(), found.get_match().end(), label));
    let next = text.as_bytes().get(found.get_match().end()).copied();
    if let Some((start, end)) = place("pem") {
        return Some((start, end_of_key(text, end), "[secret]"));
    }
    if found.name("jwt").is_some() {
        return whole("[token]");
    }
    if let Some((start, end)) = place("url_secret") {
        return Some((start, end, "[secret]"));
    }
    if let Some((start, end)) = place("scheme_secret") {
        return is_random(&text[start..end], 12).then_some((start, end, "[token]"));
    }
    if let Some((start, end)) = place("hook_secret") {
        return Some((start, end, "[secret]"));
    }
    if let Some(token) = found.name("token") {
        return is_random(token.as_str(), 16).then(|| whole("[token]")).flatten();
    }
    if let Some(mark) = found.name("mark") {
        return value(text, found, mark.end());
    }
    if let Some(email) = found.name("email") {
        let domain = found.name("domain").map_or("", |part| part.as_str());
        return is_email(email.as_str(), domain, next).then(|| whole("[email]")).flatten();
    }
    if let Some((start, end)) = place("phone").filter(|(start, _)| text[*start..].starts_with(['+', '0'])) {
        let end = start + phone_length(&text[start..end], &text[end..])?;
        return (!glued(before)).then_some((start, end, "[phone]"));
    }
    if glued(before) || follows(next) {
        return None;
    }
    if found.name("phone").is_some() {
        return whole("[phone]");
    }
    let card = found.name("card")?;
    is_card(card.as_str()).then(|| whole("[card]")).flatten()
}

/// The number is a part of a longer name, such as the name of a pod.
fn glued(before: Option<u8>) -> bool {
    before.is_some_and(|b| b.is_ascii_alphanumeric() || b"_-+/.%#".contains(&b))
}

fn follows(next: Option<u8>) -> bool {
    next.is_some_and(|b| b.is_ascii_alphanumeric() || b"_-/%".contains(&b))
}

/// The value after `password=`, `"token": ` and similar names.
fn value(text: &str, found: &Captures, start: usize) -> Option<(usize, usize, &'static str)> {
    // `secretName`, `tokenCount` and `passwordResetUrl` name another thing.
    let rest = found.name("rest").map_or("", |part| part.as_str()).to_lowercase();
    let other = [
        "name", "ref", "count", "type", "path", "file", "url", "expir", "ttl", "length", "limit", "policy", "usage",
        "version", "age", "reset",
    ];
    if other.iter().any(|word| rest.contains(word)) {
        return None;
    }
    let tail = &text[start..text.floor_char_boundary(start + MAX_SECRET)];
    let open = tail.trim_start_matches('\\').chars().next().filter(|c| ['"', '\''].contains(c));
    let skip = open.map_or(0, |quote| tail.find(quote).unwrap_or(0) + 1);
    let is_header = found.name("header").is_some();
    let ends = |c: char| match open {
        Some(quote) => c == quote || c == '\\' || c == '\n',
        None if is_header => "\n\"'\\".contains(c),
        None => c.is_whitespace() || "\"'\\,;&|<>{}[]()".contains(c),
    };
    let (start, tail) = (start + skip, &tail[skip..]);
    let up_to_end = |text: &str| text[..text.find(ends).unwrap_or(text.len())].trim_end().len();
    let strong = found.name("strong").is_some() || is_header;
    // The end of the value can be far. A key that comes many times reads only the start of each value.
    let head = &tail[..tail.floor_char_boundary(JUDGED)];
    let judged = &head[..up_to_end(head)];
    // A value with a hidden part is one that an earlier call kept, and the letters of the label must not change that.
    if !strong && (LABELS.iter().any(|label| judged.contains(label)) || !is_random(judged, 12)) {
        return None;
    }
    let value = &tail[..up_to_end(tail)];
    let hidden = !is_placeholder(value) && (!strong || value.len() > 1);
    hidden.then_some((start, start + value.len(), "[secret]"))
}

fn is_placeholder(value: &str) -> bool {
    let word = value.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let known = [
        "",
        "null",
        "none",
        "nil",
        "true",
        "false",
        "undefined",
        "empty",
        "redacted",
        "yes",
        "no",
        "required",
        "missing",
        "invalid",
    ];
    known.contains(&word.as_str()) || value.starts_with(['[', '$', '<', '{', '*', '%'])
}

/// The text mixes letters and digits, so it is not a word, and it is not only a number.
fn is_random(text: &str, least: usize) -> bool {
    let text = &text[..text.floor_char_boundary(JUDGED)];
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    let letters = text.bytes().filter(u8::is_ascii_alphabetic).count();
    let both_cases = text.bytes().any(|b| b.is_ascii_lowercase()) && text.bytes().any(|b| b.is_ascii_uppercase());
    let long_word = text.len() >= 24 && both_cases && !text.contains(['-', '_', '.', '/', ' ']);
    text.len() >= least && ((digits >= 2 && letters >= 2) || long_word)
}

fn is_email(email: &str, domain: &str, next: Option<u8>) -> bool {
    let user = email.split(['@', '%']).next().unwrap_or_default();
    let end = domain.rsplit('.').next().unwrap_or_default().to_lowercase();
    let not_a_country = [
        "service", "socket", "timer", "target", "mount", "slice", "scope", "png", "jpg", "jpeg", "gif", "svg", "webp",
        "js", "ts", "tsx", "jsx", "css", "json", "yaml", "yml", "tgz", "gz", "zip", "lock", "md", "txt", "py", "go",
        "rb", "log",
    ];
    // `git@host:team/repo` is an address of Git.
    let git = ["git", "gitea", "hg"].contains(&user.to_lowercase().as_str());
    !git && !user.is_empty() && !not_a_country.contains(&end.as_str()) && next != Some(b'@')
}

/// The length of the phone number at the start of `text`. The digits of another number can follow it.
fn phone_length(text: &str, after: &str) -> Option<usize> {
    let next = |end: usize| text.as_bytes().get(end).or(after.as_bytes().first()).copied();
    let ends = (1..=text.len()).rev().filter(|end| {
        let last = text.as_bytes()[end - 1].is_ascii_digit();
        last && !next(*end).is_some_and(|b| b.is_ascii_digit()) && !follows(next(*end))
    });
    ends.into_iter().find(|end| is_phone(&text[..*end]))
}

fn is_phone(text: &str) -> bool {
    let groups: Vec<&str> = text.split(|c: char| !c.is_ascii_digit()).filter(|group| !group.is_empty()).collect();
    let digits: String = groups.concat();
    let Some(number) = text.strip_prefix('+').map(|_| digits.as_str()).or(digits.strip_prefix("00")) else {
        // Five pairs with the same mark between them.
        let even = groups.len() == 5 && marks(text).windows(2).all(|pair| pair[0] == pair[1]);
        return digits.len() == 10 && (groups.len() == 1 || even);
    };
    let is_date = |part: &[&str]| {
        part[0].len() == 4 && part[0].starts_with(['1', '2']) && part[1].len() == 2 && part[2].len() == 2
    };
    let dated = text.contains('-') && groups.windows(3).any(is_date);
    let lengths = match number {
        number if number.starts_with("33") => 11..=12,
        number if number.starts_with('1') => 11..=11,
        // A short number after a plus sign is more often a size.
        _ if groups.len() == 1 || !text.starts_with('+') => 10..=15,
        _ => 9..=15,
    };
    // A complete number in one group ends there.
    let complete = groups.len() > 1 && groups[0].len() >= 10;
    let single = groups.iter().skip(1).filter(|group| group.len() == 1).count();
    let runs = ["  ", "--", ".."].iter().any(|run| text.contains(run));
    lengths.contains(&number.len()) && !dated && !complete && groups.len() <= 7 && single <= 2 && !runs
}

fn marks(text: &str) -> Vec<char> {
    text.chars().filter(|c| !c.is_ascii_digit()).collect()
}

fn is_card(text: &str) -> bool {
    let digits: Vec<u32> = text.chars().filter_map(|c| c.to_digit(10)).collect();
    let number = |count: usize| digits.iter().take(count).fold(0, |all, digit| all * 10 + digit);
    let issuer = match digits.len() {
        14 => number(2) == 36 || number(2) == 38 || (300..=305).contains(&number(3)),
        15 => number(2) == 34 || number(2) == 37,
        16 => {
            number(1) == 4
                || (51..=55).contains(&number(2))
                || (2221..=2720).contains(&number(4))
                || [35, 60, 62, 65].contains(&number(2))
        }
        19 => number(1) == 4 || number(2) == 62,
        _ => false,
    };
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(at, digit)| if at % 2 == 1 { digit * 2 / 10 + digit * 2 % 10 } else { *digit })
        .sum();
    issuer && sum.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::cpu_time;

    fn masked(text: &str) -> String {
        mask(text).0
    }

    #[test]
    fn personal_data() {
        for (text, expected) in [
            ("user ada@shop.test paid", "user [email] paid"),
            ("to=a.b+c@mail.shop.co.uk,", "to=[email],"),
            ("<a@b.test>, c@d.test", "<[email]>, [email]"),
            ("?mail=a%40b.test&x=1", "?mail=[email]&x=1"),
            ("call 06 12 34 56 78 now", "call [phone] now"),
            ("0612345678", "[phone]"),
            ("06.12.34.56.78", "[phone]"),
            ("tel:+33 6 12 34 56 78", "tel:[phone]"),
            ("+33612345678, +33 (0)6 12 34 56 78", "[phone], [phone]"),
            ("+1 415-555-0134 or (415) 555-0134 or 415-555-0134", "[phone] or [phone] or [phone]"),
            ("+44 20 7946 0958", "[phone]"),
            ("+33612345678+33612345678", "[phone][phone]"),
            ("+33612345678 0612345678 12", "[phone] [phone] 12"),
            ("+33 6 12 34 56 78 14:02", "[phone] 14:02"),
            ("0033612345678", "[phone]"),
            ("card 4111 1111 1111 1111.", "card [card]."),
            ("4111111111111111 378282246310005 5555-5555-5555-4444", "[card] [card] [card]"),
        ] {
            assert_eq!(masked(text), expected, "{text}");
        }
    }

    #[test]
    fn tokens_and_secrets() {
        let random = "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3zA5bC7d";
        let (cloud, line) = ("1234567890ABCDEF", "PRIVATE KEY-----");
        for (text, expected) in [
            (format!("Bearer {random}"), "Bearer [token]"),
            (format!("Authorization: Bearer {random}"), "Authorization: [secret]"),
            (format!("-H 'authorization: Basic {random}' -v"), "-H 'authorization: [secret]' -v"),
            (format!("Set-Cookie: sid={random}; Path=/"), "Set-Cookie: [secret]"),
            (format!("jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.{random} end"), "jwt [token] end"),
            (format!("ghp_{random}"), "[token]"),
            (format!("sk-ant-api03-{random}"), "[token]"),
            (format!("key AKIA{cloud}"), "key [token]"),
            (format!("xoxb-123456789012-{random}"), "[token]"),
            (format!("api_key={random}&x=1"), "api_key=[secret]&x=1"),
            (format!("\"accessToken\": \"{random}\","), "\"accessToken\": \"[secret]\","),
            ("postgres://shop:hunter2@db:5432/shop".into(), "postgres://shop:[secret]@db:5432/shop"),
            ("DB_PASSWORD=hunter2 x".into(), "DB_PASSWORD=[secret] x"),
            ("password: \"my long pass\"".into(), "password: \"[secret]\""),
            (r#"{\"password\":\"hunter2\",\"a\":1}"#.into(), r#"{\"password\":\"[secret]\",\"a\":1}"#),
            (
                "- name: DB_PASSWORD\n          value: hunter2\n".into(),
                "- name: DB_PASSWORD\n          value: [secret]\n",
            ),
            (r#"{"name":"DB_PASSWORD","value":"hunter2"}"#.into(), r#"{"name":"DB_PASSWORD","value":"[secret]"}"#),
            ("client_secret => 'abc'".into(), "client_secret => '[secret]'"),
            (format!("-----BEGIN {line}\nMIIabc\n\nb"), "[secret]\n\nb"),
            (format!("a\n-----BEGIN RSA {line}\nProc-Type: 4\nMIIabc\ndef\n-----END RSA {line}\nb"), "a\n[secret]\nb"),
            ("https://hooks.slack.com/services/T0/B0/abc".into(), "https://hooks.slack.com/services/[secret]"),
        ] {
            assert_eq!(masked(&text), expected, "{text}");
        }
    }

    #[test]
    fn what_a_diagnosis_needs_stays() {
        for text in [
            "commit 2be0908c1a9d4f7b3e5a6c8d0f1e2a3b4c5d6e7f",
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "web-7d4b9c6f5-x2x9z 1/1 Running 0 5h",
            "b1946ac9-2493-4d2a-9f12-0123456789ab 4111-1111-1111-1111-1111",
            "2026-12-17T14:02:31.123456Z [2026-12-17 14:02:31 +0100] 17/12/2026",
            "1797517351123 1797517351 took 1234567890123 ns, +12345678 bytes",
            "10.42.0.17:8080 192.168.100.200 ::1 fe80::1",
            "order 4111111111111112 total 1234567812345678",
            "id=0712345678901 ref-0612345678 v0612345678",
            "git@git.shop.test:team/shop.git",
            "docker.service getty@tty1.service icon@2x.png",
            "react@18.2.0 @scope/pkg@1.2.3",
            "secretName: db-credentials",
            "- name: DB_PASSWORD\n  valueFrom:\n    secretKeyRef:",
            "secretKeyRef: { name: db }",
            "password: null, token: \"\", secret=[secret], password=$PASSWORD",
            "max_tokens=4096 token_count: 123456789012 tokenType: bearer",
            "token expired, invalid token: expired_signature",
            "basic authentication failed for the token service",
            "bearer something-without-digits-here",
            "http://host.test:8080/a@b http://host.test/a:b",
            "0123456789012345 00000000000000 +00:00 -05:00",
            "@@ -12,3 +1234,5 @@ +100 200",
            "00200 000000, 001 2026-12-17, 0100 2026-12-17 and +1000 2026-12-17",
            "é ü 日本 : = @ +",
        ] {
            assert_eq!(mask(text), (text.to_string(), 0), "{text}");
        }
    }

    #[test]
    fn five_megabytes_in_a_short_time() {
        let line = "2026-12-17T14:02:31Z web-7d4b9c6f5-x2x9z ERROR order 12345 ada@shop.test token=abc 10.0.0.1 password=hunter2 é\n";
        let hard = "a@".repeat(40) + &"0".repeat(200) + &"eyJ".repeat(60) + &"password".repeat(20) + "\n";
        let text: String = [line, &hard].into_iter().cycle().take(5_000_000 * 2 / (line.len() + hard.len())).collect();
        let ((_, count), time) = cpu_time(|| mask(&text));
        assert!(count > 10_000);
        assert!(time.as_secs() < 5, "{time:?}");
        eprintln!("{} bytes in {time:?}", text.len());
    }

    #[test]
    fn one_long_word_is_not_slow() {
        for part in [
            "a",
            "0",
            "+1",
            "a.",
            "eyJ",
            "a@b",
            "://a:",
            &format!("-----BEGIN {}", "PRIVATE KEY-----"),
            "token=",
            "sk-",
            "bearer aaaaaaaaaaaa",
            "password:\"",
            "4111 ",
        ] {
            let text = part.repeat(100_000 / part.len());
            let (_, time) = cpu_time(|| mask(&text));
            assert!(time.as_secs() < 3, "{part:?} {time:?}");
        }
    }

    #[test]
    fn a_value_with_a_hidden_part_stays() {
        let once = masked("token=\" a00=+33612345678");
        assert_eq!(once, "token=\" a00=[phone]");
        assert_eq!(masked(&once), once);
        assert_eq!(
            masked("password=\"a00 [phone]\""),
            "password=\"[secret]\"",
            "a password is hidden whatever it holds"
        );
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig { cases: 2_000, failure_persistence: None, ..Default::default() })]

        #[test]
        fn a_second_call_changes_nothing(parts in proptest::collection::vec("( |\n|\"|=|:|,|-|@|password|token|Bearer |Authorization: |ada@shop.test|\\+33612345678|0612345678|4111111111111111|aB3dE5fG7hJ9kL1mN3pQ5rS7|://a:b@|\\[|é|[a-z0-9]{1,8})", 0..14)) {
            let once = masked(&parts.concat());
            proptest::prop_assert_eq!(mask(&once).0, once.clone(), "{}", parts.concat());
        }

        #[test]
        fn no_secret_stays(
            user in "[a-z]{3,8}", secret in "[A-Za-z]{6}[0-9]{4}[A-Za-z]{6}",
            frame in "(password=@|\"password\": \"@\"|token: @|Authorization: Bearer @|https://u:@@h.test/|API_KEY='@'|Bearer @)",
            around in "[ ,;\n]",
        ) {
            let place = frame.find('@').unwrap();
            let text = format!("{user}{around}{}{secret}{}{around}{user}", &frame[..place], &frame[place + 1..]);
            let (out, count) = mask(&text);
            proptest::prop_assert!(!out.contains(&secret) && count == 1, "{} -> {}", text, out);
        }

        #[test]
        fn a_text_without_sensitive_data_stays(words in proptest::collection::vec("([a-z]{1,9}|[1-9][0-9]{0,5}|[0-9a-f]{40}|[a-z]{3}-[0-9a-f]{9}-[a-z0-9]{5}|20[0-9]{2}-[0-9]{2}-[0-9]{2})", 0..20)) {
            let text = words.join(" ");
            proptest::prop_assert_eq!(mask(&text).0, text);
        }

        #[test]
        fn any_text_is_safe(text in ".{0,200}") {
            mask(&text);
        }
    }
}
