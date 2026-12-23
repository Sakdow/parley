# Product

The app replaces an editor for a software engineer who works with Claude Code all day. Claude writes code faster than a
person can read it. The slow step is now the decision: what to ask, what to believe, what to accept.

The conversation is in the center. The panel beside it shows one thing that the conversation is about: the files of a
repository or a pull request. It stays hidden until the user opens a subject. The user can fold the
conversation to a thin column, and the panel then takes the whole width.

## Principles

1. **One object waits for the user: the decision.** A permission, a rule to read, a new pull request and a question of
   Claude use the same object. The banner, the sidebar and the notifications show only decisions.
2. **The facts come first.** The map of a pull request has no AI. Claude comments facts that the app computed.
3. **No proof, no claim.** Claude cannot add a review message without a proof. The app shows the proof with the
   message.
4. **Nothing starts without a click.** No review, no send and no delivery starts alone. A send waits 5 seconds, and the
   user can cancel it.
5. **Claude Code stays as it is.** The app runs the program of the user, with the skills, rules and MCP servers of the
   user. It writes nothing in the settings of Claude Code.

## Workspaces and windows

A workspace is a named set of repositories. One window shows one workspace, and the user can open many windows. All the
windows share one engine, so a thread continues when one of its windows closes. When the user closes the last window,
the work stops: Claude and the language servers.

Each workspace has three signs, so the user knows a window at a glance: a hue, a drawing and an emblem. They come from
the name of the workspace. The band at the top of the sidebar shows the three signs and opens the list of workspaces.
The user changes the signs from this list, with "Change look", or in the settings, under "Look". The emblem is also
before the title in the top bar, in the palette and in the list of workspaces. A line of 2 px in the hue runs along the
top of the window, and the user can turn it off.

The user can put a picture of their own in place of the drawing or of the emblem. The engine keeps a smaller copy, so
the picture stays when the user moves or deletes the file. The zoom goes from 100 % to 400 % and the move goes a point
at a time, with a live view in the band. When no look shows a copy any more, the engine deletes it.

A text that is not saved stays in the app when one of many windows closes. When the last window closes, the app lists these
files. The user then saves them, leaves them or stays.

## A thread and its subjects

| Subject | Chip | What the user does | What Claude can do |
|---|---|---|---|
| A repository | Code | Reads, writes, reviews, delivers | Changes the code, in the mode Auto or Plan |
| A pull request | `PR #n` | Reads the diff and the map, corrects and sends the messages | Writes drafts only |

A new thread starts with all the repositories of its workspace, and Claude works in the first one. The page of a new
thread proposes no repository and no pull request: a thread stays in its workspace. A thread gets a pull request later,
with the button + beside its subjects.

## Parts of the window

| Part | Content | Rule |
|---|---|---|
| Limits | Use of the 5-hour limit and of the week limit | Always visible. Orange from 75 % |
| Reviews | The pull requests that wait, and the pull requests of the user | A page of its own, not a filter of the threads |
| Threads | Three groups: for you, Claude works, recent | A thread goes up when it waits for a decision. It goes up too when the checks of the pull request that it delivered fail. Its second line then says "PR #n, CI failing". When the window is too narrow for the list, the thread and the panel, the list goes. Its button opens it above the page |
| Thread | Your messages on the right, the texts of Claude, and each tool on its line | Three levels of detail. A tool line says what Claude did, on which file, and how it ended. In the normal detail, a finished turn folds its work behind "Worked for" and its time. While Claude works, the tools can group in one line |
| Swarm | The subagents that Claude starts in a turn, on one line: their count, what they do, their faces | A click shows the swarm in the panel: one card with Agents, Tasks and Posts. Agents lists the agents of the last turn, then the earlier ones: each with its name, its kind, what it says now, its tasks done, its state and its time. A click on an agent opens it in place, with its last posts, "Open" for its page and "Write to" for the box. Its page shows its task, its texts and its tools, then what it found. A tool on a file opens the file. In the detailed modes, each subagent has its own line in the thread. While subagents work, their count shows under the message box and opens the swarm. Tasks shows the task list of Claude, then the list of each agent. Posts shows the questions that wait first, then the newest posts, with All, Questions, Facts and Tasks. The progress of an agent stays on its row, not in Posts. A question of an agent to you waits above the message box while the agent works, and "Reply" answers it in the box at the bottom of the swarm. The box posts to all the agents, to Claude or to one agent: pick it with the button of the box, or type `@` and pick it in the list. Enter takes the first name of the list. If no agent at work reads the post, Claude gets it as a message. "Stop all" in the head of the swarm stops the agents that work. Claude goes on with its turn |
| Decision banner | The next question, above the message box | One at a time. Enter accepts. Escape does nothing in a thread: it only closes a menu or a window |
| Plan card | The plan that Claude proposes, in the thread | Its buttons are under it. Enter runs it in Auto. A text in the message box corrects it |
| Turn files | The files that the last turn changed, on one line under its last text, the largest first | A file or "Review" shows the diff of the turn in the panel, scope "This turn". There, each block has "Revert block" and the header has "Revert all". A click on a line puts it in the message. A reverted block leaves a note in the thread, and the last note on a block puts it back. Claude hears of the blocks that went out at the next message. A block that went out before a restart of the app does not come back. A file that the thread shows comes alone, without the list of files, and "Show files" brings it back. The arrows in the header, F7 and Shift+F7 go to the next and the previous changed file |
| Message menu | Change a message and send it again, go back to it, put the files back alone, or continue from it in a new thread | On the button ⋯ of a message, or on a right click. The letters E, R and N choose. It waits while Claude works. Claude forgets what follows the point, and those turns leave the thread. A switch puts the files back too. Escape closes the text area only while its text did not change |
| Thread from a message | A new thread that continues the conversation of another one until a message | Its first line names the old thread and opens it. The old thread does not change. In the lists and the title bar, its title starts with "Follow-up:" |
| Draft | The text of the message box that the user did not send | The thread keeps it, also after a restart and in another window. In the list, a thread that is not open shows "Draft:" and its first line. The message takes it when it leaves. Up in an empty box gives back the last message of the user |
| Checks card | The checks of a pull request that a delivery of the thread opened | Under the delivery, while the pull request lives. The failed checks come first. "Fix with Claude" sends their names, their text and the address of their log. Claude corrects them without a commit and without a push |
| Code block | The code that a text of Claude shows, with its language | A button in its corner copies the code without the fence |
| Search in a thread | The words of the messages of the user and of the texts of Claude | Ctrl F opens a bar above the thread. The bar counts the hits in the whole thread, and the thread marks them. Enter goes to the next hit and Shift Enter to the hit before. Escape in the bar closes it. The lines of the tools are not in the search |
| Remote Control | The thread in claude.ai and in the Claude app | "Remote" in the line under the message box turns it on for the thread, and Claude Code starts if it does not run. The Claude app then lists the thread. A message from there starts a turn here, with "From the Claude app" above it. "Remote on" opens a menu: "Open in claude.ai", "Copy link" and "Turn off". While the link is on, Claude Code stays on, also without work. The link ends when Claude Code stops or the app starts again. It needs a login to claude.ai, not an API key |
| Messages that wait | The messages that start after the turn, in their order | Above the message box, not in the thread. Each one changes, goes, or leaves now until Claude Code has it |
| Failed command | The end of the output of a command that failed, and its exit code | Opens by itself. One click puts its error in the message box |
| End notification | The thread is over, with the files to read and what Claude did not do | Only when no window of the app is in front of the user. A click opens the thread |
| Context line | Skills, rules, MCP servers, the plan of the turn and how full the context is | Always visible. Orange from 80 %. While a turn runs, "done / all" opens the plan above the message box |
| Tray | What Claude knows, why, and its weight | Opens above the message box |
| Subjects | A chip for each subject of the thread, beside its title in the top bar, then the button +. "Swarm" joins them once Claude starts a subagent | A click shows the subject in the panel. A second click on the subject on the screen hides the panel. The cross of a chip hides it, and the thread keeps the subject. If the panel shows it, the next subject takes its place, and the panel hides when none is left. A link, the line of the swarm or the button + shows it again |
| Panel | One subject at a time, beside the thread | Hidden when a thread opens. A review opens with its pull request. A subject, a link in the thread or Claude opens it at the right place. Its header has Back and Forward, the name of the subject, its actions, Full width and Close. Back goes through the pages of the code or of the pull request first, then through the subjects. Escape hides it when it has the keyboard. Each thread keeps its own panel. Full width folds the thread to a rail, and a click on the rail brings the thread back. A link to a page or to a PDF opens in the browser or in the app of the system, as `code.open_with_system` says |
| New version | A message once, then a mark in the top bar until a restart | The engine looks 15 s after its start, then every few hours. "Check now" in Settings > About looks at once. The engine installs a release beside the current one. Restart opens it at once, and the old window stays until the new one is on the screen. It asks first if a text is not saved, and the old engine ends its work before the new one starts |
| Changes of the thread | Above the tree of the code, the files that the thread changed | A switch shows what is not committed, or all that changed since the thread started. The mark of Claude is on the files that a turn changed. The other files are changes of the user |
| Drawer | Problems, references, debugger | Closed by default, under the code |
| Faults | The errors of the app, and the correction that Claude proposes | Only for a user who links the source |
| Setup | What the app needs on the computer, and what does not work without it | At each start, the app looks again. If something is missing, a notification names it and opens the page "Setup". Claude Code, Git and a workspace are required. The other needs can wait, and then the app does not ask for them at start. The page follows the first workspace. The list of threads shows it while something is not ready. The settings and the palette open it too |

## Reviews

A pull request has one review conversation. A review runs in passes. Before a pass, the user writes the intent (what
must hold after the pull request) and can add a focus (files or one question to look at first). Claude reads the diff,
the map of the repository, the checks and the discussion. Then it writes its points and ends the pass with a verdict
that it proposes.

- A point sits under its line of code, with its proof. The proof says how Claude knows: it reproduced the fault, it
  checked it with a command, it read the code, or it could not confirm it. A point that Claude could not confirm does
  not block the pull request.
- The end of the pass gives the reason of the verdict, what holds and what Claude did not run. On a pull request of the
  user, the verdict is a comment.
- The user edits the points and leaves out the ones that must not go. "Check and send" opens the Review view, then
  "Send review" sends the points, the general message and the verdict as one review of the forge. Nothing goes to the
  forge before the user sends.
- In the conversation, each point that Claude writes is a line of the pass, between the work that found it. The line
  gives the kind, the title and the state of the point now. A click opens it under its line of code.
- If a point of Claude no longer holds, Claude asks to remove it and says why. The point goes only if the user clicks
  "Remove". "Keep", or an answer in the message box, leaves it. Claude cannot remove a point of the user or a sent one.
- If a point of Claude holds but its text is wrong, Claude puts its new text in it. If the user changed the text,
  Claude asks first: "Replace" takes the text of Claude and "Keep mine" keeps the text of the user.
- One pass runs at a time. The next pass starts with the intent, the focus and the repositories of the last one.
- "Start from scratch", in the dialog of a next pass, archives the conversation and deletes the drafts of Claude.
  The general comment goes too. The messages that left and the drafts of the user stay.
- "Start review" on the notice of a new pull request starts a pass at once, with the other repositories of the
  workspace.
- A review can be joined to one work thread. The two places show the same list of messages.
- A draft follows its line when the pull request changes. If the line is gone, the message says it.
- A review reads the commits in the local clone. If the app does not know the clone, it finds it in the folders where
  it looks for repositories. The clone belongs to the pull request, so the workspace does not change.
- Claude reads the files of the pull request in a worktree of the clone, on the head commit and without a branch. The
  worktree is in the folder of the app. The clone of the user keeps its branch and its files.
- For each pass, Claude gets a throwaway copy of the pull request, where it changes and runs the code. The app deletes
  the copy at the end of the pass.
- A pass that fails stops the review. The next launch starts a new pass.

A pull request without a review conversation opens on its overview. The overview takes the whole page: the title,
the description, the discussion, and the facts of the forge in a column on the right. The review starts from the
button of the overview. The diff opens beside the overview only when the user asks for it.

The discussion shows what people wrote on the pull request, from the oldest text:

- A general text shows its author, its date and the verdict of its review.
- A discussion on a line shows its file and its line. A click on the file opens the diff at this line.
- A resolved discussion stays folded until the user opens it.
- A discussion waits for the user when another person wrote last. On the pull request of another person, it waits only
  if the user wrote in it.

The user answers a line under its discussion, and the conversation in the box at the end. An answer to a general text
starts with the name of its author, because the conversation of the forge has no threads. An answer goes to the forge
at once and does not wait for the review. If the engine stops before the forge has it, the engine does not send it
again, so the forge never shows it twice. The Comments page of the panel shows the same discussion, with the drafts.
A message that the user sent stays on that page, marked as sent, until the forge gives it back.

The map shows the modules and their links before and after the pull request. It also shows the names that the pull
request removes and that another repository still reads.

The panel of a review opens on the sections of the pull request. Each section shows the start of its subject, and a
click opens the page of the subject: Files, Comments, Map or Review. Back goes to the page before, then to the
subjects of the panel.

| Page | What it shows |
|---|---|
| Sections | The title, the state, each reviewer and their last verdict, and the checks of the head commit. One line counts the comments that wait for an answer and the drafts to read, with a button to the comments. Then the verdict of the review, the files, the first comments and the description. A file shows a check when the user read it, its comments, and its added and removed lines. Past 40 files, a last line opens all of them. "Map" opens the map, and "All comments" opens the comments. The drafts come first in the comments, then the discussions that wait for the user. The assignees and the milestone show only when they exist |
| Files | The diff. The arrows in the header, F7 and Shift+F7 go to the next and the previous file. "Show files" adds the files in the tree of their folders, the folders first. A folder that holds only one folder shares its line. A click on a folder closes it. Each file shows its change letter, its comments, and a check when the user read it |
| Comments | The general comments, then the comments on a line in the order of the files. A filter keeps all of them, the drafts, the comments of the user, or the comments of the other people |
| Map | The map, before, after, or with its changes |
| Review | The review as it leaves: the verdict, with the one that Claude proposes and why, the general message, and each comment of the round with a box. A click leaves a comment out of the review or puts it back. A comment whose line left the pull request stays out |

The bar at the bottom of the panel counts the comments of the review and those left out. "Check and send" opens the
Review page, and "Send review" sends it. Ctrl+Shift+Enter does the same two steps. A send waits 5 seconds, and "Undo"
stops it. Then the bar gives the time of the send, its verdict and its comments, with "Take back" and a link to the
forge. New comments after a send make the next round.

The overview and the sections put the facts on the right of the text. When the place is narrow, the facts go above
the text.

The app reads the pull request again when the user opens its sections, because a check does not change the date of
the pull request.

## Context of a folder

The context stays in the files of Claude Code (`CLAUDE.md`, `.claude/rules`). The rules thus also work in a terminal.
Claude proposes a rule, the user corrects it, and the app writes the file in the repository. The user commits it, or
not. The app finds without AI a rule that names a
missing file or a missing command. It reads the ignore files of the repository only, as Git does.

## Maintainer mode

The user links the source folder of the app. A session of Claude then reads each error of the app and says where it
comes from: the code of the app, or a cause outside it, such as a folder that moved or the network. For an error of the
app, it proposes a correction. A notification tells the user. Nothing changes in the source before the user accepts it.

The Faults page has a group for each case: corrections to read, errors of the app, errors not sorted yet, and errors
from outside the app with what the user can do. The user can say the opposite of the study, and the next study keeps it.

The user can mark an error as fixed. If a newer version of the app still has it, it comes back in the list.

## Targets

| Target | Value |
|---|---|
| A frame | 6.9 ms, for 144 Hz |
| The app opens on the last thread | 500 ms |
| A typed letter shows | 16 ms, in a file of 5,000 lines |
| Change of thread or of subject | 50 ms, for a thread of 10,000 steps |
| Stop of a turn | 100 ms |
| Map of a pull request | 2 s, for 300 files |
| Memory of the engine | 150 MB, with 10 threads |
| Disk | 2 GB for each repository |

[performance.md](performance.md) says how each target is measured.

## Not in the app

- A selector of views at the top of the window. The subjects of the thread do this work.
- A status bar. It repeats the subjects.
- A review that starts at each push. It uses the limits of the user without an agreement.
- A list of remarks for the map. A remark on the architecture is a review message.
- Other agents than Claude Code, extensions of other editors, and work of many people in real time.
