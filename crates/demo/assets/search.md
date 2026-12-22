---
title: Search node
owner: nodes
tags: [search, pages]
---

# Search node

The node reads a question and gives the pages that answer it. See [the steps](#the-steps), the
[code](db.ts#L12) or the [rules](../CLAUDE.md).

> [!NOTE]
> A page is in many parts. The node gives the whole page.

## The steps

```mermaid
flowchart LR
  A[Question] --> B[Embed]
  B --> C{Near parts?}
  C -->|yes| D[(Pages)]
  C -->|no| E[No answer]
  D --> F[Build the page]
```

| Step | Time | Fails when |
|---|---:|---|
| Embed | 120 ms | the model has no key |
| Find | 40 ms | the table is empty |
| Build | 15 ms | a part is missing |

<details>
<summary>Run the tests</summary>

```bash
npm test -- search
```

</details>

## Limits

1. A question has at most 2,000 letters.
2. An answer has at most `limit` pages.

![Coverage](https://img.example.com/coverage.svg)

## Later

- [x] Give the whole page
- [ ] Order the pages by date
- [ ] Read a file of many megabytes without a copy

The last part of the text is long enough to scroll.

### Keys

The key of the model is in the credentials of the node. A key that ends stops the node, and the error says which one.

### Tables

A table has one row for each part. The node never changes a table.
