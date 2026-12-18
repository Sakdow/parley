# GPUI for the interface

## Context

The target is a frame in 6.9 ms, for 144 Hz. Long lists, a code editor and terminals are on the screen at the same time.

## Decision

The window uses GPUI and the component library GPUI Kit, with exact versions. Only the crates `ui`, `stage`, `gallery` and `window` know GPUI.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| GPUI and GPUI Kit | Draws on the graphics card. It has a code editor and virtual lists. Apache 2.0 license | Not yet at version 1.0 for GPUI | Chosen |
| The editor of Zed | All the functions of an editor | Not a library. Its GPL license applies to the app | Fallback |
| A web view | Many components exist | A frame in 6.9 ms is not sure on large lists | Refused |

## Result

- An update of GPUI has a branch of its own.
- No business rule is in the window, so a change of library touches no other crate.
