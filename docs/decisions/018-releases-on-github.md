# Releases on GitHub, and an app that updates itself

Decided on 2026-12-18. Built. Decision [021](021-releases-start-by-hand.md) replaces the release on each push and
the run in the number. Decision [023](023-build-in-a-container.md) replaces the system of the build.

## Context

A few colleagues use the app, all on Linux. The person who makes the app wants almost no setup. For the users, an
update must need no action.

## Decision

- **One CI on GitHub Actions.** Each push on `main` runs the lint and the tests. At the same time, it builds the archive
  and puts it in a draft release. If the checks pass, the draft becomes the latest release. If they fail, the CI
  deletes the draft. The CI uses the token of the run, so there is no secret to set.
- **A number from the date.** A release is `<year>.<month>.<day>.<run>`. Nobody chooses a version, and each build has
  its own number. A build without this number never updates itself.
- **A build on Ubuntu 22.04.** A program needs a glibc at least as new as the one of its build. The oldest runner gives
  the largest number of systems.
- **One archive.** It has the two programs without their debug data, the installer, the launcher and the icons. It
  has a `.sha256` file beside it.
- **Versions side by side.** The installer and the engine put each version in its own folder, and a link `current`
  shows the version that the launcher opens. The engine of an installed app looks at the latest release every 6 hours.
  It downloads the archive, checks the sum and moves the link. The next launch opens the new version.
- **A copy before a migration.** The store copies the database before it changes its schema.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| GitHub releases and an update in the engine | No server, no secret, the same code for a public or a private repository | The first install is a download by hand | Chosen |
| Gitea releases | The code stays in the company | The download of a private asset with a token is not sure | Refused |
| Flatpak or Snap | Updates by the system | Their isolation blocks the repositories, `claude` and the keyring | Refused |
| AppImage | One file | No update without another tool, and it needs FUSE | Refused |
| `.deb` package | Known by Ubuntu | Root for each update, and a repository of packages to keep | Refused |
| A build from the sources on each computer | Always the last code | Rust and the libraries on each computer, and long builds | Refused |

## Result

- A private repository needs a GitHub token on each computer. The engine asks the GitHub CLI for it.
- A colleague on another system than Linux cannot use the app yet.
- If a new version does not start, the user can move the link `current` back to the folder of the older version.
