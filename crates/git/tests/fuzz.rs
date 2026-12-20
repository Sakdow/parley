//! A diff that the app does not expect never stops the engine: random bytes, and random patches built from the lines
//! of `git diff`, with small limits so the cuts happen too.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use git::patch::{Limits, parse};
use proptest::{prelude::*, test_runner::RngSeed};

fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("diff --git a/src/lib.rs b/src/lib.rs".to_owned()),
        Just("diff --git a/a b b/a b".to_owned()),
        Just("--- a/src/lib.rs".to_owned()),
        Just("+++ b/src/lib.rs".to_owned()),
        Just("--- /dev/null".to_owned()),
        Just("+++ /dev/null".to_owned()),
        Just("new file mode 100644".to_owned()),
        Just("deleted file mode 100644".to_owned()),
        Just("rename from old.rs".to_owned()),
        Just("rename to new.rs".to_owned()),
        Just("similarity index 90%".to_owned()),
        Just("Binary files a/x.png and b/x.png differ".to_owned()),
        Just("\\ No newline at end of file".to_owned()),
        (0..5u32, 0..5u32, 0..5u32, 0..5u32).prop_map(|(a, b, c, d)| format!("@@ -{a},{b} +{c},{d} @@ fn main()")),
        "@@ [-+0-9, ]{0,12} @@.{0,8}",
        "[-+ ].{0,20}",
        ".{0,30}",
    ]
}

fn limits() -> impl Strategy<Value = Limits> {
    (1..20u32, 1..400usize, 1..60u32).prop_map(|(file_lines, file_bytes, total_lines)| Limits {
        file_lines,
        file_bytes,
        total_lines,
    })
}

proptest! {
    // One seed, so a run on another computer finds the same stories. A new seed is a new search.
    #![proptest_config(ProptestConfig {
        cases: 2000,
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_bytes_parse_without_a_stop(bytes in prop::collection::vec(any::<u8>(), 0..400), limits in limits()) {
        parse(&bytes, limits);
    }

    #[test]
    fn any_patch_parses_without_a_stop(lines in prop::collection::vec(line(), 0..40), limits in limits(), crlf: bool) {
        let end = if crlf { "\r\n" } else { "\n" };
        let patch = lines.join(end);
        for file in parse(patch.as_bytes(), limits) {
            let counted: usize = file.hunks.iter().map(|hunk| hunk.lines.len()).sum();
            prop_assert!(counted <= limits.file_lines as usize, "{counted} lines over the limit of the file");
            prop_assert!(!file.cut || file.hunks.is_empty(), "a cut file keeps its hunks");
        }
    }
}
