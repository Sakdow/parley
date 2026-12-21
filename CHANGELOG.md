# Changelog

A release starts by hand and takes the number `vYYYY.MM.DD.HHMM` from the UTC time of its build. The entries of a
day ship in the first release after them. The newest day comes first.

## 2026-12-21

### Added

- **Change look** in the list of workspaces, under the band at the top of the sidebar. It changes the hue, the drawing,
  the emblem and the top line in place, and the band shows each change. "Name and repos" opens the settings.
- **Workspace pictures.** "Image…" puts a picture of the user in the band or in the emblem: PNG, JPEG, GIF, WebP, BMP
  or SVG, up to 16 MB. Zoom and Move frame it to the point, and Shift moves it by ten. The app keeps its own copy.
- **Start from scratch** in the "Start review" dialog, after a first pass. Claude starts a new conversation, and its
  drafts and its general comment go. Sent messages and your own drafts stay.
- **Claude can withdraw a point.** When a point of a review no longer holds, Claude asks to remove it and says why.
  The point goes only when you click "Remove".
- **Claude can rewrite a point.** When a point holds but its text is wrong, Claude puts its new text in it. If you
  changed the text of the point, Claude asks first, and "Keep mine" keeps your text.
- **Paste an image** in the message box with Ctrl+V. The image goes with the message as a file.
- **An update that does not start is undone.** If a new version fails to start two times in a row, the app opens the
  version before it again and says "Update undone". Its database comes back if the new version changed it for good.
  The updates then skip that version until you click "Try again" in Settings, About.

### Changed

- **Reviews in passes.** "Start review" asks what must hold after the pull request and where to look first. Claude
  then runs one pass in a throwaway copy, says how it knows each point, and proposes a verdict with its reason.
- **The points of a review are lines of its conversation**, where Claude writes them, with their state now. The list
  of all the points at the end of the conversation is gone.
- **A thread that you start opens without the side panel.** The panel opens when you ask for it.
- **A review leaves in one go.** The comment cards no longer have "Send". "Check and send" opens the new Review tab:
  the verdict that Claude proposes, the general comment, and each comment with a box that leaves it out or puts it
  back. "Send review" sends all of it as one Gitea review. Ctrl+Shift+Enter checks, then sends.
- On a comment card, "Ignore" is now "Leave out" and "Restore" is "Put back".
- **Switches read at a glance.** On is filled and bright, off is an empty outline.
- **The bar of Claude's context** gives each source its own hue, the same before its name. The conversation keeps the
  color of the text.

### Removed

- **Review objectives**, with the settings `review.objective` and `review.hidden` and the text of one review in the
  launch dialog. A draft that waited outside its objective is discarded.
- **The line above the message box** that told what Claude does now. The button of the plan is next to "Context",
  under the message box.
- **Send for one comment.** A comment leaves with its review.

### Fixed

- **App errors** no longer list a failure that comes from your computer: a repository folder that moved, no Claude
  Code, no network or a setting to fill. The thread still shows what to do.
- A question that waits for the forge no longer counts as a slow answer of the app.
- At each start, a repository learns the first commit and the remote that it did not have when you added it. A moved
  folder and its pull requests are then found again.
- After "Restart", the new version starts without the launch variables of the old window.
- **A comment that you send stays in the Comments list**, marked as sent, until Gitea gives it back. The list reads
  the comments of Gitea again right after a send.
- When Gitea does not answer in time, the log names the request that was too slow.
- "View" on an "App fix proposed" notice no longer adds an app error.
- A thread no longer shows "Unknown Claude Code message: system.permission_check_status" while Claude Code checks
  the permission of a tool.
- The Drafts filter of a pull request counts a comment on its way to Gitea.
- Reading the limits of the plan no longer counts as a slow answer of the app. Claude Code and its API give them.
- **A study of an app error runs without the hooks of the project.** A hook, such as a check at the end of a turn,
  no longer adds app errors. A notice of Claude Code is now a warning, with its thread.
- **"This version is slower"** needs two slower runs of the version, so one run beside a heavy build proves nothing.
  It names one operation: the shortest one, closest to the cause.
- **One slow frame alone**, under twice the limit, is a warning and not an app error. The first frame of each page
  has the limit of a start.
- A second "Dismiss" of a question that is already closed does nothing, without an error.
- A message in a review whose clone is gone says that the folder of the clone does not exist. It no longer names the
  old worktree.
- The gauges of the plan and "Shorten" no longer run your hooks or start your MCP servers and connectors. Claude Code
  no longer keeps these short sessions on the disk.

### Development

- `./dev eval <name>` runs the real Claude on a text of `crates/prompts/texts` and scores its answers. The first eval
  checks the text of "Shorten". The CI runs only the tests of the checks and of the cases.
- A new rule: each way into a state has a way out, and the user sees both.

## 2026-12-20

### Added

- **Workspace signs.** Each workspace has a hue, a drawing and an emblem that come from its name. A band at the top of
  the sidebar shows them. The emblem is also before the title in the top bar, in the palette and in the list of
  workspaces. A line of 2 px in the hue runs along the top of the window. "Look", in Settings > Workspaces, changes
  the hue, the drawing and the emblem, and turns off the line.
- **Update notice.** When a new version is installed, a message tells it once. A mark then stays in the top bar until
  a restart. "Restart" opens the new version at once. The app looks for a new version 15 s after its launch.
- **Check now** in Settings > About looks for a new version at once.
- **Setup page.** At each start, the app looks for Claude Code, Git and a workspace. If one is missing, a notification
  names it and opens the page.
- **Checks in the thread.** When a delivery opens a pull request, a card under it shows the checks. "Fix with Claude"
  sends the failed checks to Claude, which corrects them without a commit and without a push.
- **Failed CI in the thread list.** A thread whose pull request fails its checks goes up to "Your turn", with
  "PR #n, CI failing".
- **Pull request panel.** It has four views: Info (the default), Files, Comments and Map. Files shows the tree of the
  folders. Comments shows the general comments, the comments on a line and the drafts, with a filter.
- **Changes of the thread.** Above the tree of the Code panel, a switch shows what is not committed, or all that the
  thread changed. The mark of Claude is on the files that a turn changed.
- **Mark hues.** Five colors mark people, repositories and file changes. A name always gets the same color.
- **Drafts.** A thread keeps the text that you did not send, also after a restart and in another window. Up in an
  empty message box gives back your last message.
- **Search in a thread.** Ctrl F finds words in your messages and in the texts of Claude.
- **Copy button** on each code block.

### Changed

- The band at the top of the sidebar opens the list of workspaces. The row at the bottom of the sidebar is gone.
- All the texts of the window are in English, and shorter.
- The main text color is softer, in the dark and the light theme.

### Fixed

- A thread of 1,000 turns keeps 26 MB in the window instead of 96 MB.
- When the memory limit stops a program, the app tells it once, with its cause. It no longer blames the system.
- The engine sends its last messages to the window before it stops.

### Development

- `./dev quick` runs the fast steps of the gate in about one minute. `./dev check --from <step>` starts at one step,
  and a step that passed on the same files does not run again.
- Ratchets count the raw `div()` calls and the calls that can stop a program. A count can go down, never up.
- `./dev bench` has budgets: the first page, a change in a thread of 1,000 turns, and the memory of that thread.
- The rule `english` refuses French in the texts that the user reads.
- [docs/mockups.md](docs/mockups.md) lists the mockup of each screen.
- This changelog. `./dev quick` and `./dev check` say when the sources changed and the changelog did not.
- A release starts by hand, with the workflow `release`. An option turns off the lint and the tests. A push on `main`
  runs only the checks. The number of a release ends with the UTC hour and minute of its build.

## 2026-12-18

### Added

- **First release.** A window and an engine in two processes, so a crash of a window stops no thread. The window has:
  - threads with Claude Code, the plan card, the changes card and the message menu (change, go back, continue in a new
    thread)
  - the Reviews page: Claude answers an objective, and you choose the messages that go to the forge
  - the Code panel: explorer, editor, language servers, tests, debugger, terminal and delivery
  - the use of the 5-hour and week limits, the context line and the tray of what Claude knows
  - the maintainer mode, where Claude studies the errors of the app and proposes a correction
  - updates from the GitHub releases
- **Parley Dev.** `./dev install` installs a build of the sources beside Parley. The two apps share the settings and the
  database.

### Fixed

- The merge of two versions of a text gives the same result whatever your Git configuration.

### Development

- Each push to `main` makes a release. The CI tests that the last release opens the data of the new build.
- The README tells how to check the sum of the archive.
