---
name: add-screen
description: Add or change a screen, a panel, an overlay or a page of the app. Use it before you write code in crates/window.
---

# Add a screen

1. Read [docs/design-system.md](../../../docs/design-system.md).
2. Look at the picture of the screen if there is one. Note the sizes and the texts.
3. Put the state of the screen in a struct with `Render`. Subscribe to the `News` that touch it, and to no other.
4. Compute rows and texts when the news arrive. `render` only draws them.
5. If the screen needs data that the replica does not have, add a `Query` to `protocol` and its answer to `demo`.
6. Add the action that opens it to `go.rs`, and its key to `keys.rs`.
7. Add the screen to `screens`, then run `./dev shot <screen> out.png` and `./dev shot <screen> light.png --light`.
8. Open the two images. Compare them with the picture and correct the differences.
9. Write a test in `crates/window/tests/behavior` for its clicks and keys. Add its module to `main.rs`. Read the command that the screen sends.
10. If it has a list that can grow, add it to `frames.rs`.
11. Run `./dev images`, then `./dev check`.
