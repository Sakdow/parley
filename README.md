<p align="center"><img src="packaging/linux/parley.svg" width="112" alt=""></p>

<h1 align="center">Parley</h1>

<p align="center">A desktop app for Claude Code</p>

A native app in Rust that replaces an editor for work with Claude Code. The conversation is in the center. The code and the
pull requests come beside it.

- **Threads that survive a crash.** An engine owns the `claude` processes. If a window crashes, the work continues.
- **Reviews.** A pull request arrives. Claude checks it against your intent, proves each point, and you choose the
  messages to send.
- **Code.** Explorer, editor, language servers, tests, debugger and delivery.
- **144 Hz.** A frame has 6.9 ms, and the tests measure it.

## Install

You need these on your computer:

| What | Note |
|---|---|
| Linux x86_64 with a desktop | Ubuntu 24.04 or newer, or a system with glibc 2.39 or newer |
| A Vulkan graphics driver | The Mesa drivers of your system have one |
| Git | |
| [Claude Code](https://claude.com/claude-code) | The `claude` command works in a terminal, and you are logged in |

Then do these steps:

1. Download `linux-x86_64.tar.gz` and `linux-x86_64.tar.gz.sha256` from the [latest release](../../releases/latest).
2. Make sure that the archive is complete. Then unpack it and run the installer:

   ```bash
   (cd ~/Downloads && sha256sum -c linux-x86_64.tar.gz.sha256)
   mkdir -p ~/parley-setup
   tar -xzf ~/Downloads/linux-x86_64.tar.gz -C ~/parley-setup
   ~/parley-setup/install
   ```

   If `sha256sum` does not write `OK`, download the archive again.

3. Open Parley from the applications of your desktop.
4. Delete `~/parley-setup`. You do not need it any more.

## Updates

Parley updates itself. You have nothing to do.

- Every 6 hours, the app looks for a new release. It downloads it in the background and checks its SHA-256.
- The new version opens at the next launch. When you close the last window, Parley stops after 30 seconds.
- **Settings > About** shows your version, and the version that waits for the next launch.
- **Settings > About > Experimental versions** gives you the new versions before the other users. They can have faults.
  If you turn it off, you keep your version until a newer one comes for everyone.

If the repository is private, the app needs a GitHub token to see the releases. It asks the GitHub CLI for it, so log in
once:

```bash
gh auth login
```

To stop the updates, set `update.check_hours` to `0` in the settings.

## Where Parley keeps its files

| What | Folder |
|---|---|
| The programs, one folder for each version | `~/.local/share/parley/versions` |
| The link to the version that the launcher opens | `~/.local/share/parley/current` |
| Your settings and your texts | `~/.config/parley` |
| The threads, the logs and the traces | `~/.local/state/parley` |

Before a new version changes the database, the app keeps a copy of it beside the database, as `state-v<number>.db`.

## Remove Parley

Close Parley, then run:

```bash
~/.local/share/parley/current/install --remove
```

Your settings and your threads stay. To delete them too, delete `~/.config/parley` and `~/.local/state/parley`.

## Develop

You need Linux, [Rust](https://rustup.rs), Git and Claude Code. Rustup installs the right version of Rust by itself.

```bash
./dev setup    # the tools, the links to the native libraries, the Git hook
./dev run      # builds the app and opens it
./dev check    # the lint and all the tests. Run it before a push
```

| Command | What it does |
|---|---|
| `./dev demo` | Opens the app on false data, without Claude Code and without a change on the computer |
| `./dev install` | Installs a build of your sources as Parley Dev, beside Parley. Both use the same settings and threads. Parley Dev does not update itself |
| `./dev inside <command>` | Runs a command of `./dev` on the system that builds a release, with Docker |
| `./dev package` | Makes the archive of a release in `target/package`, as the CI does |
| `./dev` | Lists all the commands |

The app is not tested on macOS yet.

### Parley Dev and Parley

Parley Dev has its own mark and its own entry in the dock. It uses your real threads and settings. One app at a time
works on them:

- The app that you open last takes the data. The other app ends its turns that run, then stops.
- The windows of the other app say which app took the data. Click "Take over here" to take it back.
- When you close one app, the other one takes the data back by itself.

The two apps can be two versions. A new build keeps the fields and the settings that it does not know, and the CI checks
that the last release opens the data of each new build. The rules for a change of the data are in
[CLAUDE.md](CLAUDE.md).

To remove Parley Dev, close it, then run `~/.local/share/parley-dev/current/install --remove`. Parley and your data
stay.

## Release

A release starts by hand, from `main`. You have nothing to set up: the CI uses the token that GitHub gives to each run.

```bash
gh workflow run release.yml                 # with the lint and the tests
gh workflow run release.yml -f checks=false # without them
```

An experimental release goes only to the apps with **Settings > About > Experimental versions**. It can start from
another branch:

```bash
gh workflow run release.yml -f experimental=true                         # from main
gh workflow run release.yml -f experimental=true --ref <branch>          # from a branch
gh workflow run promote.yml                                              # gives the last one to everyone
gh workflow run promote.yml -f version=<year>.<month>.<day>.<hour><minute>
```

`promote` builds nothing. The release keeps its archive and its number, so the apps that have it already do not take it
again.

You can also click **Run workflow** on the page of the workflow `release` in the Actions tab. The workflow is in
[.github/workflows/release.yml](.github/workflows/release.yml). It does these steps:

1. It runs the lint and the tests on Ubuntu 24.04, unless you turn off `checks`. One test opens the data of the new
   build with the last release.
2. At the same time, it builds the archive and puts it in a draft release.
3. If the checks pass, or if you turned them off, the draft becomes the latest release. If they fail, the CI deletes
   the draft.

CAUTION: A release without the checks has no proof that it opens the data of the last release. Turn them off only for
a release that does not change a stored type or a setting.

The installed apps then take the release by themselves. A release has the number `<year>.<month>.<day>.<hour><minute>`, in
UTC, for example `2026.12.18.2105`.

Each push on `main` and each pull request run the lint and the tests, in [checks.yml](.github/workflows/checks.yml).
If a test of the screens fails, download the `images` artifact of the run. The pixels that differ are red.

## Documents

| Document | Read it to know |
|---|---|
| [product.md](docs/product.md) | What the app does and what it refuses to do |
| [architecture.md](docs/architecture.md) | The processes, the crates and the rules between them |
| [configuration.md](docs/configuration.md) | Each setting, its default and what it changes |
| [design-system.md](docs/design-system.md) | How to write a screen |
| [performance.md](docs/performance.md) | The targets of speed and memory, and how to measure them |
| [observability.md](docs/observability.md) | How to find an error or a slow operation |
| [testing.md](docs/testing.md) | Which test to write, and the false programs |
| [linters.md](docs/linters.md) | The tools that block a change, and how to add a rule |
| [decisions](docs/decisions) | Why the large choices are what they are |

## The mark

Two voices send waves to each other: you on the left, Claude on the right. Their waves cross in the middle. A wait in
the app shows the same waves.
