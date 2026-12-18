---
name: add-component
description: Add or change a part of the design system (button, field, row, token, icon). Use it when two screens need the same thing, or when a screen needs a color or a size that does not exist.
---

# Add a component

1. Look in `crates/ui/src/parts` and in the gallery. A small option on a part that exists is better than a new part.
2. Write the part in `crates/ui/src/parts`. It takes its colors from `cx.colors()` and its sizes from `size`.
3. Give it all its states: rest, hover, focus, pressed, disabled, and wait if it starts work.
4. Give it a role and a name for a screen reader (`role`, `aria_label`).
5. Export it in `parts/mod.rs` and in the `prelude`.
6. Add each state to `crates/gallery/src/main.rs`.
7. Run `./dev gallery`, in dark and in light.
8. Add a line to the table of [docs/design-system.md](../../../docs/design-system.md).
