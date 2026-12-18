# Product

The app replaces an editor for a software engineer who works with Claude Code all day. Claude writes code faster than a
person can read it. The slow step is now the decision: what to ask, what to believe, what to accept.

The conversation is in the center. The right panel shows what the conversation is about: the files of a repository or a
pull request. The user can fold the conversation to a thin column, and the panel then takes the whole width.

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
the work stops: Claude, the language servers and the terminals.

A text that is not saved stays in the app when one of many windows closes. When the last window closes, the app lists these
files. The user then saves them, leaves them or stays.

## A thread and its subjects

| Subject | Tab | What the user does | What Claude can do |
|---|---|---|---|
| A repository | Code | Reads, writes, reviews, delivers | Changes the code, in the mode Auto or Plan |
| A pull request | `PR #n` | Reads the diff and the map, corrects and sends the messages | Writes drafts only |

A new thread starts with all the repositories of its workspace, and Claude works in the first one. The page of a new
thread proposes no repository and no pull request: a thread stays in its workspace. A thread gets a pull request later,
from the panel.

## Parts of the window

| Part | Content | Rule |
|---|---|---|
| Limits | Use of the 5-hour limit and of the week limit | Always visible. Orange from 75 % |
| Reviews | The pull requests that wait, and the pull requests of the user | A page of its own, not a filter of the threads |
| Threads | Three groups: for you, Claude works, recent | A thread goes up when it waits for a decision |
| Thread | Messages, the texts of Claude, and each tool on its line | Three levels of detail. The tools can group in one line |
| Decision banner | The next question, above the message box | One at a time. Enter accepts, Escape refuses |
| Context line | Skills, rules, MCP servers and how full the context is | Always visible. Orange from 80 % |
| Tray | What Claude knows, why, and its weight | Opens above the message box |
| Right panel | One tab for each subject | Claude can open it at the right place. It takes the whole width when the thread folds |
| Drawer | Problems, references, terminal, debugger | Closed by default, under the code |
| Faults | The errors of the app, and the correction that Claude proposes | Only for a user who links the source |

## Reviews

A pull request has one review conversation. An objective is a sentence that is true or false. Claude answers it first
with yes, no or "not proven". The messages come after this answer.

- A message sits under its line of code, with its proof. The user edits it, then sends one message or all of them.
- A message that has no relation to the objective stays aside. It leaves only if the user adds it.
- A review can be joined to one work thread. The two places show the same list of messages.
- A draft follows its line when the pull request changes. If the line is gone, the message says it.
- A review reads the commits in the local clone. If the app does not know the clone, it finds it in the folders where
  it looks for repositories. The clone belongs to the pull request, so the workspace does not change.
- Claude reads the files of the pull request in a worktree of the clone, on the head commit and without a branch. The
  worktree is in the folder of the app. The clone of the user keeps its branch and its files.
- A review turn that fails stops the review. The objectives without an answer start again at the next launch.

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
again, so the forge never shows it twice. The Infos view of the panel shows the same discussion.

The map shows the modules and their links before and after the pull request. It also shows the names that the pull
request removes and that another repository still reads.

The panel of a review opens on the Infos view. The diff lists all the files of the pull request in one list, in the
order of the forge. The Infos view shows what the forge knows:

- the state, the branches, the author and the dates
- each reviewer and their last verdict, also a verdict on an older commit
- the assignees, the labels and the milestone
- the checks of the head commit
- the description
- the discussion

The overview and the Infos view put the facts on the right of the text. When the place is narrow, the facts go above
the text.

The app reads the pull request again when the user opens this view, because a check does not change the date of the
pull request.

## Context of a folder

The context stays in the files of Claude Code (`CLAUDE.md`, `.claude/rules`). The rules thus also work in a terminal.
Claude proposes a rule, the user corrects it, and the app writes the file in the repository. The user commits it, or
not. The app finds without AI a rule that names a
missing file or a missing command. It reads the ignore files of the repository only, as Git does.

## Maintainer mode

The user links the source folder of the app. A session of Claude then reads each error of the app, looks for its cause
and proposes a correction. A notification tells the user. Nothing changes in the source before the user accepts it.

The user can mark an error as fixed. If a newer version of the app still has it, it comes back in the list.

## Targets

| Target | Value |
|---|---|
| A frame | 6.9 ms, for 144 Hz |
| The app opens on the last thread | 500 ms |
| A typed letter shows | 16 ms, in a file of 5,000 lines |
| Change of thread or of tab | 50 ms, for a thread of 10,000 steps |
| Stop of a turn | 100 ms |
| Map of a pull request | 2 s, for 300 files |
| Memory of the engine | 150 MB, with 10 threads |
| Disk | 2 GB for each repository |

[performance.md](performance.md) says how each target is measured.

## Not in the app

- A selector of views at the top of the window. The tabs of the thread do this work.
- A status bar. It repeats the tabs.
- A review that starts at each push. It uses the limits of the user without an agreement.
- A list of remarks for the map. A remark on the architecture is a review message.
- Other agents than Claude Code, extensions of other editors, and work of many people in real time.
