# Changelog

A release starts by hand and takes the number `vYYYY.MM.DD.HHMM` from the UTC time of its build. The entries of a
day ship in the first release after them. The newest day comes first.

## 2027-01-01

### Added

- Settings says when the settings file has an error, and "Open file" opens it. Your changes go in the file once it is
  correct. They were lost.
- The page Activity of the agents moves: the bars rise when it opens, and the agents at work exchange words with Claude.
- In the editor, the bracket at the caret and its pair have an outline. Tab takes a completion, as Enter does.
- A conversation says what your colleagues do with the pull request that it sent: "Approved PR #4", "Asked for changes
  on PR #4" or "Commented on PR #4", with the name and the time. A click opens the pull request.

### Changed

- The light theme is easier to read: a white page, darker texts and clearer lines.
- The option that you choose flies from the question to the thread, where your answer appears.
- In a conversation, each step of a delivery has one line, and the checks of a pull request fold into one line. They open
  as a card if a check fails.
- The messages that Claude summarizes turn into points, and the points make the lines of the summary.
- A letter goes from Claude to an agent that starts, as it goes from an agent to Claude at the end. Both show on the page
  of a ticket too.
- A conversation that you archive leaves from its right to its left, and the gap closes at the same time.
- The sign of Claude on a review stays in color until you read all its comments.
- The list of the workspaces marks the one that you are in.
- "Restart pending" shows beside the mark of the app, with "Restart now" and "Cancel" in its menu. Settings, About has
  them too.
- The icon of the app on the desktop is the owl in pixels.
- Tickets keeps its tabs on two lines. The teams that have no room are in a menu beside them.

### Fixed

- A double click on "Remove", "Delete" or "Stop following" in the settings acts on one line. After you delete a
  workspace, the page goes back to its top, so the next click does not delete the next one.
- A setting that you change just before the app stops stays.
- "Undo" after "Remove" puts a repo back in its place.
- The page Tickets and its settings show the last answer of Jira, also when it came before you opened them. "Check now"
  works again after a failure.
- A name or an address that the app refuses goes back to the saved one. A wrong address keeps its text and the reason.
- A field of the settings follows a change that comes from elsewhere while you did not write in it.
- "Change" on another workspace in the results of the search opens its page. Escape leaves the results from any control.
- "Check for changes" shows a time that only the settings file has, such as 30 seconds.
- A picture in SVG that is not a drawing is refused with the reason.
- The sample of Settings, Claude says where an output is cut.
- The number beside Agents counts the agents only. It counted the commands in the background too.
- A command that ends at the moment when it moves to the background ends in the app too. It counted as running until
  the next start of Claude.
- After a stop of the computer, the agents and the commands that ran in the background are over. The line under the
  message box could say "1 agent" with no agent at work.
- A double click on "Take back" of a review does not show an error any more.
- The commits that other people push during a turn, and that a pull brings, do not count as changes of the thread. "Ship"
  counted them.
- A theme that you change back at once does not cover the window any more.
- In the calendar of a todo, the arrows reach the past days of the month, as the mouse does.
- The libraries that talk to the Linux desktop have the corrections of two security faults that became public on
  2026-12-31.

### Development

- The libraries have their newest versions, and the build uses Rust 1.101. Four libraries keep their version, because
  others ask for it.
- The tests of the real language servers run alone. Beside other tests, their first answer could take more than one
  minute.
- The tests of the interface do not leave threads behind. Each screen that a test opened left 15 threads, and a test that
  opens all the screens had 5 000 of them.

## 2026-12-31

### Added

- **Drawn banners.** Each workspace has one of five moving scenes at the top of the sidebar: a ringed planet, a koi, a
  jellyfish, a butterfly or a horizon, with a version for the light theme. The banner moves while Claude works.
- **Teams in Tickets.** Follow a team of Jira to get a tab with its sprint: the days left, one square for each ticket,
  the person of each ticket and the filter "Unassigned". The arrows and Enter also work in the menu of the teams.
- **Statuses that end a ticket.** Settings, Tickets has the statuses that send a ticket to Finished. "In Qualif" and
  "In Preprod" are there from the start.
- **The steps in Work.** A click on the count of the steps opens their list, with the state and the time of each one. A
  click on a step opens it.
- **Todo.** A page at the bottom of the sidebar (Ctrl D) holds one list for all your workspaces, by day.
- **A day in the words.** Write "tomorrow", "lundi" or "12/01" in a new todo, and the app takes the day.
- **Ask Claude from a todo.** Claude gets the todo in a new thread, and the todo then leads to it.
- **Reminder of the day.** One notification after 9:00 names the todos of the day. "A todo is for today" in the settings
  turns it off.
- **Claude goes on at the end of a limit.** A thread that the 5-hour or the weekly limit stopped goes on alone when the
  plan starts again. If the network is not there at this time, the app tries again for two hours. "Stop waiting" ends
  the wait, and "Continue" then goes on when you want.
- **Your credits in the limits.** When the credits of the account pay, the top bar shows the amount of the month, and
  the panel shows its maximum.
- **Activity of the agents.** A new tab of the page Agents has a line for each agent, with a bar for each minute of
  work. The pointer or the arrows show what the agent did at this minute.
- **Commits of a pull request.** The page lists the last commits beside their branch. When the pull request merges, they
  go down to the base.
- **The branch beside the conversation.** A branch goes along a conversation from the first change to the merge, which has
  its own line. When the pull request merges, a light goes down to this line.
- **Pause.** "Pause" over the message box stops Claude in the middle of its work, and "Resume" goes on from there. A new
  message also ends the pause.
- **Drop a file on the conversation.** Points show where the file goes, and a picture then develops like a photo above
  your message.
- **The summary of a conversation.** After `/compact`, one card takes the place of the older messages, and "Show the
  messages" brings them back. You can read and write while Claude makes the summary.
- **A square on the settings.** The button of the settings has a small square while a part of the setup is missing.
- **Search in the settings.** A field over the pages finds a setting by its name or by another word for it. You change
  the setting in the results.
- **Samples in the settings.** Appearance, Notifications, Reviews and Claude show what a choice gives.
- **More for your own picture.** "No banner" is a choice for a workspace. Your picture stays in the choice when you take
  another banner, with its zoom and its place.
- **Your lists of steps in the settings.** Settings, Steps and agents shows them, and "Create" makes a new one.
- **A creature for each app error.** It is made from the title of the error. It walks while Claude works on it.
- **Updates that install alone.** A new version installs beside the owl of the top bar, which fills with points during the
  download. Then "Restart" opens it. "Automatic updates" in Settings, About turns this off, and a button "Update" starts
  the install.
- **An opening.** The owl takes shape over the first window, opens its eyes and goes to its place. The page is under it
  from the start, and a click or a key ends the drawing.
- **The engine says when it stops.** A line over the page says that your work is saved, then that the engine is back. If
  it does not start, the line gives the reason, the end of the log and "Try again".
- **Claude knows your profiles.** In a thread with code, Claude can start an agent with one of the profiles of the page
  Agents when it fits the task. It reads only the line of each profile. The profile page says so under this line.
- **Servers for the new threads.** "Claude's context" has "Use for new threads" beside the title of the tools. The new
  threads then start with the same servers off.
- **What still runs after the answer.** When a command or an agent goes on after the turn, a line above the message box
  says what Claude waits for and since when. "Stop" ends it.
- **Fold a conversation in the page Agents.** The arrow at the end of its title hides its agents. The title then shows
  how many there are, and if one works or waits for you.

### Changed

- **One owl.** The mark of the app is an owl drawn with points, the same in all places. It blinks, and it sleeps on an
  empty page.
- When Claude works, a light crosses nine small squares in place of the waves.
- Each tool in a conversation says at the end of its line what it gave back. A click opens what Claude gave to it, what
  it changed and its output, or "No output".
- A message goes from the box to its place in the conversation. The options of a question that has its answer go away in
  points.
- The name that Claude gives to a conversation comes in from the left, in the sidebar and at the top of the page.
- Remote Control has a phone that shows if it is off, connecting or on.
- When an agent of the page Agents ends, a small letter goes from its face to Claude.
- An archived thread leaves the sidebar under points. The message "Undo" has a bar with the time that is left.
- What waits for you has a square mark, not a round one.
- Settings, Tickets shows a connection that works in one row. "Change" opens its fields.
- A date has the day first, then the whole month: "12 December".
- Each run of tests has one square for each test, on the page of the step.
- In the map of a pull request, squares go along the calls that lead to a comment.
- A page where nothing waits shows the owl.
- A list that gets a new line over the ones that you read does not move them.
- The search of Tickets finds the name of the person too. A link to another site names no ticket.
- Two actions in a row keep their two "Undo".
- A new theme spreads in points from the place of your click, and a new workspace crosses the window.
- A new version sends no notification any more. The top bar shows it.
- The page Tickets opens on "Mine". The other tickets of your projects are in "Others".
- In Work, each step of a ticket has a dot. Squares run to the next step when the work goes on, also under the tabs of
  the ticket.
- The limits in the top bar have a gauge made of points. They say when Claude is back, and the panel shows what the
  limit does to the work.
- A thread that waits for the end of a limit is in "Working" with its time, and not in "Your turn".
- "Claude writes its plan" is in Settings, Tickets.
- **The settings have three groups:** General, Work and System. The theme is a choice between three small pictures of
  the app.
- "Change look" opens Settings, Workspaces and repos. Each banner moves in its card, and you drag your own picture in
  its card.
- Setup is a page of the settings, with the count of what is missing. The search and Settings, About open it too.
- App errors at the bottom of the sidebar is an icon with its count.
- **An agent keeps one line.** When Claude asks an agent again, the agent keeps its line and its conversation, with each
  request and each report in order. Claude is told to go on with an agent instead of starting a new one.
- While Claude writes a long file, the thread says "Writing a file".
- **An update waits for Claude.** "Restart" on a new version waits until Claude ends its work, and the top bar says
  "Restart pending". "Restart now" interrupts Claude, and "Cancel" keeps the current version open.
- A command shows without the `cd` at its start, also in the lists, and a file outside the repositories shows its name first.
- **New versions arrive sooner.** The app looks for a new version every hour instead of every 6 hours. Settings, About
  says how often.

### Fixed

- The panel of the limits scrolls in a low window.
- A message that you send while the engine is away leaves when the engine is back. If the engine refuses a message, its
  words and its files go back to the message box. A refused answer keeps what you checked.
- "Stop" stays in the message box while you write during a question of Claude.
- A message that waits for the end of the turn shows the files that go with it.
- "100 earlier steps" opens the older steps of a long group.
- When you delete the workspace of the window, your last other workspace takes its place.
- In a long list of workspaces, "Change look" and "New workspace" stay under the list.
- The older threads of the sidebar fold again when there are more than 60.
- "A PR needs your review" and "A review is ready" in Settings, Notifications also turn off the card of the sidebar.
- A long name of a workspace is cut in the top bar. It went over the buttons of the window.
- When the engine stops during a change of a setting, the page shows the saved value again.
- What Claude says between two actions shows in the thread. Some of these messages were hidden, and Claude then got a
  reminder to answer you.
- A pull or a merge in a turn does not count as changes of the thread any more.
- In the page Agents, a click on an agent in the conversation of its leader opens the agent there. A click on a file
  opens the thread with the file. The page Code does not stay on "No subject yet".
- "Stop" on an agent that works alone in the background stops it. It showed as stopped and went on.
- A wide table of a message wraps its cells instead of leaving the screen on the right.
- A restart for a new version does not interrupt Claude after 30 seconds any more, and the new window opens as soon as
  the old engine ends. The new window can interrupt the work that it waits for.
- A turn that Claude Code stopped by itself says it in plain words, with "Resume" over the message box. A message that
  did not leave has "Send again".
- After the computer sleeps, the app looks for a new version in the next minute. The sleep delayed the look by hours.

## 2026-12-30

### Added

- **Experimental versions.** A switch in Settings, About gives you the new versions before the other users. An
  experimental version that is good goes to everyone with the same number.
- **Sign in from the app.** When the login of Claude Code ends, a card says "Claude is signed out", with a button that
  opens the browser. After the sign-in, the threads and the reviews that stopped for it go on.

### Changed

- **The app needs Ubuntu 24.04 or newer**, or another system with glibc 2.39 or newer.

### Development

- `./dev clean` deletes the builds of a folder and names the worktrees whose work is in `main`.
- `./dev inside <command>` runs a command of `./dev` in a container of Ubuntu 24.04. The CI builds and tests there.
- The workflow `release` has the input `experimental`, and the workflow `promote` gives an experimental release to
  everyone.

## 2026-12-29

### Added

- **The page Work** opens first. It shows the tickets, the reviews and the threads in one list: what waits for you, what
  Claude does, what waits for others, and what comes later. The mark of a row tells its kind, and a switch keeps one
  kind. Merge, Close, Start and Answer are on the row.
- **Tickets of Jira.** Give your address and your token in Settings > Tickets. The page Tickets lists your tickets and
  the ones of your projects. A ticket shows its text, its comments, its fields and its history. You change its status,
  its owner and its assignee, and you add a comment, without Jira. A comment leaves after 5 seconds, so you can take it
  back, and "@ Mention" calls a person.
- **Claude plans the new tickets alone**, if you turn it on in Settings > Tickets. It writes the plan of each ticket
  that arrives for you, at most three at a time, then waits.
- **The ticket moves in Jira** when the work starts, when the pull request opens and when it is merged. Choose the
  statuses in Settings > Tickets. By default the ticket does not move.
- **What the ticket does not say.** Its questions show before the start, and Claude gets your answers with Start. If the
  ticket has no criteria, the page shows the ones that Claude works with, under "It is done when".
- **A ticket goes through steps.** "Start" shows the steps before Claude begins. Each step has a tab with its own
  conversation on the left and its result on the right. The tab is orange when the agent asks you something. You can
  write to a step that ended, run it again, or add a step. "Do it again" waits some seconds, with "Undo". The step PR
  can run again and change the title and the description of the pull request.
- **Your own steps and agent profiles.** In the page Agents, a profile has a face, a prompt, a model and its rights. A
  step has a prompt, a profile and what it gives. You put steps in lists, and a ticket starts with one of them.
- **The page Questions** keeps each question of Claude with your answer. You can answer there, and change an answer
  later. An answered question also shows at its place in the thread.
- **The page Agents** lists the agents at work in all your threads. An agent opens on its conversation, with a box to
  write to it.
- **Merge or close a pull request** from its page or from a list. If the forge refuses, the reason shows. The "+" of the
  reviewers asks someone to review.
- **Pin a ticket, a review or a thread** in the sidebar, with a right click on a row or with the button "Pin" of its
  page.
- **Claude gets all that the app knows of a pull request**: the description, the people and their verdict, each comment
  with its files, the checks with the log of the ones that failed, the commits, the changed files, the map and the
  tickets that it names. If the app cannot read a part, the message names it and says why.
- **Claude and each agent of a ticket get the whole ticket**, with its comments, its files and its pull requests. They
  read it again at any time, with the result of each step and what you said in its conversation.
- **The review of a ticket judges the code alone.** Its agent reads the ticket and the plan, but not what the agent of
  the code says of its own work.
- **"Refuse" on a fix of App errors** drops the fix of Claude and keeps the cause that it found.
- **Create, update and remove a worktree** in Code > Worktrees. The app asks before it removes work that no branch has.
- **Undo after an action.** A line at the bottom right says what you just did, with "Undo" when it is possible.
- **"Ask Claude" on a comment or on a line** of a pull request puts it in the box of the review. Claude gets the
  comment as it is now, and its line, also when the change removed the line.
- **Alt+Enter holds a message** until the end of the turn of Claude.

### Changed

- **A new look for the whole app**, dark and light. The mark of the app is an owl made of the two waves.
- **The sidebar** starts with the pages and the count of what waits. Under them, it keeps only the threads that you
  started. The conversation of a review or of a ticket stays on its page.
- **"New thread" opens a window over the page.** Ask a question, or paste the key of a ticket to open it. The thread
  goes in the repositories of your last thread, and a menu changes them.
- **Reviews have a new list and a new page.** The list has five groups: comments to read, to review, yours, waiting for
  others, done. The page of a pull request has four tabs: Pull request for its facts, Claude’s review, Files and Map.
  The conversation opens beside them.
- **The map of a pull request has three levels**: Modules, Files and Functions. Click the count of comments of a
  function to see the way through the code that leads to the comment. You can also find a part, move the map, and open
  the files that have no place on it.
- **Code opens on the tree, the tabs and the editor.** Changes shows what is not committed, and Worktrees lists the
  copies of your repositories with what each one holds.
- **The palette** shows what waits for you before you type. It finds the tickets, the pull requests and the questions
  too.
- **"Claude’s context" is a panel on the right** with the context, the rules, the skills and the tools in one list.
- **A notice shows at the bottom of the sidebar**, one at a time: a new pull request, a review to read, a question of
  another thread or a new version.
- **Swarm is now Agents**, in the subjects and the texts of a thread.
- **Remote Control uses the title of the thread.** claude.ai and the Claude app list the thread under its title, and a
  new title shows there too.
- **A question on a pull request starts from the state of now.** The app reads the forge before each question, and
  Claude gets only what changed: commits, comments, checks, description and your points.
- **A correction works on the branch of the pull request**, in a worktree at its last commit. If the folder cannot have
  this commit, Claude knows it and asks you before a change.
- **A question of Claude shows its choices as a list.** Press the number of a choice, or click the message box and write
  your own answer.
- **App errors has two columns**: the list on the left, the open error on the right.
- **Settings and Setup have the new look.** Notifications, Steps and Agents have their own section.
- **A review leaves 5 seconds after "Send"**, with "Undo" in this time.
- **Words in the message box answer a permission.** Enter and "Decline" refuse it, and Claude gets the words. Without
  words, Enter allows it.
- **"Ship again" is there while the checks run**, and your texts of Ship stay until they leave.

### Fixed

- **Escape closes the open menu first**, then the panel. Escape in a comment with a text no longer loses the text, and
  Escape in the title of a thread keeps the old title.
- **The keys work in every menu.** Tab passes over a disabled button, and the shortcuts work beside an empty panel.
- **Ctrl+Shift+Enter and F7** work while you write in the message box.
- **A question that you ask during the work gets its answer.** Claude could read it and go on for minutes without a word.
  Now the app reminds Claude at each step until the conversation has an answer. This answer never folds with the work.
- **You can stop Claude while it waits for a permission.**
- **The cursor stays after the name** that you choose in a list of files or of people.
- **"Address" no longer opens an empty thread**, and a second click on "Start review" no longer makes a second review.
- **Claude reads the rules of each repository of a thread**: `CLAUDE.md` and `.claude/rules` of all of them, not only of
  the first one.
- **Claude gets your whole texts back** when Claude Code loses the conversation. If they are too long for one message,
  the message says what is missing. A message sent at that moment goes to the new conversation, without an error.
- **"Resume" sends the message that did not leave**, with its files and its images. "Edit and rerun" keeps them too.
- **A subagent gets your answer after the end of the turn.** If a subagent ends before it reads your post, Claude gets
  the post.
- **A command such as `/code-review` always runs as a command**, also when the app adds a note about a review that you
  joined or about files that you put back. The note no longer gets lost when a message does not leave.
- **A change of the Claude Code settings applies at the next message** of each open thread.
- **No long text goes to Claude cut.** A long comment, a long description or an old answer now goes to its last line.
- **A question in a thread that has your pull request** no longer tells Claude to change the code. Claude gets the state
  of the pull request, and your message decides.
- **A pull request of a fork** never moves a branch of yours that has the same name, and Claude knows whose branch it
  is.
- **Two reads of the same pull request at the same time** no longer stop the review.
- **What you wrote stays.** A message with its files, a comment or an answer that you did not send comes back when you
  change the page, the step or the agent. If the engine refuses it, it stays in its box.
- **The files and the map of a pull request** say when they come from an older commit, with "Retry".
- **An ignored error comes back** with the fix that Claude proposed.
- **A server that you turn off in a thread stays off** when its name has a space or a point.
- **A push that stopped before its pull request** can be sent again. The app still proposes the pull request.
- **The thread says why a commit or a push failed**, with all the words of Git.
- **A message does not leave without its folder.** If the app cannot make the worktree of a thread, the message fails
  and says why.
- **"Free some room" on a review** makes a summary and keeps the conversation of the review.
- **A parent repository moves its submodule in the folder of the thread**, not in your clone.
- **"Edit and rerun" and "Restore" touch only the files of the messages that go.** The other files stay as they are.
  The switch names the files that go back, because your own changes in them go too. When you keep the files, Claude
  learns which ones are still changed, and Ship still sends them.
- **You can change a message that you sent during the work.** "Edit and rerun", "Resume from here" and "New thread from
  here" refused it. If the app cannot rerun a message, your new text goes to the message box.
- **A message that did not leave goes with your next one.** Claude got only the last message. A message to a step that
  Claude did not read starts this step with its task.
- **A message that you put in the queue just after a stop leaves.** It stayed above the message box.
- **A message after an early stop has its folder.** If you stopped a thread while the app made its folder, the next
  message failed with "a branch already exists".
- **A stop before your message left says "Not sent. Claude did not read it."**
- **A thread keeps its folder after a question.** Two threads no longer work in the same folder. A plan that starts
  beside the work of another thread gets its own worktree too.
- **Ship says that it pushes to the open pull request**, and you can turn the push off. The button is "Commit and push",
  and "Follow the checks" works there too.
- **Messages keep their order after a crash of Claude.** A message that Claude did not read leaves first, then the ones
  that wait, then a new one.
- **"Send now" puts the message at its place in the thread**, before the ones that still wait. "Edit and rerun" after it
  now goes back to the right answer of Claude.
- **A message shows one time after "Resume from here"**, and the menus of the thread work again.
- **A review that you stop is not done.** If Claude wrote no point and gave no conclusion, the pull request goes back to
  where it was. "Claude found nothing" shows only when Claude read it to its end.
- **A comment that you leave out gives your pull request back.** "Address" shows also beside a comment that you did not
  send.
- **The comments of a pull request load again** when the forge answers again. A double click on "Take back" shows no
  error.
- **`@` finds the files in a thread that just started.**
- **A change of a waiting message is not lost** when the message leaves at the same time, or when you edit another one.
  After a stop, a message that did not leave says that Claude did not read it. "Do it again" on a step keeps it for the
  next run.
- **What Claude wrote before a crash stays in the thread.**
- **"Skip" on a question that nobody waits for** closes it, without a new message to Claude.
- **An archived thread comes back** when you write in it, with "Undo", or with "Restore" in the search. It takes back
  the review that it had joined.
- **All the changed files of the worktree of a thread leave with its pull request**, also the ones that you changed by
  hand.
- **A comment on a line follows this line after a push**, also when Claude did not review the pull request. If the line
  is gone, the comment says it.
- **A point of Claude goes on the line that has its text.** The app refuses a point on a file that the pull request
  does not change.
- **Claude knows each change of its points**: the ones that you put back, the ones whose kind you changed, and the ones
  that a push moved. A second pass starts with the list of what changed.
- **An answer to your remark gives the review back to you**, also when the author wrote it from another app.
- **A double click on "Address" or "Fix"** asks Claude one time.
- **The notice of a review goes away** when you open the review. The next question stays in the workspace of the window.
- **A file with a new name** counts one time in Ship.

### Development

- `zbus` and `zvariant` have the corrections of `RUSTSEC-2026-0740` and `RUSTSEC-2026-0741`: a message on D-Bus could stop
  a program.
- New screens for `./dev shot`: `ask`, `works`, `tickets`, `questions`, `agents`, the steps of a ticket and their
  states.
- The crates `tracker` and `fake-jira` hold the client of the tickets and the false Jira of the tests.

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
