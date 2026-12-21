# Mockups

Each new feature starts as a mockup, one screen for each feature. The mockups are artifacts on claude.ai. Only the owner
can open them, so the repository keeps their links and not their content.

| Artifact | What it holds | State |
|---|---|---|
| [Spec](https://claude.ai/artifact/NZsgHrUGyJBEkNniRSqQss) | The product spec of the whole app | Reference |
| [Screens](https://claude.ai/artifact/KhSNs4pV5GEZbYhtiU5KtX) | The clickable screens of the whole app | Built |
| [Logo](https://claude.ai/artifact/CLvPbncuvAFVpACT4yTYtM) | The mark with two waves, the icons and the mark of the dev build | Built |
| [Chat](https://claude.ai/artifact/8rB4s7HH3vvwCfUgvAxRYK) | The screens of a thread: messages, steps, decisions, the message box | Built |
| [PR and Code panels](https://claude.ai/artifact/FYhfXrUvEpzTvLQb67U6s8) | The PR panel (Info, Files, Comments, Map), the Code panel (Uncommitted, Whole thread) and the mark hues | Built |
| [Workspace marks](https://claude.ai/artifact/Nwzc3jww6xRJLyAVmfN7XS) | A hue, a generated art band and an emblem for each workspace, with their settings | Built |
| [Review](https://claude.ai/artifact/Pqawr7WBW2snU7iE5N82W2) | The review: start, the passes at work, the result with its verdict, the second pass after a push, the prompt and its tools | To build |
| [Agent teams](https://claude.ai/artifact/8zXAyZPhDY7im9nuf9F27p) | Three ways to follow a team of agents (a card, a feed, a board), the messages between agents, the debrief at the end, the team tools and the tests to run first | Exploration |
| [Send a review in one go](https://claude.ai/artifact/Q99ZKrwkdnjKkVz6pZa3n8) | One review on the forge for a pass: cards without Send, one bar that counts, "Check and send" with what leaves, the states of the bar, the second round after a push | Built, without the state of a forge that does not answer |
| [Subagents at work](https://claude.ai/artifact/PanhbMVW6iSmRPCt2DimUk) | Second take: three roles (the subagents, the user, Claude the master) and the tools that give steps and early returns within a budget. The thread row in the thread list shows the count of subagents and unrolls them, each with its step and its context. A subagent that asks moves the thread to Your turn. In the thread, a group unrolls each subagent and its steps. The Subagents tab of the panel lists them on the left and shows the work of one on the right. The page « The side, three ways » replaces the panel: Lens (the side shows what you point at in the thread), Stage (one thing in the whole place, the thread as a bar), Strip (each thing opens a column). Each way says how the side appears, takes a thing and leaves, and the pick is Lens with Stage as its full size. The first take stays on its own page. The page « The chat, redesigned » makes the thread quiet: your message as a bubble, Claude's text at 15 px in a 720 px column, each tool on one plain line, steps in a row as one sentence, a finished turn folded behind « Worked for », the report as a checklist, and the changes of a turn as one line of files whose diff opens in the panel. The boards AgentsWork and AgentsOne put the team in the panel: a line in the thread, the list of agents, then one agent with its task, its steps and what it found. Row 3 of that page puts a pull request in the lens: one page of sections (Review, Files, Comments, Description) in place of the sub-tabs, a row opens its own page, Back comes back to the sections, and one bar at the bottom sends the review | Lens, chat, team and team tools built. The sections of a pull request to build |

When a mockup changes the design, the change goes in [design-system.md](design-system.md) too. The code follows the
design system, and the mockup only shows the intent.
