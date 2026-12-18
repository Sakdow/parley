---
name: add-rule
description: Block a habit in this repository with a lint. Use it when the user corrects the same thing two times, or asks to forbid something in the code.
---

# Add a rule

1. Look if clippy has the lint. If it does, add it to `[workspace.lints.clippy]` in `Cargo.toml`.
2. If it does not, add a `[[ban]]` block to `rules.toml`. The document [docs/linters.md](../../../docs/linters.md) has an example.
3. Write in `why` what to do in place of the refused code.
4. Run `./dev lint`. Correct the code that breaks the new rule.
5. If one line needs an exception, write `// rules: allow(<rule>) <the reason>` above it.
6. Add the rule to the table of `docs/linters.md`.
