# Architecture

Two programs share the work. The window shows. The engine decides and runs. The `claude` processes are children of the
engine, so a crash of a window stops no thread. When the user closes the last window, the engine stops with them after
`stop_secs`.

```
┌──────────── window process ────────────┐        ┌───────────────── engine process ─────────────────┐
│ window 1        window 2               │        │                                                  │
│ workspace A     workspace B            │        │  core      decides, without input or output      │
│      └──── replica ─┘                  │ socket │  store     writes all in one transaction         │
│              │                         │◄──────►│  lanes     run the effects                       │
│          client thread                 │  JSON  │     ├─ claude ── one process for each thread     │
└────────────────────────────────────────┘ lines  │     ├─ git, graph, review, editor, secrets       │
                                                  │     └─ context                                   │
                 bridge ──────────────────────────►                                                  │
                 (started by claude for a hook    │                                                  │
                  or for an MCP tool)             └──────────────────────────────────────────────────┘
```

- **One engine for one user.** It listens on a local socket. No network port is open. The engine locks the file
  `engine.lock` in the state folder. A second engine stops when the first one answers on the socket. If nothing
  answers, it waits 2 seconds for the lock. A program that the old engine started at its end can keep a copy of the
  lock and of the socket for this time.
- **One window process.** All the windows share it, so they share the GPU memory and the fonts. Each window shows one
  workspace. A workspace is a named set of repositories.
- **The bridge** is a mode of the engine program. Claude Code starts it for each hook and for the MCP server of the app.
  It sends the call to the socket and writes the answer.

## The path of a message

1. The window makes a `TurnId`, shows the message and sends `Command::Send`.
2. The engine loads the state of the thread. `core::decide` returns the changes and the effects.
3. One SQLite transaction writes the changes, the effects to run and the receipt of the command.
4. The windows receive the changes. They apply them to their replica.
5. A lane takes the effect and sends the message to the `claude` process.
6. Claude answers with a stream. The windows receive the text every 50 ms. The database receives only finished steps.
7. If Claude asks for a permission, `core` makes a decision. The thread goes to the group "Your turn".

If the same command arrives two times, the engine finds the receipt and answers without a second effect.

## Going back in a conversation

The menu of a message cuts the conversation of Claude at a point: the message changes and leaves again, the
conversation goes back to it, or a new thread continues from it.

1. The window sends `Command::Rewind` or `Command::Branch`. The core refuses a rewind while a turn runs.
2. The end of each turn records `reply`: the identifier of the last message of Claude in the main conversation.
3. The engine reads the turns of the thread in the database, because the core keeps only the last one. It finds the
   last `reply` before the point.
4. For a rewind, the engine can put back the files that the turns that go changed, as the checkpoint of the first one
   has them. The other files of the folder stay. If the user keeps the files, the next message tells Claude which ones
   are still changed, because the conversation resumes before the changes.
5. The core deletes the turns after the point and records `resume_at` on the thread. The next start of Claude Code
   adds `--resume-session-at`, and `--fork-session` for a new thread. The first message of the process clears
   `resume_at`.

A new thread does not copy the turns of the old one. Its first line opens the old thread.

CAUTION: the help of Claude Code does not show `--resume-session-at` and `--fork-session`. The app uses them as
version 2.1.348 reads them. If a version removes them, Claude Code refuses the unknown option at the start of the turn.

## The start of a window

1. `main` loads the fonts and the colors, then starts the link on its own thread.
2. The link connects and sends `Hello`, then the greeting of the client: the snapshot and the thread that a new window
   shows first (`Query::Opening`). The engine answers while the main thread waits for the system to make the window and
   its surface on the graphics card, about 90 ms.
3. Before it makes the views, the window takes all that the link received (`Client::catch_up`).
4. The shell opens on the thread that changed last. Its pages are in the replica, so the first frame shows them.
5. If the state is not here yet, the shell shows no page. The welcome page waits for the state, because only the state
   says if the user has a workspace.

## An engine that stops

The link tries again each half second. After 4 failures in a row, or 2 without an answer, it waits 60 seconds between two
tries, and `Frames::claim` starts one now. An engine that fails before its log is open writes its reason in `engine.err`,
in the state folder. The window shows a line over the page after 0.4 seconds. When the tries are far apart, the line
becomes a card with this reason, the end of the log, "Copy" and "Try again".

Each new connection starts with the same greeting, for example after a restart of the engine. Inside a connection, the
client asks for a snapshot only when the engine says that the window is behind.

## What the window keeps

| Data | Kept while |
|---|---|
| The objects of the snapshot: workspaces, threads, decisions, pull requests | The window process lives |
| The pages of a thread | A view shows the thread. A window keeps 8 panes |
| The output of a tool | Its first part only. The engine keeps the rest in a file named by its hash |
| Live text | The turn runs |

A view reads the replica when it opens, and the news tell it only what changed after. A view can open long after the
start, so it never waits for `News::Loaded` to show what the replica already has.

## Rules

| Rule | Failure that it prevents |
|---|---|
| `core::decide` does no input or output | A state error that nobody can reproduce |
| Stop and answers to decisions have their own lane | A blocked turn that the user cannot stop |
| An open decision is in the database, outside its turn | A permission that is refused alone at the end of a turn |
| Live text never goes to the database | A database that grows at each word |
| The start reads the objects and replays nothing | A start that fills the memory |
| Each kind of data has a maximum size and a maximum age | A full disk |
| An unknown message of Claude Code shows as it is | An update of the CLI that breaks the app |
| Each program of the user starts in its own memory group | One thread that fills the memory and stops the app |
| The engine reads `settings.json` before it accepts a window | A change in a window that the file then replaces |
| `synced.json` has the settings of the last moment when the app and `settings.json` were equal | A change that the old file replaces after a crash, or after an error in the file |
| The link asks for the state and the first thread when it connects | A first image without its content |
| The replica keeps only the threads that a view shows | A window that grows with each thread of the day |
| A session of the app runs no hook and no MCP server of the user | A read of the gauges that runs the hooks of the user every 5 minutes |
| Between two steps, Claude hears of a message that it did not answer | A question during a long turn that gets no answer |
| A new version is on trial until its engine serves | An update that does not start and leaves the user without the app |

## Crates

`rules.toml` has the same table, and `./dev check` fails if a crate breaks it.

| Crate | Role | Depends on |
|---|---|---|
| `protocol` | Commands, objects, changes, wire format, replica of the window | nothing |
| `core-logic` (folder `core`) | The function that decides | `protocol` |
| `prompts` | The texts for Claude, with the changes of the user | `protocol` |
| `link` | The local socket, the state folder and the build of the program | `protocol` |
| `update` | New versions from the GitHub releases: download, sum, install beside the current one | `protocol`, `link` |
| `group` | Groups of processes with a limit of memory, made by systemd | `protocol` |
| `store` | SQLite, the single transaction, the journal, the purge, the blobs | `protocol` |
| `claude` | The `claude` process and its stream | `protocol`, `group` |
| `context` | Skills, rules and MCP servers, their weight and their cause | `protocol` |
| `git` | Status, diff, worktrees, checkpoints, delivery | `protocol` |
| `graph` | Modules and links, read with tree-sitter | `protocol` |
| `review` | The client of the forge, the send of a review, the anchors, the watch | `protocol`, `prompts` |
| `tracker` | The client of the tracker of the tickets: reads a ticket and its comments, changes its status, its owner and its assignee, adds a comment | `protocol` |
| `secrets` | Finds the secrets and the personal data of a text, and hides them | nothing |
| `editor` | Language servers, debugger, tests of a file, formatters | `protocol`, `group` |
| `search` | Search of files by name and of lines by text | `protocol` |
| `trace` | Logs, spans, flight recorder, faults | `protocol` |
| `engine` | Assembles the crates above. Also the `bridge` mode | all of the above |
| `diagram` | Draws a Mermaid text with the colors and the fonts that it gets. Opens no file and no address | nothing |
| `ui` | Design system: tokens, fonts, icons, components, Markdown | GPUI, `diagram` |
| `stage` | Windows without a display, for images, tests and benches | `ui` |
| `gallery` | Shows all the components of `ui` | `ui`, `stage` |
| `demo` | An engine in memory with neutral data | `protocol`, `core-logic`, `prompts` |
| `window` | The screens and the connection to the engine | `protocol`, `prompts`, `ui`, `trace`, `stage`, `demo`, `link` |
| `evals` | Runs the real Claude Code on the texts of `prompts` and scores the answers. Never in the CI | `prompts`, `claude` |
| `fake-claude`, `fake-gitea`, `fake-jira` | The false programs of the tests | nothing |
| `rules` | The checks that rustfmt and clippy do not know | nothing |

## Inside the engine

| Part | Role |
|---|---|
| `server` | Accepts the clients of the socket and reads their frames |
| `brain` | One task. It calls `core`, commits, applies the changes and sends the effects to the lanes |
| `lanes` | Run the effects. A stop or an answer never waits behind another effect |
| `sessions` | One `claude` process for each thread, its launch, its stream and its tools |
| `bridge` | The hooks and the MCP tools of the app |
| `brief` | What a conversation must know of its pull request or of its ticket. It reads the forge, the clone and the tracker, names what it could not read, and keeps what each conversation read already |
| `hub` | Sends the changes to the windows. A slow window gets a snapshot |
| `queries` | Answers what does not change the state |
| `services` | Runs the commands that change files or programs and not the state |
| `setup` | Looks at what the app needs on the computer: Claude Code, Git, the name for the commits, the forge and the programs of the languages. It looks at start, after a change of the settings or of the folders, and when a window asks. The windows get the list when it changes |
| `memory` | Gives each program its group and its limit. Tells the windows which program the memory stopped |
| `config` | Keeps the settings file and the settings equal. Reads and writes the texts of the user |

A repository of a thread can be a worktree. Its identifier is then `repo~thread`. `RepoId::base` gives the repository.

## Parley and Parley Dev

A build of the CI has a release number and is Parley. Any other build is Parley Dev, with its own name, mark and entry
in the dock. `./dev install` installs Parley Dev beside Parley. Both apps use the same state folder and the same
settings, so a test of the sources works on the real threads (decision [019](decisions/019-two-apps-share-the-data.md)).

### One engine at a time

A window talks only to an engine of its own build. The last window that opens takes the data:

1. The window finds the engine of the other build. It asks this engine to stop after the turns that run. It keeps this
   connection: it counts as a window of that engine, so Claude ends its work when the other windows close. "Interrupt
   Claude" stops the work at once.
2. The windows of that engine show "Parley Dev takes over after this task" in the top bar.
3. When the turns end, the engine stops. The new window starts its own engine.
4. The windows of the other build cover their page with "Parley Dev is using your data" and a button
   "Take over here". A click takes the data back in the same way.
5. When the other app ends, these windows take the data back by themselves.

The `link` crate does this work in `Owner`, with a probe that is a `Tool` client. The engine tells its windows which
build takes the data with `Live::Handover`.

### Data that two versions share

Parley and Parley Dev can be two different versions. Each one keeps what it does not know:

| Data | Rule |
|---|---|
| Settings file | A line that the program does not know stays in the file. A renamed setting is in the table `RENAMED`: the program reads the new name, else the old one, and writes both |
| Objects, turns and steps | A program that writes a row again keeps the fields that another program added. The column `build` says which program knows all the fields of a row |
| A row that a program cannot read | The program sets it aside and starts. The row stays for the other program |
| Journal and effects | A program does not run an effect that it cannot read. A window that finds such an entry in the journal takes the whole state |
| Schema | Each migration says if an older program can still use the database. The table `reader` keeps the oldest migration that a program must know |

The CI opens the data of each new build with the engine of the last published release. The test is
`crates/engine/tests/engine/release.rs`.

## Releases and updates

A release starts by hand on GitHub (decisions [018](decisions/018-releases-on-github.md) and
[021](decisions/021-releases-start-by-hand.md)). An installed app has
one folder for each version, and a link `current` to the version that the launcher opens:

```text
~/.local/share/parley/versions/<version>/   window, engine, install, icons
~/.local/share/parley/current               -> versions/<version>
~/.local/share/parley-dev/...               the same for Parley Dev
```

A new version is on trial until its engine serves. The file `trial` names it and the version before it.

1. The engine of the new version starts and serves. It deletes `trial`, and the next launches keep this version.
2. The new version fails to start two times in a row: its engine stops with an error, or its window stops before its
   first image. Then the window moves `current` back to the version before it, opens the window of that version and
   quits. The file `trial-starts` counts the starts of the window until its first image.
3. The file `refused` names the new version. The updates skip it until a newer release comes.
4. The old engine finds a database that only the new version reads. It puts back the copy that the migration of the
   new version kept, and moves the newer database aside as `state-newer.db`. The new version never served, so the
   copy misses no work. A copy that another program made, such as Parley Dev, stays where it is.
5. The window of the old version says "Update undone" until the user closes the message. Settings, About names the
   new version, and "Try again" deletes `refused` and the folder of that version. Then the engine looks for it at
   once and downloads it again.

The trial does not cover a window that the system cannot load, for example when a library is missing.

An experimental release is a prerelease of GitHub. The engine looks at it only with `update.experimental`, and then takes
the highest number of the two kinds (decision [022](decisions/022-experimental-releases.md)).

The engine of an installed app looks at the latest release every `update.check_hours`. It compares dates, so the time
that the computer sleeps counts. It downloads the archive, checks its SHA-256, unpacks it beside the current version and
moves the link. The next launch opens the new version. The engine and the installer keep the running version and the new
one, and delete the others. Parley Dev never updates itself.

The engine tells the windows each step with `Live::Update`: the download with its percent, the check, the install, then
a version that waits for a restart. The top bar shows the step beside the mark. If `update.automatic` is off, the
engine only offers the version, and `Command::InstallUpdate` starts the install. A failure shows in Settings, About.

Before a migration of the database, the store keeps a copy of it as `state-v<version>.db`. The file
`state-v<version>.db.maker` names the program that made the migration.

## Configuration

Nothing that a user can want to change is in the code. The settings are in the database and in a file. The texts for
Claude are files only, and the engine reads them at each use. The engine watches the folder, so a change by hand or by
Claude applies at once. [configuration.md](configuration.md) has the complete list.

An error in a text stops the message. The engine never sends another text in its place, because the user does not see
this replacement. The descriptions of the tools are the exception: a thread without its tools is worse than a thread
with the original text.

## Objects

| Object | Meaning |
|---|---|
| Workspace | A named set of repositories. One window shows one workspace |
| Thread | A conversation and its subjects, bound to one Claude Code session |
| Subject | What a thread is about: a repository or a pull request |
| Turn | A message and all that it starts |
| Step | A finished action in a turn |
| Decision | A question that waits for the user: permission, rule, question, new pull request |
| Ticket | A ticket of the tracker, as the last read gave it |
| Work | A ticket that Claude does: its steps, its thread and the result of each step |
| Step of a work | A copy of a step of the settings, with its state, its result and its turns in the thread |
| Profile | How an agent works: its prompt, its model and its rights. It is in the settings |
| Review message | A remark on a line of a pull request, as a draft or sent |
| Checkpoint | The state of the files before a turn |

A review is a thread with a pull request. It can be joined to one work thread. Both read the same list of messages.

## Storage

The state folder is `parley` in the state folder of the system. `APP_STATE` gives another one, and then the settings are
in its `config` folder. At start, the window
and the engine move a folder with another name of the app to this name. The user can change the values with a star
in the settings.

| Data | Place | Maximum size | Maximum age |
|---|---|---|---|
| Threads, turns, steps, decisions | SQLite | 64 KB for each step | Until the user deletes the thread |
| Long output of a tool | A file named by its hash | 5 MB, then cut | 30 days * |
| Image that a tool gave back | A file named by its hash | 32 MB, not kept above | 30 days * |
| Journal of changes | SQLite | 10 000 rows | 1 day |
| Checkpoints | Hidden Git references | No file of more than 10 MB * | 14 days, 50 for each thread * |
| Graph of a commit | A file | 20 MB | 30 days |
| Smaller copy of a large image | A file named by a hash | 256 MB in all, the oldest go first | 7 days without use |
| What each conversation read of its pull request or of its ticket, and the files of the ticket | The folder `briefs` | 10 MB for each file, 20 files | Until the user deletes the thread |
| Live text | Memory | 1 turn | The time of the turn |

The journal lets a window catch up after a lost connection. It does not rebuild the state. If a window is too late, it
asks for a snapshot.

## Threads of the window process

| Thread | Work |
|---|---|
| Main | GPUI. Applies the changes to the replica and draws |
| Client | Reads and writes the socket. Decodes the JSON |
| Background pool | Highlights code, computes line layouts |

The main thread receives decoded changes in batches, at most once for each frame.
