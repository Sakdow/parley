//! The end of a pull request on the forge, and the words for a refusal.

use crate::{Forge, ForgeError, PullAt, forge::Result};
use protocol::{EndHow, Pull};

pub async fn end(forge: &dyn Forge, pull: &Pull, how: EndHow) -> Result<()> {
    let at = PullAt::from(pull);
    match how {
        EndHow::Merge => forge.merge(&at, &pull.head.sha).await,
        EndHow::Close => forge.close(&at).await,
    }
}

/// Why the forge did not merge or close, and what the user can do. The words of Gitea name its own rules.
pub fn why_not(error: &ForgeError, pull: &Pull) -> String {
    let base = &pull.base.branch;
    let ForgeError::Refused(message) = error else {
        return match error {
            ForgeError::Forbidden(_) => {
                "Your account cannot do this in the repository. Ask one of its maintainers.".into()
            }
            other => other.to_string(),
        };
    };
    let said = message.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| said.contains(word));
    match () {
        () if has(&["sha does not match", "head out of date"]) => {
            "New commits arrived. Read them, then merge again.".into()
        }
        () if has(&["status check"]) => "The checks did not pass. Correct them, then merge again.".into(),
        () if has(&["approval", "official review", "requested changes"]) => {
            format!("{base} needs an approval first. Ask someone for a review.")
        }
        () if has(&["not allowed", "permission"]) => {
            format!("Your account cannot merge into {base}. Ask a maintainer of the repository.")
        }
        () if has(&["work in progress"]) => "It is a draft. Mark it as ready on Gitea, then merge again.".into(),
        () if pull.conflict || has(&["conflict"]) => {
            format!("It has a conflict with {base}. Correct it on the branch, then merge again.")
        }
        () if has(&["try again later"]) => {
            "Gitea does not let it merge now. Look at its conflicts and its checks on Gitea, then merge again.".into()
        }
        () => message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    #[test]
    fn a_refusal_says_what_the_user_can_do() {
        let pull = fixtures::pull("p");
        let why = |message: &str| why_not(&ForgeError::Refused(message.into()), &pull);
        assert!(why("Not all required status checks successful").starts_with("The checks did not pass"));
        assert!(why("Does not have enough approvals").starts_with("main needs an approval"));
        assert!(why("User not allowed to merge PR").contains("a maintainer"));
        assert!(why("sha does not match [given: a, expected: b]").starts_with("New commits"));
        assert!(why("Work in progress PRs cannot be merged").starts_with("It is a draft"));
        assert_eq!(why("Something else"), "Something else");
        let conflict = Pull { conflict: true, ..pull.clone() };
        let refused = ForgeError::Refused("Please try again later".into());
        assert!(why_not(&refused, &conflict).starts_with("It has a conflict with main"));
        assert!(why_not(&ForgeError::Forbidden(String::new()), &pull).contains("maintainers"));
    }
}
