---
paths: ["crates/window/**", "crates/ui/**", "crates/gallery/**"]
---

# Interface code

- The pictures of the screens are the reference: sizes, texts and order. Look at the result beside the picture.
- Use only the components and the tokens of `ui`. If a part is missing, add it to `ui` and to the gallery.
- `render` has 6.9 ms. Do the work when the data arrives, keep the result, then draw it.
- A list that can grow is a virtual list.
- A view reads `cx.replica()` and sends `cx.command(..)`. It never knows another view: it dispatches an action of `go`.
- Each click has a key if the action is frequent. The key shows beside the action.
- The text of the user is in French. `words.rs` has the dates, the durations and the sizes.
- The orange means that something waits for the user. Nothing else is orange.
