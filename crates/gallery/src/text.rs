//! The Markdown of the app: every kind of block that a message or a file can have.

use ui::prelude::*;

const PAGE: &str = r#"# Architecture

The app is **two programs**. The window shows the work and the engine owns the `claude` processes. A crash of a window stops no thread. See the [decisions](decisions/).

## The path of a command

```mermaid
flowchart LR
  W[Window] -->|command| E{Engine}
  E -->|effect| C([claude])
  E --> G[(git)]
  E --> S[(store)]
  C -->|stream| E
  E -->|news| W
```

> [!NOTE]
> The window never waits for the engine. It draws its replica.

### Limits

| Setting | What it does | Default |
|---|---|--:|
| `memory.window` | The most memory that the window can take | 1 GB |
| `files.largest` | The largest file that the editor opens | 20 MB |

```rust
pub async fn open(repo: &Repo, path: &str) -> Result<FileText> {
    let text = repo.read(path).await?; // the engine reads, the window draws
    Ok(FileText::new(text))
}
```

#### Steps

1. Read the file
2. Draw the preview
   - in the panel
   - in a message

- [x] The engine reads the file
- [ ] The window draws the preview

> [!WARNING]
> A migration must keep the last release able to start.

> A quote of a person, on one line.

---

The last line, ***strong and slanted***, ~~old~~.
"#;

const BROKEN: &str = "```mermaid\nflowchart LR\n  A[Window] --> B[Engine\n  B --> C\n```";

pub fn page(cx: &App) -> Div {
    div().type_message().child(markdown("text-page", PAGE, cx)).child(markdown("text-broken", BROKEN, cx))
}
