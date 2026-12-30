# CLAUDE.md

Parley is a desktop tool that replaces an editor for work with Claude Code. A window (GPUI) shows the work. An engine
owns the `claude` processes. A crash of a window stops no thread. A close of the last window stops the engine.

Read [docs/architecture.md](docs/architecture.md) before you change a crate boundary. Read
[docs/design-system.md](docs/design-system.md) before you write interface code. The mockup of each screen is in
[docs/mockups.md](docs/mockups.md). A new feature starts with a mockup that the user accepts.

## Commands

`./dev` is the only entry point. It finds the toolchain and the native libraries.

| Command | Result |
|---|---|
| `tools/gently <command>` | Runs a build in its own memory group, one at a time. `./dev` uses it. Never call `cargo` without it. |
| `./dev setup` | Installs the toolchain. Makes `.sysroot` if the `-dev` packages are missing. |
| `./dev check` | Format, rules, clippy, the calls that can stop a program, all the tests, random clicks on each screen, and the timing tests in release. Run it before you say that a task is done. The CI runs only the light part. |
| `./dev check --from <step>` | The same, from one step. The message of a failed step gives the command. |
| `./dev quick` | The fast steps of the gate, without the tests, in about one minute. |
| `./dev test [crate] [name]` | Unit tests and integration tests of one crate, or of all crates. A name keeps the tests that contain it. |
| `./dev run` | Starts the engine and opens the window. |
| `./dev install` | Installs a build of the sources as Parley Dev, beside Parley. Both apps use the same data. |
| `./dev clean` | Deletes the builds of this folder, up to 100 GB. Names the other worktrees and says which ones can go. |
| `./dev inside <command>` | Runs a command of `./dev` in the image of `packaging/build`, as the CI does: `./dev inside test`. Its files are in `target/inside`. Needs Docker. |
| `./dev package` | Makes the archive of a release in `target/package`. The workflow `release` on GitHub makes a release, started by hand. |
| `./dev demo [screen]` | Opens the window on demonstration data, without the engine and without Claude. |
| `./dev shot <screen> [out.png]` | Draws a screen on the GPU without a display. Writes a PNG. |
| `./dev drive [--demo]` | Opens the real window and reads one command on each line of the standard input. See `docs/testing.md`. |
| `./dev gallery` | Opens all the components of the design system. |
| `./dev bench` | Runs the timing tests in a release build, one at a time, against the budget of 144 Hz. |
| `./dev monkey [seed]` | Random clicks, keys and text on each screen. A stop prints the steps. |
| `./dev trace` | Opens the last trace in Perfetto format. |
| `./dev logs [engine\|window]` | Shows the last log. |
| `./dev eval [name]` | Runs the real Claude on a text of `prompts` and scores the answers. Without a name, lists the evals. Never in the CI. |

## How to work fast

Each step of an agent costs time, and the gate takes minutes. These rules keep a task short.

1. Read in batches. One command can read several files, or a large part of one file.
2. Plan all the edits of a task before the first one. Write all the edits of one file in one step.
3. While you work, run only the tests that the change touches, for example `./dev test window find::`. A task ends
   with the tests of the crates that it changed and `./dev quick`.
4. Run the tests through `./dev test`. A `cargo test -p` builds with other features, so the gate builds everything again.
5. Before the gate, run `./dev quick`. It finds the format, the words and the calls that can stop a program.
6. Run `./dev check` once, at the end of the conversation, before the report. Do not run it between two tasks: the
   last run covers all of them. Run it in the background, and never wait for a build with `sleep`.
7. Do not edit a crate while `./dev check` runs. Write the report and the handoff note in this time.
8. A run shows all the failed tests. If the change did not cause a failure, correct the test at once and write the cause.
9. `./dev check` does not run again a step that passed on the same files. After a failure without a change, it starts at
   the failed step.
10. Use one conversation for each lot of tasks. Before the end, write the state and the next steps in
    `target/notes/REPRISE.md`.
11. Give a screenshot to a subagent, and ask it only for the faults that it sees. Each image that you read stays in
    your context and fills it sooner.

## Where code goes

| You write | Crate |
|---|---|
| A type that the window and the engine exchange | `protocol` |
| A rule that changes the state of a thread or of a review | `core`, as a pure function |
| SQL | `store` |
| A message of the Claude Code stream | `claude` |
| A `git` call | `git` |
| A call to the forge | `review`, behind the `Forge` trait |
| A call to the tracker of the tickets | `tracker`, behind the `Tracker` trait |
| A call to the GitHub releases | `update` |
| A text that Claude receives | `prompts/texts`, one file for each text |
| A case that Claude must pass with a text | `crates/evals/cases`, one file for each eval |
| A search of files or of text | `search` |
| A limit of memory for a program | `group` |
| A language server, a test run, a debugger, a formatter | `editor` |
| A drawing of a Mermaid text | `diagram` |
| A color, a size, a component | `ui` |
| A screen | `window` |

## Rules

1. `core` does no input or output. It receives a state and an input. It returns changes and effects.
2. The window has no business rule. If a screen computes something about the work, move it to `protocol::replica`.
3. A screen uses only components and tokens of `ui`. It contains no raw color and no raw font size.
4. No crate, folder or database has the name of the product. The name is the constant `ui::PRODUCT`.
5. No address, no repository name and no secret in the code, in the tests or in the fixtures.
6. A value that a user can want to change is a setting, in `protocol/src/settings.rs`. The other limits are constants in
   the `limits` module of their crate. A new setting goes in [docs/configuration.md](docs/configuration.md) too.
7. All text is in English. A text that the user reads in the window is short: a label has one to three words, a detail
   has one short sentence at most. Remove every word that adds nothing.
8. A frame has 6.9 ms. Do no input or output and no parsing in `render`. Use a virtual list for a list that can grow.
9. A public function that can take more than 1 ms has a `tracing` span.
10. No text for Claude is in the code. It is a template of `prompts`, so the user can change it.
11. Each way into a state has a way out, and the user sees both. A state that the user cannot leave is a fault.

## Changelog

[CHANGELOG.md](CHANGELOG.md) tells what changed, day by day. Write its entry in the same change as the code.

1. A change that a user or a contributor notices gets an entry: a feature, a new behavior, a fixed fault, a setting, a
   `./dev` command, a rule. A refactor, a test or a CI step that changes nothing for them gets none.
2. Put the entry under the UTC date of the day, in Added, Changed, Fixed, Removed or Development. If the day has no
   section, add it at the top.
3. An entry has one or two sentences. Use the names that the window shows. Tell what the user gets, not how the code
   does it.
4. If the change corrects or replaces an entry of the same day, change that entry. Do not add a second one.

`./dev quick` and `./dev check` say when the sources changed and the changelog did not.

## Disk space

The builds of one worktree take 30 to 120 GB, and nothing deletes them alone.

1. Run `./dev clean` when the work of a conversation is on `main`, or when `df -h .` shows less than 50 GB. The next build
   then takes some minutes more.
2. Do not run it while a build or a test runs.
3. Remove a worktree with `git worktree remove <path>` when `./dev clean` says that its work is in `main`. Never use
   `--force`. The folders under `worktrees` of the state folder belong to threads of the app: archive the thread, and the
   app removes them.
4. Ask before you delete `.data`, `target/notes` or a worktree with changes: they are nowhere else.
5. At the end, delete your temporary files, and stop the programs that you started.

## Releases

A release starts by hand on GitHub, and only when the user asks for it. Read
[decision 022](docs/decisions/022-experimental-releases.md).

| Command | Who gets it |
|---|---|
| `gh workflow run release.yml` | Everyone, in the next 6 hours. It starts from `main` |
| `gh workflow run release.yml -f experimental=true` | Only the apps with "Experimental versions" in Settings, About. `--ref <branch>` starts it from a branch |
| `gh workflow run promote.yml` | Everyone gets the last experimental release, with the same archive and the same number |

1. Propose an experimental release for a large change, a new screen or a change of the stored data.
2. If the user does not say which kind, ask. A release for everyone does not come back.
3. Follow the run to its end, then make sure that the release has its archive: `gh release view <tag>`.

## Data that the release reads too

Parley Dev and the installed Parley share the settings and the database. The release must start on the data that your
build writes. Read [decision 019](docs/decisions/019-two-apps-share-the-data.md).

1. To rename a setting, add it to `RENAMED` in `crates/engine/src/config/merge.rs`. Keep the old name in this table.
2. If a setting changes its type or its meaning, give it a new name.
3. A new migration in `crates/store/src/schema.rs` sets `older_programs_read`. Set `false` only if the release cannot
   use the database after it.
4. Remove or rename a column, a table or a stored field in two releases. The first release reads both forms. The next
   one removes the old form.
5. A new value of an enum in a stored type makes its rows unreadable for the release. The release sets them aside.
   Make sure that the release can work without them.
6. Never add `deny_unknown_fields` to a type that the store or the settings file keeps.

## Tests

- A new rule in `core` needs a test in the same file.
- A new effect in `engine` needs a scenario in `crates/engine/tests/engine`. The scenarios use the false Claude, the
  false Gitea and the false Jira of the crates `fake-claude`, `fake-gitea` and `fake-jira`.
- A new screen needs an entry in `window::screens` and a behavior test, as a module of `crates/window/tests/behavior`.
- Tests never call the real Claude, the network or the real home folder.
- A change of a text that Claude receives runs its eval, if it has one. A fault in the behavior of Claude gets a case
  that fails on the old text and passes on the new one. See the evals in [docs/testing.md](docs/testing.md).
- The CI runs `crates/engine/tests/engine/release.rs` with the engine of the last release. Run it with
  `APP_RELEASE_ENGINE=<path of an engine>` when you change a stored type.

Details: [docs/testing.md](docs/testing.md).
