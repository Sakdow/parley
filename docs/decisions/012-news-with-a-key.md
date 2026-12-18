# News with a key

Decided on 2026-12-17. Not built yet.

## Context

When the replica applies a change, it tells the views what changed. Many changes give the same broad news: thread,
decision, repository, settings, fault, limits, repository status and Claude state. Each thread view takes this news as
its own. It builds its parts again over all its turns, and it counts its messages again.

- The hidden views in the cache of 8 panes do this work too.
- A turn changes its thread for its activity and its context fill.
- One live text gives two news, so the view builds twice.
- The engine sends the live text of all threads and all terminal frames to each window.

The target is a frame in 6.9 ms.

## Decision

Each news has a key, and a view says which keys it reads.

- Keys: title and state of a thread, content of a thread, decisions of a thread, repository, limits, settings.
- The client keeps a map from key to views, and it wakes only these views.
- A hidden view marks itself as out of date. It builds again when it shows.
- The replica keeps the counts up to date as it applies the changes.
- Each window tells the engine the threads and the terminals that it shows. The engine sends only their live data.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| One broad news | Simple | Each change wakes every view | Refused |
| News with a key | A change wakes only the views that read it | A view must declare its keys | Chosen |
| A view compares the data before it builds | No key to declare | The compare costs as much as the build on a long thread | Refused |

## Result

A frame test changes the limits during a long thread. No thread view builds again.
