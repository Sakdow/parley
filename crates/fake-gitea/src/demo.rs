//! Neutral demonstration data: 8 pull requests in 4 repositories, seen by the user [`ME`].

use crate::{Builder, FakeGitea, PullSpec, RemarkSpec};

/// The user who looks at the pull requests.
pub const ME: &str = "wren";

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

pub fn builder() -> Builder {
    pulls().into_iter().fold(FakeGitea::builder().user(ME), Builder::pull)
}

pub fn pulls() -> Vec<PullSpec> {
    vec![
        PullSpec::new("harbor/checkout-api", 142, "fix(payments): retry a capture after a timeout", "heron")
            .body(
                "The payment provider times out on 2 captures out of 1000. The order then stays unpaid.\n\n\
                 - `capture` tries again 2 times, with a pause.\n\
                 - A refusal is final. There is no second try.\n\
                 - The provider accepts the same capture only one time, so a retry never charges twice.\n",
            )
            .branches("fix/capture-timeout", "main")
            .diff(include_str!("demo/checkout-api-142.diff"))
            .commits(2)
            .label("hotfix")
            .ask(ME)
            .age_minutes(38)
            .check("ci / test", "success", "Successful in 1m 12s")
            .check("ci / lint", "success", "Successful in 21s"),
        PullSpec::new("harbor/search-index", 87, "feat(query): add hybrid ranking", "juniper")
            .body(
                "The vector search misses exact words such as an error code. This change adds a word search and merges \
                 both rankings.\n\n\
                 - Reciprocal Rank Fusion merges the two lists.\n\
                 - The column `words` is generated, so no page needs a new import.\n\
                 - The result keeps the same keys.\n",
            )
            .branches("feat/hybrid-ranking", "main")
            .diff(include_str!("demo/search-index-87.diff"))
            .commits(5)
            .ask(ME)
            .age_minutes(DAY + 3 * HOUR)
            .quiet_minutes(5 * HOUR)
            .remark(RemarkSpec::new(
                "sorrel",
                "search/query.py",
                6,
                "question: does a pool of 50 change the time of the query?",
            ))
            .check("ci / test", "success", "Successful in 2m 40s"),
        PullSpec::new("harbor/web-shop", 311, "refactor(cart): move the totals to one composable", "sorrel")
            .body("The summary and the checkout bar each computed the total. The bar forgot the shipping cost.\n")
            .branches("refactor/cart-totals", "main")
            .diff(include_str!("demo/web-shop-311.diff"))
            .commits(3)
            .conflict()
            .label("refactor")
            .ask(ME)
            .ask("heron")
            .age_minutes(3 * DAY)
            .quiet_minutes(2 * DAY)
            .check("ci / test", "success", "Successful in 3m 05s"),
        PullSpec::new("harbor/deploy-tools", 29, "WIP: feat(rollout): wait for the health of each region", "juniper")
            .body("A bad version stops at the first region. The timeout is still to discuss.\n")
            .branches("feat/wait-healthy", "main")
            .diff(include_str!("demo/deploy-tools-29.diff"))
            .draft()
            .ask(ME)
            .age_minutes(5 * HOUR)
            .quiet_minutes(40)
            .check("ci / test", "pending", "Has started running"),
        PullSpec::new("harbor/web-shop", 318, "chore(i18n): add the Dutch texts", "heron")
            .body("The texts come from the translation tool. No code changes.\n")
            .branches("chore/dutch", "main")
            .diff(dutch_texts())
            .label("translation")
            .ask_team(&[ME, "sorrel"])
            .age_minutes(9 * DAY)
            .check("ci / test", "success", "Successful in 2m 58s"),
        PullSpec::new("harbor/checkout-api", 139, "feat(orders): split an order by warehouse", ME)
            .body(
                "An order with 2 warehouses gives 2 shipments.\n\n\
                 - `splitByWarehouse` makes one order for each warehouse.\n\
                 - The order without stock throws an error.\n",
            )
            .branches("feat/split-by-warehouse", "main")
            .diff(include_str!("demo/checkout-api-139.diff"))
            .commits(4)
            .ask("heron")
            .age_minutes(2 * DAY)
            .quiet_minutes(55)
            .remark(RemarkSpec::new(
                "heron",
                "src/orders/split.ts",
                14,
                "issue (blocking): two lines with the same SKU can both take the last unit of a warehouse.",
            ))
            .remark(RemarkSpec::new(
                "heron",
                "src/stock/stock.ts",
                11,
                "suggestion: return `undefined` and let the caller decide. One line without stock blocks the order.",
            ))
            .remark(
                RemarkSpec::new("heron", "src/orders/order.ts", 9, "nitpick: say in the type when it is absent.")
                    .reply(ME, "Done in the last commit.")
                    .resolved_by("heron"),
            )
            .check("ci / test", "success", "Successful in 1m 20s"),
        PullSpec::new("harbor/search-index", 91, "test(index): cover the rebuild after a crash", ME)
            .body("The rebuild replaces the index in one transaction. No test proved it.\n")
            .branches("test/rebuild-crash", "main")
            .diff(include_str!("demo/search-index-91.diff"))
            .ask("juniper")
            .age_minutes(3 * HOUR)
            .check("ci / test", "failure", "Failing after 2m 11s"),
        PullSpec::new("harbor/deploy-tools", 27, "fix(cli): read the region from the environment", ME)
            .body("`DEPLOY_REGION` sets the default region. The flag still wins.\n")
            .branches("fix/default-region", "main")
            .diff(include_str!("demo/deploy-tools-27.diff"))
            .conflict()
            .ask("juniper")
            .age_minutes(6 * DAY)
            .quiet_minutes(4 * DAY)
            .say("juniper", "The base branch moved. Can you rebase before I read it?"),
    ]
}

/// A large file that a tool wrote, so a list shows a pull request of several hundred lines.
fn dutch_texts() -> String {
    let areas = ["cart", "checkout", "account", "orders", "returns", "search", "stores", "errors"];
    let words = [
        ("title", "Titel"),
        ("description", "Omschrijving"),
        ("add", "Toevoegen"),
        ("remove", "Verwijderen"),
        ("save", "Opslaan"),
        ("cancel", "Annuleren"),
        ("confirm", "Bevestigen"),
        ("back", "Terug"),
        ("next", "Volgende"),
        ("close", "Sluiten"),
        ("loading", "Bezig met laden"),
        ("empty", "Niets gevonden"),
        ("retry", "Opnieuw proberen"),
        ("total", "Totaal"),
        ("price", "Prijs"),
        ("quantity", "Aantal"),
        ("email", "E-mailadres"),
        ("phone", "Telefoonnummer"),
        ("address", "Adres"),
        ("help", "Hulp nodig?"),
    ];
    let mut files = String::new();
    for area in areas {
        let mut lines = vec!["{".to_string()];
        for (index, (key, text)) in words.iter().enumerate() {
            let comma = if index + 1 < words.len() { "," } else { "" };
            lines.push(format!("  \"{area}.{key}\": \"{text}\"{comma}"));
        }
        lines.push("}".into());
        files += &format!(
            "diff --git a/src/i18n/nl/{area}.json b/src/i18n/nl/{area}.json\nnew file mode 100644\nindex 0000000..{:.7}\n\
             --- /dev/null\n+++ b/src/i18n/nl/{area}.json\n@@ -0,0 +1,{} @@\n",
            crate::state::sha(area),
            lines.len()
        );
        lines.iter().for_each(|line| files += &format!("+{line}\n"));
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{diff, state::State};
    use std::collections::HashSet;

    fn state() -> State {
        let mut state = State::default();
        pulls().into_iter().for_each(|p| state.add_pull(p));
        state
    }

    #[test]
    fn the_data_covers_the_states_of_the_page() {
        let state = state();
        assert_eq!(state.pulls.len(), 8);
        assert_eq!(state.repos.len(), 4);
        assert_eq!(state.pulls.iter().filter(|p| p.waits_for(ME)).count(), 5);
        assert_eq!(state.pulls.iter().filter(|p| p.spec.author == ME).count(), 3);
        assert!(state.pulls.iter().any(|p| p.spec.draft));
        assert!(state.pulls.iter().any(|p| p.spec.conflict && p.spec.author == ME));
        assert!(state.pulls.iter().any(|p| p.spec.labels == ["hotfix"]));
        let ages: HashSet<_> = state.pulls.iter().map(|p| p.created).collect();
        assert_eq!(ages.len(), 8);
    }

    #[test]
    fn each_diff_has_changes_and_each_remark_sits_on_a_line_of_its_diff() {
        for pull in pulls() {
            let size = diff::size(&pull.diff);
            assert!(size.files > 0 && size.added > 0, "{}", pull.title);
            for remark in &pull.remarks {
                assert!(pull.diff.contains(&format!("+++ b/{}", remark.path)), "{}", remark.path);
            }
        }
    }
}
