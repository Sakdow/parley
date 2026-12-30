# Experimental releases before the ones for everyone

Decided on 2026-12-30. Built.

## Context

A release reaches each user in the next 6 hours. The person who makes the app wants to use a large change for some days
before the others get it, with the real data and the real update.

## Decision

- **Two kinds of release, one order.** An experimental release is a prerelease of GitHub. Both kinds take their number
  from the time of the build, so a higher number is always newer.
- **A choice in the settings.** `update.experimental` is off by default. With it, the engine takes the highest number of
  the two kinds. Without it, the engine asks GitHub for the latest release, which is never a prerelease.
- **A promotion, not a second build.** The workflow `promote` turns the prerelease into the latest release. The archive
  that the others get is the one that was in use.
- **From any branch.** An experimental release can start from a branch. A release for everyone starts from `main`, or
  from a promotion.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| Prereleases of GitHub and a setting | The apps that exist already ignore them | None found | Chosen |
| A suffix in the number, such as `-beta.1` | The number tells the kind | A promotion needs another build, and the older apps do not read the number | Refused |
| A second app, such as Parley Dev | Both versions side by side | It does not update itself, and one engine at a time has the data | Refused |

## Result

- A user who turns the choice off keeps the experimental version until a newer one comes for everyone.
- An app from before this setting never sees an experimental release. Its first one is an install by hand.
