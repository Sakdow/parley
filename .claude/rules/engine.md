---
paths: ["crates/engine/**", "crates/core/**", "crates/protocol/**"]
---

# Engine code

- `core` decides. An effect in `engine` runs what `core` asked, then tells a `Fact`. It does not change the state itself.
- A blocking call goes in `blocking(..)`. The tasks of tokio never wait for the disk or for Git.
- A change of `protocol` that an old program cannot read needs a new `wire::VERSION`.
- A field that can be absent in the database has `#[serde(default)]`.
- A refusal says what the user can do. An error has a code.
- A new effect has a scenario in `crates/engine/tests/engine`.
