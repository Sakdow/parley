# Observability

When something is slow or wrong, the app already has the answer. You do not have to add a log and start again.

| Question | Tool |
|---|---|
| What does the app miss on this computer? | `./dev engine doctor` |
| What occurred just before the error? | `./dev logs`, then the last file |
| Which operation was slow? | `./dev trace`, then open the file in [ui.perfetto.dev](https://ui.perfetto.dev) |
| Is the window slow? | Ctrl Shift P in the app shows the time of each frame |
| What takes the memory? | Settings, part Memory. The log has the same numbers each minute |
| Which errors does the app make? | The Faults page, or the maintainer session |

## Logs

Each process writes JSON lines in the `logs` folder of the state folder. A file gets a new name at 10 MB. Each process
keeps 5 files, so the oldest lines go first.
Set `APP_LOG` to change the level, for example `APP_LOG=store=debug`. The settings also have a switch for detailed
traces. It applies at once, without a restart.

A log never has a text of the user or a token. The `trace` crate removes what looks like a secret
before it writes a line.

## Spans and the flight recorder

A public function that can take more than 1 ms has a span:

```rust
#[tracing::instrument(name = "forge.map", skip_all)]
```

Each process keeps its last spans in memory, so the recorder costs nothing on the disk. `./dev trace` writes them in a
file. The same data gives the timings of the statistics: median, 95th percentile and maximum for each span name.

## Errors

An error that the user or the maintainer must see has a code and a message:

```rust
tracing::error!(code = "store.commit", %error, "The commit failed");
```

| Part | Rule |
|---|---|
| `code` | `<crate>.<operation>`. It is stable and unique in the repository |
| `part` | Optional. A name from the code that gives the case, such as the kind of an effect. The fault code becomes `<code>.<part>`. Never a value of the user |
| `message` | One sentence, without a value. A value goes in a field |
| Level `error` | Always has a code. `./dev check` refuses an error without one |
| Level `warn` | The app found another way. Nobody has to act |

An error becomes a fault. A fault has the code, the place in the source, the open spans and the last commands of the
user. Two reports with the same code and the same file are one fault with a count. A panic is also a fault, and the app
reads it at its next start.

Each failure that the user sees is also an error, so the maintainer can sort it. A failure that comes from the computer
of the user is a warning: a folder that moved, no Claude Code, no network or a setting to fill. The app shows what to
do, and the code is the same.

| Failure | Code |
|---|---|
| An effect that fails | `effect.failed.<kind of the effect>` |
| A message that does not leave | `session.not_sent.<code of the refusal>` |
| A command that the engine refuses, shown in a window | `window.refused.<code of the refusal>` |
| A problem that Claude Code tells | `session.notice.<kind>`, `session.auth.<kind>` or `session.lost` |
| The new version does not start after a restart | `window.restart` |

A moment where the user waits, or a stop of a window, is also an error. The limits are in the `slow` part of the
settings (see [configuration.md](configuration.md)). A debug build is slow everywhere, so it checks no time.

| Failure | Code |
|---|---|
| A frame of the window takes too long, at most one error a minute for each page. A frame alone, under twice the limit, is only a warning | `window.slow_frame.<page>` |
| The first image of a window comes late after the launch | `window.slow_start` |
| The first frame of a page comes late after its opening | `window.slow_opening.<page>` |
| The engine answers a question of a window late. The time of the forge, of Claude Code and of a network that does not answer does not count | `engine.slow_answer.<query>` |
| An operation takes more time than in the version before, in two runs. The error names the shortest one | `trace.slower.<span>` |
| A window process leaves with open windows and without a crash report | `window.lost` |

When a window process leaves with open windows, the engine reads its crash report at once. It does not wait for its own
next start.

`protocol::Refusal` tells the user why a command did nothing. A refusal with the code `changed` is not a failure: the
editor shows both texts and asks which one to keep.

## Maintainer mode

1. In the settings, link the source folder of the app.
2. The engine opens a thread for the maintainer session. In this thread, Claude has no tool that writes a file, and
   no hook of the project runs.
3. Each new fault becomes a turn of this thread, with a limit for each hour.
4. Claude reads the source and calls `classify_error`. The code of the app is wrong, or the cause is outside: a folder
   that moved, the network, a value of the user.
5. For an error of the app, Claude calls `propose_fix` with the cause, the change, a diff and a test.
6. The fault goes to the decisions of the user. If the user accepts it, a work thread makes the correction.

The user can give the opposite verdict on the page of the fault. The verdict of the user stays when the error comes back,
and the next study keeps it. An error of the app without a correction then waits for a new study.

A fault that the maintainer session makes itself does not start a study.

A fault keeps the first version that showed it. The faults page marks with "New" an open fault that the current
version brings, and the maintainer studies it before an older one with the same count. Only a crash comes before it.

A memory that stays over its limit, or that only rises, is also a fault, with a code that starts with `memory.over.` or
`memory.rise.`. Its study looks for what the process keeps and never releases.

The user closes a fault on its page:

| Action | State | If the same error comes back |
|---|---|---|
| Ignore | `Ignored` | The app counts it. The fault stays closed |
| Mark as fixed | `Fixed` | The same build keeps it closed. A newer build opens it again, and the maintainer studies it |

A fault that a work thread corrects (`Fixing`) also opens again in a newer build.
