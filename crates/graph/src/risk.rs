/// A fact that the user must judge.
#[derive(Debug, Clone, Copy)]
pub enum Fact {
    Link {
        against: bool,
        /// One of the two modules did not exist before.
        new_module: bool,
    },
    StillRead {
        /// Lines outside the tests.
        readers: u32,
        repos: u32,
        common: bool,
    },
    Dependency {
        development: bool,
    },
    Schema {
        destructive: bool,
    },
}

/// The risk of a fact, from 0 to 100. This is the only rule that orders the points of the map.
///
/// 1. Something breaks outside the repository: a deleted name that another repository reads.
/// 2. Something breaks in the data: a statement that deletes or changes a column.
/// 3. The structure turns around: a link against the usual direction.
/// 4. The rest is normal work to look at. A common word is almost always a false alarm.
pub fn risk(fact: Fact) -> u8 {
    match fact {
        Fact::StillRead { common: true, .. } => 5,
        Fact::StillRead { readers: 0, .. } => 40,
        Fact::StillRead { readers, repos, .. } => {
            let lines = readers.min(10) as u8;
            let repos = repos.clamp(1, 4) as u8;
            75 + lines + (repos - 1) * 5
        }
        Fact::Schema { destructive: true } => 80,
        Fact::Schema { destructive: false } => 45,
        Fact::Link { against: true, .. } => 65,
        Fact::Link { new_module: false, .. } => 35,
        Fact::Link { new_module: true, .. } => 15,
        Fact::Dependency { development: false } => 50,
        Fact::Dependency { development: true } => 20,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_order_of_the_risks() {
        let order = [
            Fact::StillRead { readers: 50, repos: 9, common: false },
            Fact::StillRead { readers: 8, repos: 1, common: false },
            Fact::Schema { destructive: true },
            Fact::StillRead { readers: 1, repos: 1, common: false },
            Fact::Link { against: true, new_module: true },
            Fact::Dependency { development: false },
            Fact::Schema { destructive: false },
            Fact::StillRead { readers: 0, repos: 1, common: false },
            Fact::Link { against: false, new_module: false },
            Fact::Dependency { development: true },
            Fact::Link { against: false, new_module: true },
            Fact::StillRead { readers: 400, repos: 3, common: true },
        ];
        let risks: Vec<u8> = order.into_iter().map(risk).collect();
        assert!(risks.is_sorted_by(|a, b| a > b), "{risks:?}");
        assert_eq!(risks[0], 100);
    }
}
