# Linters and rules

The tools run at five moments.

| Moment | What runs | What happens on an error |
|---|---|---|
| Claude writes a file | rustfmt on the file, then the rules of the repository | Claude reads the error and corrects it |
| Claude ends its turn | `./dev lint --quick` | Claude continues until the code is correct |
| `git commit` | `./dev lint --quick` | Git refuses the commit |
| `git push` | `./dev check`, unless these sources passed it already | Git refuses the push |
| A push or a pull request on GitHub | `./dev lint`, then `./dev test`, on Linux | The run fails |
| A release, started by hand on GitHub | The same, unless the run turns off `checks` | The draft release is deleted |

The CI is free and slow, so it runs only the lint and the debug tests. The heavy checks run on the computer: the timing
tests in release, and the long runs of random input. The agent runs `./dev check` once, at the end of its conversation, before its report.

`./dev check` runs all the tools and all the tests, and it prints the time of each step. A step that passed on the same
files does not run again. `./dev check --from <step>` starts at a step, and `./dev quick` runs only the fast steps. The
gate also counts the calls that can stop a program: `expect`, `panic!`
and an index that can go out of a list. `tools/crashes.known` keeps the count of each file. A file with more calls fails
the check. A file with fewer calls also fails it until its line has the new count, so the counts only go down. The fake
programs of the tests do not count.

| Command | What it measures |
|---|---|
| `./dev crashes` | The calls that can stop a program, against `tools/crashes.known` |
| `./dev coverage` | The lines of `core` that no test reaches. It needs `cargo-llvm-cov` |
| `./dev mutants` | The changes of the rules of `core` that no test sees. It needs `cargo-mutants` |

The builds go through `tools/gently`. This script gives each build its own memory group and lets two builds run at a time.
Without it, a build that fills the memory also stops the terminal or the editor that started it. Three variables change it:

- `BUILD_MEMORY`: the limit of one build, `10G` by default
- `BUILD_MEMORY_ALL`: the limit of all the builds together, `14G` by default
- `BUILD_JOBS`: the number of compilers of one build, `5` by default

The tests run six at a time, because a test of a window or of the engine starts processes of its own. The variable
`NEXTEST_TEST_THREADS` changes this number for one run. A run does not stop at the first failed test, so one run shows
all of them.

The tests before the timing tests can leave the computer busy. So a timing test that misses the budget runs once more,
and the report shows it as flaky. A slow frame misses the budget twice and fails the gate.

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
| `div` | More raw `div()` in a file of the window crate than `tools/divs.known` allows |
| `english` | A text of the window or of `ui` in French, or with a straight apostrophe, an em dash or three points |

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

A `[[ratchet]]` block counts some code in each file of some crates. Its `known` file gives the count of each file,
and a file outside it has none. A file with more fails the rules. A file with fewer also fails them until its line has
the new count, so the counts only go down:

```toml
[[ratchet]]
name = "div"
code = "div()"
only = ["window"]
known = "tools/divs.known"
why = "A screen builds on the parts of `ui`. Use a part, or add one to `ui` and to the gallery with its states."
```

To permit one line, write the reason above it:

```rust
// rules: allow(frame) the crash report is read before the first window
```
