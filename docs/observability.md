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

Each process writes JSON lines in the `logs` folder of the state folder. A file is for one day. Old files are deleted.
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
| `message` | One sentence, without a value. A value goes in a field |
| Level `error` | Always has a code. `./dev check` refuses an error without one |
| Level `warn` | The app found another way. Nobody has to act |

An error becomes a fault. A fault has the code, the place in the source, the open spans and the last commands of the
user. Two reports with the same code and the same file are one fault with a count. A panic is also a fault, and the app
reads it at its next start.

A refusal is not an error. `protocol::Refusal` tells the user why a command did nothing, for example because a permission
is too old.

## Maintainer mode

1. In the settings, link the source folder of the app.
2. The engine opens a thread for the maintainer session. In this thread, Claude has no tool that writes a file.
3. Each new fault becomes a turn of this thread, with a limit for each hour.
4. Claude reads the source and calls `propose_fix` with the cause, the change, a diff and a test.
5. The fault goes to the decisions of the user. If the user accepts it, a work thread makes the correction.

A fault that the maintainer session makes itself does not start a study.

A memory that stays over its limit, or that only rises, is also a fault, with a code that starts with `memory.over.` or
`memory.rise.`. Its study looks for what the process keeps and never releases.

The user closes a fault on its page:

| Action | State | If the same error comes back |
|---|---|---|
| Ignore | `Ignored` | The app counts it. The fault stays closed |
| Mark as fixed | `Fixed` | The same build keeps it closed. A newer build opens it again, and the maintainer studies it |

A fault that a work thread corrects (`Fixing`) also opens again in a newer build.
