---
name: add-scenario
description: Write an integration test of the engine with the false Claude Code and the false forge. Use it for a new effect, for a correction in the engine, or to replay a failure.
---

# Add a scenario of the engine

1. Choose the file in `crates/engine/tests/engine`: `threads`, `reviews`, `delivery`, `code`, `production`, `maintain`,
   `process` or `failures`.
2. Say what Claude does with `Scenario` and `Turn` of `fake-claude`.
3. Start with `App::new(scenario)`. Use `app.repo(..)` for a repository, `Remote::new(..)` for a forge.
4. Act as a window: `window.command(..)`, `window.send(..)`, `window.ask(..)`.
5. Wait for a state with `window.until("what you wait for", ..)`. Never sleep.
6. Read the result at its end: the file on the disk, the commit, the review on the forge.
7. Give the test a name that is a sentence, for example `a_cancel_keeps_the_messages`.
8. Run `./dev test engine`. Run it three times if it waits for two events.
