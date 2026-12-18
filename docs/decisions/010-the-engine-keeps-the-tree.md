# The engine keeps the tree of each repository

Decided on 2026-12-17. Built: the context tree of each repository. Not built yet: the inventory, the skill
counts and one task for each repository.

## Context

Some queries read the whole repository again at each call.

- A tree query for one folder also reads the marks. The marks walk all the repository, up to 200,000 entries.
- The equipment query walks each repository of the workspace. It also parses the tracker file of every thread.
- A thread view asks for the equipment when it opens and at each turn end. The composer and the tray ask too.

On a repository of 150,000 files, a walk takes 200 to 570 ms. A query that waits for it makes the thread page wait too.

Four walkers exist: search, context, graph and git. Their rules are not the same, and two of them must stay apart.

| Walker | Follows | Nested repository |
|---|---|---|
| Search | Git: each ignore file, `info/exclude`, the global file | Skipped, as Git does |
| Context | Claude Code, which reads the rules of each folder that it works in | Read |

So one list for both would change the rules that Claude gets in a repository that holds other repositories.

## Decision

The engine keeps the result of each walk in memory, and it walks again only when the result can be different.

- The engine keeps the context tree of each repository that a workspace holds.
- A watcher event of the repository clears this tree. The next query walks again.
- The watcher does not follow a nested repository. So a tree also expires after a time in the settings.
- The engine keeps the inventory of each workspace. A new tree or a change of a `.claude` folder of the user clears it.
- The engine counts the uses of each skill when a tracker file changes, not when a window asks.
- One task follows each repository. A new event replaces the events that wait. The status waits for a quiet moment.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| A walk for each query | Always exact | 200 to 570 ms for each query on a large repository | Refused |
| One list for all the walkers | One set of rules | Changes the rules that Claude gets | Refused |
| Each walker, with a result that the watcher clears | Same rules, read in memory | A nested repository waits for the expiry | Chosen |

## Result

A test with 150,000 files: after the first walk, a tree query and an equipment query answer in less than 20 ms.
