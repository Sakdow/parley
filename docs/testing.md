# Tests

`./dev test` runs all of them. `./dev test engine` runs one crate. No test uses the real Claude Code, the network or the
real home folder.

| Level | Place | What it proves |
|---|---|---|
| Unit | In the source file, under `mod tests` | One rule, for example the merge of three texts |
| Engine | `crates/engine/tests/engine` | The real engine program, from a command to the files and to the forge |
| Screens | `crates/window/tests` | A click or a key changes what the window shows and what it sends |
| Images | `crates/window/tests/images` | A screen still looks the same, in dark and in light |
| Frames | `crates/window/tests/frames.rs`, `./dev bench` | A frame stays under 6.9 ms on large data |
| Recorded sessions | `crates/claude/tests/sessions` | The app reads the stream of each supported version of Claude Code |
| Shared data | `crates/engine/tests/engine/release.rs` | The engine of the last release opens the data of this build |

## The engine scenarios

`App` starts the real engine in a temporary folder, with a home folder of its own. `Window` is a client of the socket, as
the real window. A scenario says what Claude does, then reads the result.

```rust
let app = App::new(Scenario::new().turn(Plays::new().edit_file("src/a.ts", "a = 1", "a = 2").say("Done.")));
let folder = app.repo("nodes", &[("src/a.ts", "export const a = 1;\n")]);
let mut window = app.window();
let workspace = window.workspace("Work", &[&folder]);
let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("nodes") }]);
let turn = window.send(&thread, "Put 2 in a");
assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
```

| False program | What it replaces |
|---|---|
| `fake-claude` | The `claude` program. It speaks the same stream, runs the hooks and calls the MCP server of the app |
| `fake-gitea` | The API of the forge, with errors on demand: no answer, half of a review, a lost answer |
| `Remote` in the scenarios | The Git server, through a false `ssh` |

If a test fails, it prints the last lines of the log of the engine.

Facts that save time:

- A `claude` process that restarts plays its scenario from the first turn. Use `Turn::on("text")` to choose a turn by its
  message.
- `App::play` changes the scenario after the start. Use it if the scenario needs a path of the temporary folder.
- A test waits for a state with `window.until(..)`. It never sleeps.

## The screens

A stage is a window without a display. The graphics card draws the real pixels, and the clock is virtual.

- `Stage::longest_wait` runs an action and gives the longest time that the thread of the window is busy. The work of the
  background pool does not count.
- The app can open a second window. `Stage::windows` lists them, and `Stage::turn_to` chooses the one that gets the clicks
  and the keys.

| Task | Command |
|---|---|
| Look at one screen | `./dev shot <screen> out.png`, with `--light` for the light theme |
| Accept the new images | `./dev images`, then look at each file that changed |

## The real app

`./dev drive` sends commands to the real app with the real engine. The app has no display, so it does not disturb the
user and an image is always possible. The first call starts the app. Its data is in `target/drive`. To use other data,
set `APP_STATE`.

CAUTION: This app starts the real Claude Code. Use a repository that you can lose.

```bash
./dev drive 'click Réglages' 'wait 300' 'texts' 'shot target/settings.png'
./dev drive quit
```

| Command | What it does |
|---|---|
| `find <words>`, `texts [words]` | Lists the elements, or the texts on the screen, with their place |
| `click <target>`, `double`, `menu`, `hover` | The target is a part of a label, a part of a path, or `x,y` |
| `type <text>`, `key ctrl-k down enter` | Acts as the keyboard |
| `scroll <target> <lines>`, `drag <x,y> <x,y>` | Acts as the mouse |
| `until <words>`, `gone <words>`, `wait <milliseconds>` | Waits. The limit is 2 minutes |
| `shot <file.png>` | Saves the image of the window |
| `send <json>` | Sends a command of the protocol to the engine |
| `windows`, `window <number>` | Chooses between two windows |

## The shared data

Parley Dev and Parley share the data (decision [019](decisions/019-two-apps-share-the-data.md)). The test of the shared
data writes a thread, a turn and a setting with this build. Then it starts the engine of the last release on the same
folders. The release must start and stop without an error. Then this build must read the data again.

The variable `APP_RELEASE_ENGINE` gives the engine of the release. Without it, the test has nothing to try and passes.
The CI downloads the last published release before the tests. If this release does not have the test, it does not
follow the rules of the shared data, and the CI does not try it. On your computer, use the engine of the installed app:

```bash
APP_RELEASE_ENGINE=~/.local/share/parley/current/engine ./dev test engine
```

## What a change needs

| Change | Test |
|---|---|
| A rule of `core` | A unit test in the same file |
| An effect of the engine | A scenario |
| A correction of a bug | A test that fails without the correction |
| A screen | An entry in `window::screens`, its image, and a test of its keys and clicks |
| A list that can grow | A frame test on large data |
| A new message of Claude Code | A line in a recorded session |
| A change of a stored type, a setting or the schema | The test of the shared data, with the engine of the last release |
