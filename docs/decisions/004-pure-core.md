# One pure function decides

## Context

The state of a thread changes for many reasons at the same time: a click, the stream of Claude, a timer, the forge.

## Decision

`core` receives a state and an input. It returns changes and effects, and does no input or output. One task of the engine calls it, so the inputs have an order. One SQLite transaction then writes the changes, the effects to run and the receipt of the command.

## Result

- A bug of state has a unit test with two values and no mock.
- The same command that arrives two times has one effect, because its receipt exists.
- After a crash, the engine runs the effects that did not end.
- The database holds the state, not the history. A start reads the objects and replays nothing.
