# Releases start by hand

Decided on 2026-12-20. Built.

## Context

Each push on `main` made a release, and the installed apps took it in the next 6 hours. Small pushes, for example a
document or a test, then reached each user. The person who makes the app wants to choose when a version goes out.

## Decision

- **Two workflows.** `checks` runs the lint and the tests on each push on `main` and on each pull request. `release`
  runs only by hand, from `main`.
- **Checks by default.** `release` calls `checks`, then publishes the draft when they pass. The input `checks` turns
  them off, for a release that cannot wait for them.
- **A number from the time.** A release takes the number `<year>.<month>.<day>.<hour><minute>`, in UTC. The run
  counter belongs to one workflow, so the first runs of `release` gave numbers below the last release of `main`.

## Result

- A release without the checks has no proof that it opens the data of the last release. Turn them off only for a
  change that keeps the stored types and the settings.
- The changelog groups the entries by day. The entries of a day go out with the first release after them.
