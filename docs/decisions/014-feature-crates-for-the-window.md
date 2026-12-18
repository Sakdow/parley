# Feature crates for the window

Decided on 2026-12-17. Not built yet.

## Context

The window crate has 35,388 lines in 150 files. This is 39 % of the code. One change in a pane builds all the window
again. The coupling is low: the panel uses the client, the words, the keys and the navigation, and almost nothing else.

## Decision

The window splits in three levels.

| Level | Crates | Holds |
|---|---|---|
| Kit | `window-kit` | client, navigation, keys, words |
| Features | `pane-code`, `pane-pull`, `pane-terminal`, `overlays`, `pages` | one area of the screen each |
| Window | `window` | shell, sidebar, screens, `main` |

- A feature crate never uses another feature crate. It goes to another area only through the navigation.
- The replica moves to its own crate. A change of a replica query then does not build the engine, the store and the
  core again.
- The layer check of `rules` refuses a link between two feature crates.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| One window crate | No crate to declare | Each change builds 35,000 lines | Refused |
| One crate for each pane | Short builds | Many small crates with the same imports | Refused |
| Kit, features and window | Short builds, clear rules | Some public functions in the kit | Chosen |

## Result

A change in the pull request pane builds only its crate and the window crate.
