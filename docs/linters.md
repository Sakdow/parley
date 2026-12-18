# Linters and rules

There is no CI. The tools run on the computer, at three moments.

| Moment | What runs | What happens on an error |
|---|---|---|
| Claude writes a file | rustfmt on the file, then the rules of the repository | Claude reads the error and corrects it |
| Claude ends its turn | `./dev lint --quick` | Claude continues until the code is correct |
| `git commit` | `./dev lint --quick` | Git refuses the commit |

`./dev check` runs all the tools and all the tests.

The builds go through `tools/gently`. This script gives each build its own memory group and lets two builds run at a time.
Without it, a build that fills the memory also stops the terminal or the editor that started it. Three variables change it:

- `BUILD_MEMORY`: the limit of one build, `10G` by default
- `BUILD_MEMORY_ALL`: the limit of all the builds together, `14G` by default
- `BUILD_JOBS`: the number of compilers of one build, `5` by default

| Tool | What it finds |
|---|---|
| rustfmt | The format |
| clippy | Usual errors of Rust. The lints are in `Cargo.toml` |
| `crates/rules` | The rules of this repository, in `rules.toml` |
| typos | Spelling errors |
| cargo-machete | Dependencies that nothing uses |
| cargo-deny | Licenses and known vulnerabilities |

## The rules of the repository

| Rule | What it refuses |
|---|---|
| `layers` | A crate that depends on a crate outside its list |
| `size` | A source file of more than 700 lines, or a comment of more than 8 lines |
| `errors` | `tracing::error!` without a code, or with a code that exists |
| `history` | A comment that tells what the code was before |
| `color`, `font-size` | A raw color or a raw text size in a screen |
| `frame` | Files, network, processes or sleep in the code of the window |
| `pure` | Time, files or random values in `core` and in `protocol` |
| `sql` | SQL outside `store` |
| `lock` | A lock that stops the app after a panic |
| `print` | `println!` in the app. A line must go to the log |
| `prompt` | A text for Claude in the code. These texts are files that the user can change |

## Add a rule

Most rules are a block of `rules.toml`, without Rust:

```toml
[[ban]]
name = "sleep"
code = ["tokio::time::sleep("]
only = ["core-logic"]
why = "Return an effect with a date. The engine has the timer."
```

Write in `why` what to do, because an agent reads it. Then run `./dev lint`.

To permit one line, write the reason above it:

```rust
// rules: allow(frame) the crash report is read before the first window
```
