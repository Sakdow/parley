# The state keeps what is alive

Decided on 2026-12-17. Not built yet.

## Context

The engine loads all its objects into memory when it starts: every thread, every pull request with its body, and every
message, delivery and fault. Each snapshot sends all of them to each window.

The core never deletes a pull request or a fault. It deletes a thread only with its workspace. So the memory, the start
time and the snapshot grow each day. This breaks the rule that each kind of data has a maximum age.

## Decision

The state in memory holds the objects that are alive: the threads that are not archived, the open pull requests and the
open faults. The rest stays in the database, and a paged query reads it.

- The ages are in the settings, with the other limits.
- The core applies the ages when a minute passes, with a change that deletes or archives the object.
- A snapshot sends only the objects that are alive.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| All in memory | Simple reads | Grows without end | Refused |
| Objects that are alive in memory, the rest on request | Fixed memory, fast start | Old objects need a query | Chosen |
| Nothing in memory | Lowest memory | The core is no longer pure | Refused |

## Result

- A test with 5,000 threads and 2,000 pull requests measures the start time, the size of a snapshot and the memory.
- The engine stays under 150 MB with 10 open threads, whatever the age of the database.
