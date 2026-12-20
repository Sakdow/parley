# Quality only tightens

Decided on 2026-12-19. The state of each part is in its table or its list.

## Context

The interface changes each week, and the agent providers, Git and the forge will change too. The checks of today miss
whole classes of defects:

| Gap | Fact |
|---|---|
| Display | Only 19 screens had a test of their look. No test opened all the named screens or a small window |
| Crash | No test clicks at random. No property test on the rules of `core`. No fuzz test on the parsers |
| Speed | The frame tests check their budget only in a release build. Nothing ran them |
| Detection | A slow frame, a slow start or a slow query never becomes a fault. The engine reads the crash files of the window only when it starts |
| Interface code | The window crate has 1034 raw `div()`, the `ui` crate 124. A change of the look touches many screens |
| Providers | `core` names `ClaudeFact` 29 times. The engine calls the `git` crate 36 times and holds a `Gitea`, not a `Forge` |

On their first run, the property test of `core` found a session that started the turn of another thread, and the count
of the calls that can stop a program gave 498 in 110 files. The layout test found 165 defects. At 960 points, the side
panel kept a width that the window did not have, so most of its buttons went out on the right.

## Decision

Each gate is a ratchet. It starts with the list of the defects of today. A new defect fails the check. A corrected
defect must leave the list. So the numbers only go down, and a gate can start before all its defects are corrected.

### 1. Catch the defects before a release

| Check | What it finds | State |
|---|---|---|
| Layout of each screen, at two widths | A button out of the window or out of its holder, a screen that stops | Built. The list is empty |
| Random clicks and keys on each screen, with a fixed seed | A panic of a screen | Built |
| Properties of `core` | A command sequence that breaks a rule, such as a waiting message with a step | Built |
| Random input on the parsers | A stream line of Claude Code or a diff that stops the engine | Built |
| Clippy against crashes | `expect`, `panic!` and indexing outside the tests, with a list that only gets shorter | Built |
| Coverage and mutants of `core` | Rules that no test reaches, tests that accept a wrong rule | Built, as commands |

### 2. Fail when the app gets slower

The CI is free and slow, so it runs only the lint and the debug tests. The heavy checks run on the computer. The agent
runs `./dev check` once, at the end of its conversation, and the `pre-push` hook runs it before a push, unless the
same sources passed.

| Check | State |
|---|---|
| `./dev bench` runs the timing tests in a release build, one at a time. `./dev check` includes it | Built |
| `./dev bench` measures the first page of the window, and a thread of 1,000 turns: the change to it, its scroll and the memory that the window keeps for it. Each one has a budget | Built. The gate opens no window on the screen, so `./dev startup` stays the measure of the whole start |

### 3. Know about a defect within minutes

| Detection | State |
|---|---|
| A frame over its limit becomes the fault `window.slow_frame`, with the page. At most one a minute for a page | Built |
| A slow start and a slow query become faults | Built |
| A window process that leaves with open windows is a fault at once, with its crash report if it has one | Built |
| Each fault keeps the first version that showed it. The Faults page marks what this version brings | Built |
| Each process keeps the times of its versions. An operation slower than in the version before is a fault | Built |
| Each correction of a fault comes with a test that fails without it. The maintainer prompt asks for it | Built |

### 4. An interface that can change fast

| Rule | State |
|---|---|
| A screen is a pure model, built from the replica and the local state, plus `ui` parts. The model has unit tests without a GPU, as `thread/pieces.rs` does | Started |
| The rule `div` counts the raw `div()` of each file of the window crate. The count can only go down | Built. 1120 in 84 files on 2026-12-20 |
| A new widget goes first into `ui` and into the gallery, with its states: rest, hover, long text, narrow | The message of the rule `div` asks for it |

### 5. Providers behind a seam

| Seam | First version | Next | State |
|---|---|---|---|
| `Agent`: start, send, stop, resume, health | Claude Code | Another agent program | Started. `core` reads an `AgentFact`. The engine holds a `claude::Session` |
| `Repo`: the Git operations of the engine | The `git` program | `gix` for the reads | To build. The engine calls the `git` crate 37 times |
| `Forge`: pull requests, reviews, checks | Gitea | GitHub | Built. The engine holds the `Forge` that `review::connect` gives |

`core` and `protocol` use neutral names, such as `AgentFact`. Stored names keep their serde names (decision
[019](019-two-apps-share-the-data.md)). One contract suite runs against each version of a seam and against its fake.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| Correct all the defects, then add the gate | A clean start | The gate waits weeks, and new defects come in meanwhile | Refused |
| A gate with a list of known defects | It stops new defects today | A list to keep | Chosen |
| Image tests for all the screens | They see each pixel | Large files, and a change of a token fails hundreds of images | Refused. Images stay for the main screens |

## Result

A new display defect, crash or slowdown fails `./dev check` before a push. One that passes it becomes a fault on the
computer of the user, with its version, and the maintainer corrects it with a test.
