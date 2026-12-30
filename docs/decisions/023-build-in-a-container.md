# A build in a container of Ubuntu 24.04

Decided on 2026-12-30. Built.

## Context

A program needs a glibc at least as new as the one of its build, so the system of the build decides who can open the
app. The CI built on the runner `ubuntu-22.04`. GitHub removes this runner on 2027-04-17, and a job already waits a long
time for one. A build on the newest runner would leave out more users at each change of GitHub.

## Decision

- **An image in the repository.** `packaging/build/Dockerfile` describes the system: Ubuntu 24.04, the native libraries,
  the software driver of Mesa and the tools of the lint and of the tests.
- **One command for the CI and for a computer.** `./dev inside <command>` runs a command of `./dev` in this image. The
  workflows use it for the lint, the tests and the archive.
- **Any runner.** The workflows take `ubuntu-latest`. A new runner changes neither the glibc nor the driver.
- **Ubuntu 24.04 is the oldest system.** The app needs glibc 2.39. No known user has an older system.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| A container of Ubuntu 24.04 | The same system on GitHub and on a computer, and no wait | Ubuntu 22.04 cannot open the app | Chosen |
| A container of Ubuntu 22.04 | One more system | Its support ends in April 2027 | Refused |
| The runner `ubuntu-24.04` | Nothing to maintain | GitHub removes it one day, as this one | Refused |
| The key `container` of the workflow | No command to write | The steps run as root, so the tests of the rights of a file fail, and a computer cannot run it | Refused |

## Result

- A user on Ubuntu 22.04 who takes this version cannot open it, and the app cannot go back alone: the system refuses the
  window before the trial of the new version starts. The user puts the link `current` back by hand.
- To support a newer system only, change the first line of the image and the table of the README.
