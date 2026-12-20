# Each failure has a code

Decided on 2026-12-17. Built: each failure that the user sees logs an error with a code. The `part` field adds the
case, such as the kind of the effect or the code of the refusal. The study of a fault says if the code of the app is
wrong.

## Context

The engine has 68 calls that turn an error into a refusal with free text and no code. A failed effect goes to the
windows as a toast and to the log as a warning without a code. So a failed checkpoint, worktree, restore, forge call or
language server call never reaches the Faults page or the maintainer.

## Decision

- A refusal for a failure always has a code, such as `forge.offline` or `git.worktree`.
- The engine logs the error once, with its code, where an effect or a query ends.
- An error with a code becomes a fault. The Faults page and the maintainer see it.
- The `rules` check refuses a failure without a code.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| Free text | Fast to write | No count, no fault, no search | Refused |
| A code for each failure | Faults, counts and search by code | A code to choose at each call | Chosen |

## Result

The maintainer sees each failed effect with its code and its place in the code. A failure with its cause outside the app,
such as a folder that moved, goes to its own group on the Faults page, with what the user can do.
