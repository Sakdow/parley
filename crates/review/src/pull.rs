use crate::PullAt;
use protocol::{Pull, PullId};

/// The id of a pull request. The same link always gives the same id, so a pull request that comes from the search and
/// from a pasted link is one object.
pub fn pull_id(base: &str, at: &PullAt) -> PullId {
    let key = format!("{}/{}#{}", base.trim_end_matches('/'), at.slug, at.number).to_lowercase();
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("pr_{hash:016x}").into()
}

/// The new state of the forge, with what only the app knows: the id, the local clone, the pin and the review.
pub fn merge_remote(old: Option<&Pull>, remote: Pull) -> Pull {
    match old {
        Some(old) => {
            let (id, repo) = (old.id.clone(), old.repo.clone().or(remote.repo));
            Pull { id, repo, pinned: old.pinned, review: old.review.clone(), ..remote }
        }
        None => remote,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Review, ReviewStage, fixtures};

    #[test]
    fn the_id_depends_on_the_forge_the_repository_and_the_number_only() {
        let id = pull_id("https://forge.test", &PullAt::new("team/app", 7));
        assert_eq!(id, pull_id("https://forge.test/", &PullAt::new("Team/App", 7)));
        assert_ne!(id, pull_id("https://forge.test", &PullAt::new("team/app", 8)));
        assert_ne!(id, pull_id("https://other.test", &PullAt::new("team/app", 7)));
        assert!(id.as_str().starts_with("pr_"));
    }

    #[test]
    fn a_merge_keeps_what_only_the_app_knows() {
        let mut old = fixtures::pull("pr_1");
        (old.repo, old.pinned) = (Some("repo_1".into()), true);
        old.review = Review { stage: ReviewStage::Ready, general: "Thanks".into(), ..Review::default() };
        let mut remote = fixtures::pull("pr_2");
        (remote.title, remote.remarks) = ("Another title".into(), 3);

        let merged = merge_remote(Some(&old), remote.clone());
        assert!(merged.pinned);
        assert_eq!((merged.id, merged.repo, merged.review), (old.id, old.repo, old.review));
        assert_eq!((merged.title.as_str(), merged.remarks), ("Another title", 3));
        assert_eq!(merge_remote(None, remote.clone()), remote);
    }
}
