---
name: find-slow
description: Find why the app is slow, why a frame is late or why the memory grows. Use it before you change code for speed.
---

# Find what is slow

1. Say which number is wrong: the time of a frame, of a command, of a query, or the memory.
2. For a frame, add the case to `crates/window/tests/speed/frames.rs` with large data. Run it in release.
3. For the engine, do the action, then run `./dev trace`. Open the file in ui.perfetto.dev and read the longest span.
4. If no span covers the time, add one with `#[tracing::instrument(skip_all)]` and start again.
5. Correct the cause. Usual causes: work in `render`, a list that is not virtual, a notification that draws too much, a
   text that is cloned for each row.
6. Measure again with the same command. Write the two numbers in your answer.

Never change code for speed without a number before and a number after.
