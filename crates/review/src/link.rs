use crate::{ForgeError, PullAt};
use reqwest::Url;

/// A link to a pull request, split into its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullLink {
    /// The address of the forge, without a slash at the end.
    pub base: String,
    pub at: PullAt,
}

impl PullLink {
    pub fn is_on(&self, base: &str) -> bool {
        parse_base(base).is_ok_and(|url| trimmed(&url).eq_ignore_ascii_case(&self.base))
    }
}

/// Reads the link that the user pasted, whatever the tab of the pull request it points to.
pub fn parse_link(text: &str) -> Result<PullLink, ForgeError> {
    let wrong = || ForgeError::Invalid("This is not a link to a pull request. Copy it from the forge.".into());
    let text = text.trim().trim_matches(['<', '>', '"', '(', ')']).trim_end_matches(['.', ',', ':']);
    let url = parse_base(text).map_err(|_| wrong())?;
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let word = parts.iter().rposition(|p| matches!(*p, "pulls" | "pull")).filter(|i| *i >= 2).ok_or_else(wrong)?;
    let number = parts.get(word + 1).and_then(|n| n.parse().ok()).filter(|n| *n > 0).ok_or_else(wrong)?;
    let folder: String = parts[..word - 2].iter().map(|p| format!("/{p}")).collect();
    let base = format!("{}{folder}", url.origin().ascii_serialization());
    Ok(PullLink { base, at: PullAt::new(format!("{}/{}", parts[word - 2], parts[word - 1]), number) })
}

pub fn parse_base(text: &str) -> Result<Url, ForgeError> {
    let wrong = || ForgeError::Invalid("The address of the forge must start with https:// or http://.".into());
    let url = Url::parse(text.trim()).map_err(|_| wrong())?;
    (matches!(url.scheme(), "http" | "https") && url.has_host()).then_some(url).ok_or_else(wrong)
}

pub fn trimmed(url: &Url) -> String {
    format!("{}{}", url.origin().ascii_serialization(), url.path().trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> (String, String, u32) {
        let link = parse_link(text).unwrap();
        (link.base, link.at.slug, link.at.number)
    }

    #[test]
    fn a_link_gives_the_forge_the_repository_and_the_number() {
        let expected = ("https://forge.test".to_string(), "team/app".to_string(), 7);
        for text in [
            "https://forge.test/team/app/pulls/7",
            "  <https://forge.test/team/app/pulls/7/files>  ",
            "https://forge.test/team/app/pulls/7/commits/abcdef#diff-1",
            "https://forge.test/team/app/pulls/7#issuecomment-12",
            "https://FORGE.test:443/team/app/pulls/7?style=split",
            "https://forge.test/team/app/pulls/7.",
            "https://forge.test/team/app/pull/7",
        ] {
            assert_eq!(parsed(text), expected, "{text}");
        }
    }

    #[test]
    fn a_forge_can_live_in_a_folder_and_on_a_port() {
        assert_eq!(
            parsed("http://host.test:3000/tools/git/team/app/pulls/12"),
            ("http://host.test:3000/tools/git".into(), "team/app".into(), 12)
        );
        assert_eq!(parsed("https://forge.test/team/pulls/pulls/3").1, "team/pulls");
    }

    #[test]
    fn other_links_are_refused() {
        for text in [
            "",
            "team/app#7",
            "https://forge.test/team/app",
            "https://forge.test/team/app/issues/7",
            "https://forge.test/team/app/pulls",
            "https://forge.test/team/app/pulls/new",
            "https://forge.test/team/app/pulls/0",
            "https://forge.test/app/pulls/7",
            "file:///team/app/pulls/7",
        ] {
            assert!(parse_link(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_link_knows_its_forge() {
        let link = parse_link("https://forge.test/git/team/app/pulls/7").unwrap();
        assert!(link.is_on("https://forge.test/git/"));
        assert!(link.is_on("https://Forge.test:443/git"));
        assert!(!link.is_on("https://forge.test"));
        assert!(!link.is_on("not an address"));
    }
}
