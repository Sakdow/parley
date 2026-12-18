# The product has a name

Decided on 2026-12-18. Built. This decision changes the folders of [008](008-no-product-name.md).

## Context

The user chose the name Parley and its mark. Two voices send waves to each other. The user is on the left and Claude
is on the right. Their far waves cross in the middle.

Before this decision, the folders, the keyring entry and the notifications had the name `ide`. That name did not tell
which program writes the folders.

## Decision

- The interface takes the name from `ui::PRODUCT`. A build for development shows "Parley Dev", an amber line at the
  top of the window and a DEV badge.
- The folders, the keyring entry, the id for the desktop and the notifications take the name from `link::FOLDER`. A
  build for development has the id `parley-dev`, so the two builds install side by side.
- At start, the window and the engine move the folders that have the other name to `parley`. The engine moves the token
  of the forge in the keyring.
- A wait shows the waves of the mark. The graphics card animates them, so a wait causes no render of the page.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| Keep `ide` on the disk | Nothing moves | The folder does not tell which program writes it | Refused |
| Name the folders `parley` and move the others at start | One name everywhere | One move at the first start | Chosen |

## Result

- The threads, the settings and the token of the user stay after the change of name.
- The `rules` check refuses the name in the source, except in `ui::PRODUCT`, in `link::FOLDER` and in the demo.
- `packaging/linux` has the icons and the entries for the launcher. `./dev install` puts them in place.
