# Closing the last window stops the work

Decided on 2026-12-18. Built. This decision changes the result of [001](001-two-programs.md) and of
[006](006-poll-the-forge.md).

## Context

The engine stopped only when no turn ran and no forge was set. With a forge, it never stopped. It kept the `claude`
processes and a language server in memory, and nothing showed that it ran.

For the user, a close of the last window means "I stop working".

## Decision

- When the user closes the last window, the engine waits `stop_secs` (30 by default). Then it stops with the `claude`
  processes, the language servers and the terminals. A turn that runs becomes interrupted.
- A window that opens within `stop_secs` keeps the work. A restart of the window or an update stops nothing.
- The window of another build that waits for the data counts as a window of the engine that ends its work. The close of
  this window stops the work too.
- A window that crashes stops nothing. Then the engine stops after 30 minutes without a turn.
- The window says that it closes: at the quit, it sends a count of zero windows and waits at most 80 ms for this frame
  to leave.
- The forge is not work. Without a window, nothing reads the forge.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| The engine stays while a forge is set | A notification for a new pull request when the app is closed | A process that nobody sees, and its memory | Refused |
| The engine stops after the turns end | Claude finishes its work | A long turn keeps everything in memory after the user left | Refused |
| The engine stops with Claude after a short wait | The close does what the user means | A turn that runs is interrupted | Chosen |

## Result

- The new pull requests show at the next start.
- The two programs stay: windows share one engine, a crash of the interface stops no thread, and the engine has tests
  without a display.
