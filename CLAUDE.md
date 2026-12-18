# CLAUDE.md

Parley is a desktop tool that replaces an editor for work with Claude Code. A window (GPUI) shows the work. An engine
owns the `claude` processes. A crash of a window stops no thread. A close of the last window stops the engine.

Read [docs/architecture.md](docs/architecture.md) before you change a crate boundary. Read
[docs/design-system.md](docs/design-system.md) before you write interface code.

## Commands

`./dev` is the only entry point. It finds the toolchain and the native libraries.

| Command | Result |
|---|---|
| `tools/gently <command>` | Runs a build in its own memory group, one at a time. `./dev` uses it. Never call `cargo` without it. |
| `./dev setup` | Installs the toolchain. Makes `.sysroot` if the `-dev` packages are missing. |
| `./dev check` | Format, clippy, unit tests, boundary check. Run it before you say that a task is done. |
| `./dev test [crate]` | Unit tests and integration tests of one crate, or of all crates. |
| `./dev run` | Starts the engine and opens the window. |
| `./dev install` | Installs a build of the sources as Parley Dev, beside Parley. Both apps use the same data. |
| `./dev package` | Makes the archive of a release in `target/package`. Each push on `main` makes a release in the CI. |
| `./dev demo [screen]` | Opens the window on demonstration data, without the engine and without Claude. |
| `./dev shot <screen> [out.png]` | Draws a screen on the GPU without a display. Writes a PNG. |
| `./dev drive [--demo]` | Opens the real window and reads one command on each line of the standard input. See `docs/testing.md`. |
| `./dev gallery` | Opens all the components of the design system. |
| `./dev bench` | Measures the frames and compares them with the budget. |
| `./dev trace` | Opens the last trace in Perfetto format. |
| `./dev logs [engine\|window]` | Shows the last log. |

## Where code goes

| You write | Crate |
|---|---|
| A type that the window and the engine exchange | `protocol` |
| A rule that changes the state of a thread or of a review | `core`, as a pure function |
| SQL | `store` |
| A message of the Claude Code stream | `claude` |
| A `git` call | `git` |
| A call to Gitea | `review` |
| A call to the GitHub releases | `update` |
| A text that Claude receives | `prompts/texts`, one file for each text |
| A search of files or of text | `search` |
| A shell | `terminal` |
| A limit of memory for a program | `group` |
| A language server, a test run, a debugger, a formatter | `editor` |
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
7. The text that the user reads in the window is in French. All the rest is in English.
8. A frame has 6.9 ms. Do no input or output and no parsing in `render`. Use a virtual list for a list that can grow.
9. A public function that can take more than 1 ms has a `tracing` span.
10. No text for Claude is in the code. It is a template of `prompts`, so the user can change it.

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
- A new effect in `engine` needs a scenario in `crates/engine/tests/engine`. The scenarios use the false Claude and the
  false Gitea of the crates `fake-claude` and `fake-gitea`.
- A new screen needs an entry in `window::screens` and a behavior test in `crates/window/tests`.
- Tests never call the real Claude, the network or the real home folder.
- The CI runs `crates/engine/tests/engine/release.rs` with the engine of the last release. Run it with
  `APP_RELEASE_ENGINE=<path of an engine>` when you change a stored type.

Details: [docs/testing.md](docs/testing.md).
