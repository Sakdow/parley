//! A repository that is too large for a map of all its files.

mod common;

use common::{against, compare, links};
use graph::Memory;
use protocol::Change3;

/// `low` files import nothing. `user/a.py` reaches `base/b.py` through two files that the pull request does not change.
fn repository() -> Memory {
    let mut files = Memory::new((0..600).map(|index| (format!("low/pack{}/m{index}.py", index / 20), "import os\n")));
    files.insert("user/a.py", "from user.middle import x\nfrom low.pack0 import m1\n");
    files.insert("user/middle.py", "from user.other import x\n");
    files.insert("user/other.py", "from base import b\n");
    files.insert("user/apart.py", "from low.pack1 import m21\n");
    files.insert("base/b.py", "");
    files.insert("far/c.py", "from base.b import x\n");
    files
}

#[test]
fn shows_the_changed_files_and_their_neighbours_only() {
    let before = repository();
    let mut after = before.clone();
    after.insert("base/b.py", "from low.pack2 import m41\n");
    let map = compare(&before, &after);
    let ids: Vec<&str> = map.modules.iter().map(|module| module.id.as_str()).collect();
    assert_eq!(ids, ["base/b.py", "far/c.py", "low/pack2/m41.py", "user/other.py"]);
    assert_eq!(links(&map, Change3::Same), ["far/c.py > base/b.py", "user/other.py > base/b.py"]);
    assert_eq!(links(&map, Change3::Added), ["base/b.py > low/pack2/m41.py"]);
    assert!(against(&map).is_empty());
}

#[test]
fn finds_the_way_back_through_files_that_it_does_not_show() {
    let before = repository();
    let mut after = before.clone();
    after.insert("base/b.py", "from user import a\n");
    let map = compare(&before, &after);
    assert_eq!(against(&map), ["base/b.py > user/a.py"]);
    assert!(map.modules.iter().all(|module| module.id != "user/middle.py"));
}
