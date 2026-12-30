use crate::{TrackerError, tracker::Result};
use reqwest::Url;

/// A ticket that a text names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketAt {
    /// The address of the tracker, without a slash at the end. `None` for a key alone.
    pub base: Option<String>,
    pub key: String,
}

impl TicketAt {
    /// A key alone belongs to each tracker.
    pub fn is_on(&self, base: &str) -> bool {
        let same = |own: &String| parse_base(base).is_ok_and(|url| trimmed(&url).eq_ignore_ascii_case(own));
        self.base.as_ref().is_none_or(same)
    }
}

/// The words that start the pages of Jira. A folder before them belongs to the address.
const PAGES: [&str; 5] = ["browse", "issues", "jira", "projects", "secure"];

/// Reads the link that the user pasted, whatever the page it opens, or a key such as `SHOP-12`. A key alone needs its
/// capital letters, because `utf-8` is not a ticket.
pub fn parse_link(text: &str) -> Option<TicketAt> {
    let text = text.trim().trim_matches(['<', '>', '"', '(', ')', '[', ']', '.', ',', ':']);
    if is_key(text) {
        return Some(TicketAt { base: None, key: text.into() });
    }
    let url = parse_base(text).ok()?;
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let page = parts.iter().position(|p| PAGES.contains(p))?;
    let chosen = url.query_pairs().find(|(name, _)| name == "selectedIssue").map(|(_, key)| key.to_uppercase());
    let named = parts.iter().zip(parts.iter().skip(1)).find(|(page, _)| matches!(**page, "browse" | "issues"));
    let named = named.map(|(_, key)| key.to_uppercase());
    let key = chosen.or(named).filter(|key| is_key(key))?;
    let folder: String = parts.iter().take(page).map(|p| format!("/{p}")).collect();
    Some(TicketAt { base: Some(format!("{}{folder}", url.origin().ascii_serialization())), key })
}

/// The tickets that a text names with their link or their key, in order. A ticket with its key and its link comes two
/// times, because the link can be the one of another tracker. A key can be a part of a word, as in the branch
/// `fix/SHOP-12-total`, so the caller keeps only the projects that it knows.
pub fn named_in(text: &str) -> Vec<TicketAt> {
    let mut found: Vec<TicketAt> = Vec::new();
    let mut add = |at: TicketAt| {
        if !found.contains(&at) {
            found.push(at);
        }
    };
    let is_edge = |c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '"' | '`' | '|');
    for word in text.split(is_edge).filter(|word| !word.is_empty()) {
        if word.contains("://") {
            parse_link(word).into_iter().for_each(&mut add);
            continue;
        }
        for part in word.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            let pieces: Vec<&str> = part.split('-').collect();
            for pair in pieces.windows(2) {
                let [project, number] = pair else { continue };
                let number = number.split('_').next().unwrap_or_default();
                let key = format!("{project}-{number}");
                if is_key(&key) {
                    add(TicketAt { base: None, key });
                }
            }
        }
    }
    found
}

fn is_key(text: &str) -> bool {
    let Some((project, number)) = text.split_once('-') else { return false };
    let letter = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_';
    project.len() > 1
        && project.starts_with(|c: char| c.is_ascii_uppercase())
        && project.chars().all(letter)
        && !number.is_empty()
        && !number.starts_with('0')
        && number.chars().all(|c| c.is_ascii_digit())
}

pub fn parse_base(text: &str) -> Result<Url> {
    let wrong = || TrackerError::Invalid("The address of the tracker must start with https:// or http://.".into());
    let url = Url::parse(text.trim()).map_err(|_| wrong())?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url).ok_or_else(wrong)
}

pub fn trimmed(url: &Url) -> String {
    format!("{}{}", url.origin().ascii_serialization(), url.path().trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_names_its_tickets_one_time_each() {
        let keys = |text: &str| -> Vec<String> { named_in(text).into_iter().map(|at| at.key).collect() };
        assert_eq!(keys("fix(SHOP-12): the total, see SHOP-12 and OPS-7."), ["SHOP-12", "OPS-7"]);
        assert_eq!(keys("fix/SHOP-12-correct-total"), ["SHOP-12"]);
        assert_eq!(
            keys("SHOP-12_total [SHOP-13](https://tracker.test/browse/SHOP-14)"),
            ["SHOP-12", "SHOP-13", "SHOP-14"]
        );
        let none = keys("utf-8, a-1, SHOP-0, SHOP-, XSHOP12, https://forge.test/pulls/SHOP-3");
        assert!(none.is_empty(), "{none:?}");
        let both = named_in("SHOP-12 https://tracker.test/browse/SHOP-12 SHOP-12");
        let bases: Vec<Option<&str>> = both.iter().map(|at| at.base.as_deref()).collect();
        assert_eq!(bases, [None, Some("https://tracker.test")]);
    }

    #[test]
    fn each_page_of_a_ticket_gives_the_tracker_and_the_key() {
        for text in [
            "https://tracker.test/browse/SHOP-12",
            "  <https://tracker.test/browse/SHOP-12?focusedCommentId=100>  ",
            "https://TRACKER.test:443/browse/shop-12#comments",
            "https://tracker.test/browse/SHOP-12.",
            "https://tracker.test/jira/software/projects/SHOP/boards/1?selectedIssue=SHOP-12",
            "https://tracker.test/jira/software/c/projects/SHOP/boards/1/backlog?view=detail&selectedIssue=SHOP-12",
            "https://tracker.test/jira/software/c/projects/SHOP/issues/SHOP-12?jql=order",
            "https://tracker.test/browse/SHOP-1?selectedIssue=SHOP-12",
        ] {
            let expected = TicketAt { base: Some("https://tracker.test".into()), key: "SHOP-12".into() };
            assert_eq!(parse_link(text), Some(expected), "{text}");
        }
    }

    #[test]
    fn a_tracker_can_live_in_a_folder_and_on_a_port() {
        let at = parse_link("http://host.test:8080/tools/browse/OPS_2-7").unwrap();
        assert_eq!((at.base.as_deref(), at.key.as_str()), (Some("http://host.test:8080/tools"), "OPS_2-7"));
        assert!(at.is_on("http://Host.test:8080/tools/"));
        assert!(!at.is_on("http://host.test:8080"));
        assert!(!at.is_on("not an address"));
    }

    #[test]
    fn a_key_alone_is_a_ticket_of_each_tracker() {
        let at = parse_link(" (SHOP-12), ").unwrap();
        assert_eq!((at.base.as_deref(), at.key.as_str()), (None, "SHOP-12"));
        assert!(at.is_on("https://tracker.test"));
    }

    #[test]
    fn other_texts_are_not_tickets() {
        for text in [
            "",
            "utf-8",
            "shop-12",
            "SHOP-",
            "SHOP-012",
            "SHOP-12-3",
            "S-1",
            "2FA-1",
            "SHOP 12",
            "https://tracker.test",
            "https://tracker.test/browse/SHOP",
            "https://tracker.test/jira/software/projects/SHOP/boards/1",
            "https://forge.test/team/app/pulls/12",
            "file:///browse/SHOP-12",
        ] {
            assert_eq!(parse_link(text), None, "{text}");
        }
    }
}
