# Tests

`./dev test` runs all of them. `./dev test engine` runs one crate. A name after the crate keeps the tests that contain it,
for example `./dev test window find::`. No test uses the real Claude Code, the network or the real home folder.

| Level | Place | What it proves |
|---|---|---|
| Unit | In the source file, under `mod tests` | One rule, for example the merge of three texts |
| Engine | `crates/engine/tests/engine` | The real engine program, from a command to the files and to the forge |
| Screens | `crates/window/tests/behavior` | A click or a key changes what the window shows and what it sends |
| Images | `crates/window/tests/images` | A screen still looks the same, in dark and in light |
| Layout | `crates/window/tests/behavior/screens.rs` | Each named screen opens at two sizes, and no button goes out of its place |
| Random clicks | `crates/window/tests/behavior/monkey.rs`, `./dev monkey` | No screen stops after 40 random clicks, keys and texts |
| Properties | `crates/core/tests/properties.rs` | Random stories on two threads never break a rule of the state |
| Random input | `crates/claude/tests/fuzz.rs`, `crates/git/tests/fuzz.rs` | No line of Claude Code and no diff stops the engine |
| Frames | `crates/window/tests/speed`, `./dev bench` | A frame stays under 6.9 ms on large data |
| Start and memory | `crates/window/tests/speed/start.rs`, `./dev bench` | The first page, the change to a thread of 1,000 turns and the memory that the window keeps for it stay in their budget |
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

The tests of the window are two programs, and each test file is a module of one of them:

- `behavior`: the clicks, the keys, the layout, the images and the random clicks
- `speed`: the time of a frame, of the first page and of a change of thread, and the memory of a long thread.
  `./dev bench` also measures them in release

One program links once. A program for each file links each one, and a change of the window then takes minutes to build.
Add a new test file to the `main.rs` of its program.

A stage is a window without a display. The graphics card draws the real pixels, and the clock is virtual.

- `Stage::longest_wait` runs an action and gives the longest time that the thread of the window is busy. The work of the
  background pool does not count.
- The app can open a second window. `Stage::windows` lists them, and `Stage::turn_to` chooses the one that gets the clicks
  and the keys.

The layout test opens each screen of `window::screens` at the size of the images and at the smallest width of a window.
A visible button must stay inside the window and inside the nearest element that has an id, on the left and on the
right. Up and down, a list scrolls and cuts its last items, so the test does not look there. An element that stands outside
its parent on purpose, such as a button above a message, gets its own id.

`crates/window/tests/screens.known` lists the defects that wait for a correction. A new defect fails the test. A line
that no screen shows any more also fails it, so the list only gets shorter.

The random clicks test clicks the center of a visible button, tab, item or field, or a random point. It also presses keys
and types text. The seed is fixed, so a stop gives the same steps on each computer. `./dev monkey <seed>` searches with
another seed. The test clicks with a press and a release at one place, because the stage cannot move, reduce or
enlarge a window. It runs only in `./dev check`, because it takes two minutes.

## Random stories and random input

The property test of `core` plays random stories: messages sent now or after the turn, steps, permissions, ends of
turns, edits of a waiting message. After each step it checks the rules of the state:

- A thread has one running turn at most.
- A waiting turn has no step, and an open call belongs to a turn that started.
- Each turn and each decision belongs to a thread that exists.

When a story breaks a rule, proptest gives the shortest story that still breaks it. Write this story as a scenario,
then correct the rule. The random input tests send random text and random JSON with the words of the stream to the
decoder of Claude Code, and random patches with small limits to the reader of diffs. All the random tests have a fixed
seed, so the CI never fails by chance.

| Task | Command |
|---|---|
| Look at one screen | `./dev shot <screen> out.png`, with `--light` for the light theme and `--small` for the smallest window |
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
| A new rule of the state | A check in `Story::broken` of the property test |
| A new parser of an outside program | A random input test |
| A screen | An entry in `window::screens`, its image, and a test of its keys and clicks |
| A list that can grow | A frame test on large data |
| A new message of Claude Code | A line in a recorded session |
| A change of a stored type, a setting or the schema | The test of the shared data, with the engine of the last release |
