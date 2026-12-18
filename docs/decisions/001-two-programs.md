# Two programs: a window and an engine

[017](017-closing-the-last-window-stops-the-work.md) changes when the engine stops.

## Context

A window can crash or close while Claude works for 20 minutes. The graphics library is young and changes often.

## Decision

The engine owns the `claude` processes and the database. The window shows a copy of the state and sends commands. They speak JSON lines on a local socket.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| All in the window | One program | A crash of the interface stops all the threads | Refused |
| Window and engine on one computer | The threads stay alive. The engine has tests without a display | A protocol with versions | Chosen |
| Engine on another computer | Claude works near remote code | Nothing needs it now. The protocol permits it | Later |

## Result

- The engine stops alone when no window is open and no turn runs.
- A window that finds an engine of another version asks it to stop after its work.
- No network port is open.
