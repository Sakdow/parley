# The app asks the forge for new pull requests

## Context

The user wants a notification when a pull request arrives. A forge calls a webhook with HTTP, and a desktop computer has no address.

## Decision

The engine asks the forge each minute for the pull requests that wait for a review and for those of the user.

## Options

| Option | Delay | To install | Choice |
|---|---|---|---|
| The engine asks each minute | 1 minute | A token | Chosen |
| A webhook to a relay server | Some seconds | A relay to maintain | Later, if 1 minute is too long |
| A webhook to the computer | Some seconds | An open port | Refused |

## Result

[017](017-closing-the-last-window-stops-the-work.md) changes the first point: without a window, nothing reads the forge.

- The notification arrives also when no window is open.
- A review with the verdict "comment" does not remove the request on the forge. The app remembers the reviews that the user sent.
- The `Forge` trait of the `review` crate hides Gitea, so another forge needs only a second implementation.
