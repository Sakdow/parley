---
name: find-error
description: Find the cause of an error, of a crash or of a thread that stays blocked. Use it when the user shows a fault, a log or a wrong behavior.
---

# Find an error

1. Find the code of the error, for example `store.commit`. Search it in the repository: it is at one place only.
2. Read the fault or the last lines of `./dev logs`. The spans say what ran. The trail says what the user did.
3. For a wrong state of a thread, look for the input in `crates/core`. Write a unit test that gives the same result.
4. For an error of a process, write a scenario in `crates/engine/tests/engine`. See the skill `add-scenario`.
5. Make sure that the test fails. Then correct the cause, not the place that shows the error.
6. Run `./dev check`.
