# Changelog

A release starts by hand and takes the number `vYYYY.MM.DD.HHMM` from the UTC time of its build. The entries of a
day ship in the first release after them. The newest day comes first.

## 2026-12-28

### Added

- **An image of a tool opens at the size of the window.** Click the image in the thread. The wheel zooms around the
  pointer, the mouse moves the image, and a double click goes between "Fit" and "100 %". "Copy" puts the image on the
  clipboard, "Open" opens it in the image app of the system, and Escape goes back to the thread.
- **A new list of threads.** The sidebar groups the threads in "Your turn", "Working" and "Recent". A thread at work
  shows the faces of its agents, what they do and for how long. A recent thread takes one line, with its pull request
  and its age. Claude gives each new thread a short name in its first turn, and a name from you stays. "New thread"
  and "Search" are on top, the errors, the setup and the settings share the bottom row, and you drag the right edge to
  make the list wider.
- **The questions of Claude stay in the thread with your answer.** After you answer, the thread shows the question, its
  choices with a check on those you picked, and your own words.

### Fixed

- **A thread stays in "Working" while its agents work.** After the turn, a thread whose subagents or background
  commands still ran went to the recent threads as if it waited for you. It now stays with the threads at work and
  counts its agents and its background commands.

- **The notes of Claude Code stay out of the thread.** After an artifact or a push, the thread showed "Unknown Claude
  Code message" for `session_metadata` or `vcs_state_changed`. The app does not need these notes.
- **A study of the maintainer waits for its work in the background.** The study ended with the turn, so the app refused
  the correction that Claude found after a build in the background. A study now lasts until its session stops working.
- **A wrong D-Bus message cannot cut the app off from the desktop.** zbus moves to 5.19.1 and 6.9.0, which skip an
  unknown header field (RUSTSEC-2026-0724).

### Development

- **Screenshots go to a subagent.** `CLAUDE.md` asks an agent to read a screenshot through a subagent, which gives back
  only the faults. An image in the main conversation fills its context sooner.

## 2026-12-23

### Added

- **Claude can make artifacts from a thread.** Ask for a page or for a design canvas, and Claude publishes it on
  claude.ai and gives you the link. To turn this off, set `CLAUDE_CODE_ARTIFACT` to `0` in `claude.env`.
- **A thread says which hook it waits for.** While a `Stop` or `UserPromptSubmit` hook runs, the thread and the list of
  threads say "Running the Stop hook" in place of "Thinking".

### Fixed

- **The connectors of claude.ai are there from the first message.** After a pause, Claude starts again and waits up to
  10 seconds for the MCP servers. Before, a message could go first, and Claude answered that the tools did not exist.
- **A link to a page opens the browser.** In a message, a link to an `.html`, `.htm` or `.pdf` file opens it in the app
  of the system, such as the browser. The other files open in the Code panel. The setting `code.open_with_system` lists
  these extensions.
- **A turn that changes no source ends at once.** The Stop hook of the repository runs clippy only when a file of
  `crates`, `Cargo.toml` or `rules.toml` changed. In a new worktree, it built the whole workspace for minutes while the
  thread showed "Thinking".

## 2026-12-22

### Added

- **Mermaid diagrams.** A Mermaid block shows as a drawing in the colors of the app, in a message, a plan, a pull request
  or a file. Its tools show the source, copy it, or expand the diagram in the whole panel with a zoom. A diagram that
  does not draw keeps its source and says which line is wrong.
- **Markdown files open as a page.** The Code panel shows a `.md` file in Preview, with Source beside it. The page has the
  facts at the top of the file, the notes of GitHub, the parts that fold and the images of the repository. A `.mmd` file
  opens as a diagram.
- **Images show in the Code panel.** A PNG, JPEG, GIF, WebP, BMP, ICO, TIFF, QOI or SVG file opens as an image, with its
  kind, its size and its weight below. Fit and 100 % change its size, and a click on the image does the same. An SVG has
  its Source beside its Preview. A GIF moves, and stays still with less motion.
- **Links to files work.** A link to a file in a message or in a page opens the file in the panel, at its line. A link to
  a title goes to the title.
- **Icons for files.** Each file and each folder has an icon of its kind in the code, the palette, the attachments and
  the files of a pull request. The icons take the colors of your theme, and a file that Git ignores is faded.
- **"Other" in a question of Claude.** The last choice takes your own answer in the message box. If the question takes
  several answers, the checks go with your text.
- **Tasks in the swarm.** The Tasks view shows the task list of Claude, then the list of each agent, with the task at
  work and the count done. The row of an agent shows its tasks done on a bar. The setting `claude.tasks` gives Claude
  its task tools on each model. It is on by default. A thread that runs now gets them when Claude starts again.
- **A cross closes a subject** in the top bar, such as Code, a PR or Swarm. The thread keeps the subject. A link, the
  line of the swarm or the button + shows it again.
- **Pick who gets a post.** The button of the box at the bottom of the swarm picks all the agents, Claude or one
  agent. `@` in the box opens the same list, which the next letters filter. Enter takes the first name.
- **Remote Control.** "Remote" under the message box shows the thread in claude.ai and in the Claude app. A message
  that you write on your phone starts a turn in the thread. "Remote on" opens the link, copies it or turns it off.

### Changed

- **Team is now Swarm**, in the subjects, the head of the panel and the texts.
- **The swarm is one card** with Agents, Tasks and Posts. An agent opens in place, with its last posts, "Open" for its
  page and "Write to" for the box. The agents of the last turn come first. The posts show the questions that wait
  first, then the newest, and each kind has its own hue. The card takes the width of the panel, up to 1000 px.
- **Markdown has one style** in the whole app: tables without frames, a line with the language above each code, and
  titles in clear steps. An image of the web shows as its text and a link, so that no text loads from the network.
- The task tools of Claude show in the thread only in the full detail. The Tasks view of the swarm shows the list.
- **Posts of the swarm** keep only the facts, the questions and the tasks, so All is the sum of the other filters. The
  progress of an agent shows on its row.
- **Clearer team tools.** `read_team` is for an answer that you wait for, since each team tool brings the new posts.
  `finish` is for subagents. An agent asks only what stops it and works on the rest.

### Fixed

- **A click on "Read" shows what Claude read.** An image shows under its line, even after its file is gone, and a long
  text shows to its end. Before, an image was only the word `[image]`, and a text stopped after 4 KB. A click on a tool
  of an agent in the swarm shows its result too.
- **A file opens at the lines that Claude read**, when Claude read only a part of it.
- **A post reaches someone.** If no agent at work reads a post, Claude gets it as a message, with the text `post`.
  Before, a post to agents that had ended stayed unread.
- **A skill that you pick with `/` runs.** The first skill starts the message as its command, as in Claude Code.
  Before, Claude got the name of the skill and called it itself, and a skill such as `doctor` refuses that call.
- **An SVG reads no other file.** An SVG of a repository or of a workspace picture could show another image of the disk.
  It now shows only what its own text holds.
- **The first code of a language no longer stops the window.** A message or a page with code shows at once, and its
  colors come after.
- The times in an open agent of the swarm stay on one line.
- The archive of a release holds the licenses of the fonts and of the icons.
- Under the message box, "Claude’s context" no longer runs under the count of agents in a narrow thread.
- **Ship has its texts.** If Claude ends a turn that changed files without `report_turn`, the app asks for it one time
  with the text `turn_report`. It waits while subagents work in the background.
- **A subagent keeps its name** when Claude writes to it again. Its posts and its row show its name, not "an agent".
- **The app keeps its icon in the dock after a restart.** The old window stays until the new one is on the screen.
  Before, the dock of Ubuntu could lose the icon until another app opened or closed. The first restart with the fix is
  the one from this version.

### Removed

- **The report at the end of a turn**, with its "Do it" button. Claude says in its answer what it did not do and what it
  added. Ship still proposes the commit message and the PR description. Its "Not done yet" part now comes from the last
  turn only. An earlier turn that changed files keeps one line with their size.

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
- **The team talks.** Subagents get seven tools of the app: `report`, `share`, `ask`, `answer`, `hand_off`,
  `read_team` and `finish`. A post goes to the team, to one agent, to Claude or to you. Each reply of a team tool gives
  the agent the posts that it did not read yet. The team in the panel shows the posts, with All, Questions, Facts and
  Tasks. An answer shows under its question. An agent shows what it reported first, and its page lists its posts.
- **A question of an agent to you** waits above the message box while the agent works, with "Reply". The box at the
  bottom of the team answers it. The same box posts to the whole team, or to one agent with `@` and its name. The
  first word of the name is enough. The team then shows your post at its bottom.
- **Next and previous changed file** with F7 and Shift+F7, or with the arrows in the header of a file of the thread.
  A file that the thread shows comes alone, without the list of files. "Show files" brings it back.
- **Stop all** in the head of the team stops the subagents that work in the background. Each one shows "Stopped" at
  once. Claude goes on with its turn. The Stop button of the message box stops only the turn.
- **An update that does not start is undone.** If a new version fails to start two times in a row, the app opens the
  version before it again and says "Update undone". Its database comes back if the new version changed it for good.
  The updates then skip that version until you click "Try again" in Settings, About.

### Changed

- **A pull request in the panel opens on its sections.** The verdict, the files, the first comments and the
  description show on one page, in place of the views at the top. A section opens its own page: the diff, all the
  comments, the map or the check. Back comes back to the sections. In the diff, the arrows in the header, F7 and
  Shift+F7 go to the next and the previous file. "Show files" shows the tree of the folders.
- **The models come from Claude Code.** The model menus show the list that Claude Code gives, with its names and
  descriptions. A new model shows as soon as Claude Code offers it. The newest models come first. Older models show
  only in the settings, apart, and in the message box when the thread uses one. A model picked in a menu follows the
  newest version of its family. The menu of efforts shows only the levels that the model takes.
- **Threads move to the newest models.** A thread or the setting that uses Opus 5.5, Sonnet 5.5, Fable 5.2 or Haiku
  5.5 from the earlier menu now uses the newest model of its family: Opus 5.6 and Sonnet 5.6 with Claude Code 2.1.354.
  "Opus 5.5" in the menu goes back to it.
- **Reviews in passes.** "Start review" asks what must hold after the pull request and where to look first. Claude
  then runs one pass in a throwaway copy, says how it knows each point, and proposes a verdict with its reason.
- **The points of a review are lines of its conversation**, where Claude writes them, with their state now. The list
  of all the points at the end of the conversation is gone.
- **The side panel shows one subject at a time, and only when you ask.** A thread opens without it. Its subjects
  are chips beside its title: a click shows one, a second click hides the panel. A link in the thread opens the panel
  at the right place. The header of the panel has Back and Forward, Full width and Close, and Escape hides it. Each
  thread keeps its own panel. A click on the rail of a folded thread brings it back. The tabs are gone.
- **A review leaves in one go.** The comment cards no longer have "Send". "Check and send" opens the new Review tab:
  the verdict that Claude proposes, the general comment, and each comment with a box that leaves it out or puts it
  back. "Send review" sends all of it as one Gitea review. Ctrl+Shift+Enter checks, then sends.
- On a comment card, "Ignore" is now "Leave out" and "Restore" is "Put back".
- **The chat reads better.** The text is larger and the column wider. Your messages are bubbles on the right. A tool
  line says what Claude did in the past tense, the file and its folder, the lines that an edit adds and removes, and
  the time of a command. A finished turn folds behind "Worked for" and its time, with what Claude did in one sentence.
  The report is a list without a card.
- **The changes of a turn are one line of files** under its last text. A file or "Review" shows the diff of the turn
  in the panel, in the new scope "This turn", with "Revert block" on each block and "Revert all" in the header. A
  reverted block leaves a note in the thread, and the note puts it back. The scope "Whole thread" is now "Since start".
- **The subagents of a turn are one line of the thread**: their count, what they do and their faces. A click shows
  the team in the panel, under the new subject "Team". Each agent has its name, its kind, what it says now, its state,
  its steps and its time. A click on one shows its task, its texts and its tools, then what it found.
- **Switches read at a glance.** On is filled and bright, off is an empty outline.
- **The bar of Claude's context** gives each source its own hue, the same before its name. The conversation keeps the
  color of the text.

### Removed

- **Review objectives**, with the settings `review.objective` and `review.hidden` and the text of one review in the
  launch dialog. A draft that waited outside its objective is discarded.
- **The line above the message box** that told what Claude does now. The button of the plan is next to "Context",
  under the message box.
- **Send for one comment.** A comment leaves with its review.
- **The card of the changes in the thread**, with its remarks on lines and the setting `block_lines`. A click on a line
  of the diff in the panel puts it in the message.
- **The conversation of a subagent in place of the thread**, with its button "Back to thread". The agent shows in
  the panel.
- **The terminal**, in the panel and in the drawer under the code, with its keys (Ctrl+` and the Terminal group) and
  the settings `code.terminals`, `code.scrollback` and `code.shell`.

### Fixed

- **The model menus fill before the first thread.** The engine asks Claude Code for its models when it starts and
  when the version of Claude Code changes. The model is not called.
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
