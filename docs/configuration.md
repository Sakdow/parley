# Configuration

You can change each text that the app sends and each value that it uses. The settings page does it, and these files do
it too. The app reads a file again when it changes, so a restart is not necessary.

The app writes this guide in the folder of the settings. Claude reads it when you ask for a change of the settings.

## The folder

| System | Folder |
|---|---|
| Linux | `~/.config/parley` |
| macOS | `~/Library/Application Support/parley/config` |
| Windows | `%APPDATA%/parley` |

| File | Content |
|---|---|
| `settings.json` | The settings that are different from the default values |
| `prompts/<key>.md` | A text of yours, for all the repositories |
| `repos/<owner>/<name>/prompts/<key>.md` | A text of yours, for one repository |
| `README.md` | This guide. The app replaces your changes to it |

If a repository has no forge, its folder is `repos/<name>`.

Parley and Parley Dev read the same folder. A line that one app does not know stays in the file. If a setting has a new
name, the file keeps it under the old name too, so an older app reads it.

## The texts

A text is a file in Markdown. To change one, write your own file with its key. To get the original text back, delete the
file. The settings page shows the original text and the difference.

| Key | When the app uses it |
|---|---|
| `system` | Claude Code starts in a thread |
| `message` | You send a message |
| `note` | Something changed in the thread between two messages |
| `post` | You post in the swarm and no agent at work reads the post |
| `recap` | Claude Code lost the conversation of the thread, for example after its repository moved |
| `turn_report` | Claude ends a turn that changed files and did not call `report_turn` |
| `summarize` | You start again from a summary |
| `fresh` | The new thread starts from the summary |
| `review` | A pass of a review starts |
| `fix` | You click "Fix" on a message |
| `shorten` | You click "Shorten" on a message |
| `treat` | You open a thread on a pull request of yours |
| `branch` | The app proposes the name of a branch |
| `commit` | The app proposes the message of a commit |
| `pull_request_title` | The app proposes the title of a pull request |
| `pull_request_body` | The app proposes the description of a pull request |
| `submodule_commit` | A delivery moves a submodule in its parent |
| `checks` | You click "Fix with Claude" on the checks of a pull request that failed |
| `study` | Claude studies an error of the app |
| `cure` | Claude corrects an error of the app |
| `tool.<name>` | Claude reads the description of a tool of the app |

### Values

A text can have values between braces. The settings page gives the values of each text.

| You write | The app writes |
|---|---|
| `{{pull}}` | The value |
| `{{#short}}` … `{{/short}}` | The part between the two, if the value is not empty |
| `{{^short}}` … `{{/short}}` | The part between the two, if the value is empty |
| `{{! a note }}` | Nothing |

- In the text of one repository, `{{general}}` is your text for all the repositories. Use it to add a rule to this text.
- If a text has an error, the app sends nothing. It shows the line of the error.
- A value is never read as a text with values. The title of a pull request cannot change your text.
- Some protections are in the app and not in a text. In a review, Claude has no tool that writes a file, also if you
  change its text.

## The settings

This file changes three settings. The others keep their default values.

```json
{
  "theme": "system",
  "review": { "language": "en", "hold_secs": 10 }
}
```

- If a line has an error, the app ignores this line only. The settings page shows it.
- If the file is not correct JSON, the app changes nothing and does not write in the file.
- If a number is too small or too large, the app uses the nearest correct number.

### Limits of memory

A limit is a part of the memory of the computer, such as `50%`, or a size, such as `8 GB` or `512 MB`. The text `none`
removes the limit. A new limit applies to the programs that start after the change.

If a program is over its limit, the system stops the largest process of its group. It is often a command, and the program
that started it continues. The app shows what stopped. The limits need systemd, so they have no effect on macOS.

### Look

| Setting | Default | Meaning |
|---|---|---|
| `theme` | `dark` | `dark`, `light` or `system` |
| `contrast` | 1.0 | From 0.8 to 1.3 |
| `text_size` | 1.0 | From 0.85 to 1.2 |
| `colors.dark.base`, `colors.light.base` | `null` | The color `#rrggbb` that gives the greys |
| `colors.dark.accent`, `colors.light.accent` | `null` | The color `#rrggbb` of the buttons and of the selection |
| `fonts.text`, `fonts.code` | `null` | The name of a font of the system |
| `detail` | `normal` | The work of Claude in a thread: `normal`, `detailed` or `full` |
| `group_tools` | `false` | While Claude works, the tools between two texts show in one line that opens. A finished turn folds in the normal detail anyway |
| `output_lines` | 12 | The lines of a tool output before it opens with a click. From 3 to 200 |
| `shortcuts` | `{}` | The keys of an action, by its name. An empty text removes the keys |
| `alerts.context` | 80 | The percentage where the gauge of the context becomes orange |
| `alerts.limits` | 75 | The percentage where the gauges of the plan become orange |

### Setup

| Setting | Default | Meaning |
|---|---|---|
| `setup_later` | `[]` | The needs that the app does not ask for at start: `identity`, `forge` or `language.<name>`, such as `language.go`. The page "Setup" still shows them |

### Notifications

| Setting | Default | Meaning |
|---|---|---|
| `notify.pull_arrived` | `true` | A pull request waits for your review |
| `notify.messages_ready` | `true` | The messages of a review are ready |
| `notify.remarks` | `true` | A person wrote on your pull request |
| `notify.decisions` | `true` | Claude asks a question |
| `notify.turns` | `true` | A thread finishes the work that you asked for. The notification counts the files to read |

### Claude Code

| Setting | Default | Meaning |
|---|---|---|
| `claude.binary` | `null` | The path of `claude`. `null` looks in the usual places |
| `claude.model` | `null` | The model of a new thread. `null` uses the one of Claude Code. An alias such as `opus` follows the newest version |
| `claude.mode` | `auto` | The mode of a new thread: `auto` or `plan` |
| `claude.effort` | `null` | The effort of a new thread: `low`, `medium`, `high`, `xhigh` or `max`. `null` uses the one of Claude Code |
| `claude.args` | `[]` | Arguments to add to the command |
| `claude.env` | `{}` | Variables to add to the environment |
| `claude.tasks` | `true` | Claude keeps a task list, which the swarm shows. Claude Code gives its task tools only to some models by itself |
| `claude.memory` | `50%` | The memory of one Claude Code process, with the commands that it starts |
| `claude.idle_mins` | 10 | Minutes without work before the process stops. The next message starts it again |
| `claude.limits_mins` | 5 | Minutes between two reads of the gauges of the plan while a window is open. Zero reads them only after a turn |
| `rules.check_hours` | 24 | Hours between two searches for rules that are no longer true |
| `rules.questions` | 3 | Questions that one search can ask. Zero stops the search |
| `rules.tree_secs` | 60 | Seconds that the engine keeps the folders and files of a repository. A change on the disk ends it sooner |

### Forge and reviews

The token is not in the file. It is in the keyring of the system.

| Setting | Default | Meaning |
|---|---|---|
| `forge.url` | `null` | The address of the forge |
| `forge.poll_secs` | 60 | Seconds between two reads of the forge |
| `forge.muted` | `[]` | Repositories that the Reviews page does not show |
| `review.language` | `fr` | The language of the messages |
| `review.conventional` | `true` | Put the kind in front of a message, such as `issue (blocking):` |
| `review.short` | `true` | Messages of 2 to 4 sentences |
| `review.hold_secs` | 5 | Seconds during which you can cancel a send |
| `review.apart` | `true` | The conversations of the reviews stay out of the list of threads |
| `review.map_skips` | `[]` | Folders or ends of file names that the map of a pull request does not show |

### Delivery

| Setting | Default | Meaning |
|---|---|---|
| `delivery.follow` | `true` | Follow the checks of the forge after a delivery |
| `delivery.check_every_secs` | 20 | Seconds between two reads of the checks |
| `delivery.check_limit_mins` | 60 | Minutes before the app stops to follow the checks |
| `delivery.title_chars` | 72 | The longest title that the app proposes |

### Code

| Setting | Default | Meaning |
|---|---|---|
| `format_on_save` | `false` | Format a file before its save |
| `code.programs` | `{}` | The path of a program, by its name, such as `gopls`. An empty path stops its use |
| `code.formatters` | `{}` | The command that formats an extension. It reads the text and writes the result. `$FILE` is the path |
| `code.open_with_system` | `["html", "htm", "pdf"]` | The extensions of the files that a link opens in the app of the system, such as the browser. The other files open in the panel |
| `code.test_limit_mins` | 10 | Minutes before the app stops a test |
| `code.program_memory` | `50%` | The memory of one test or of one debugger, with all that it starts |
| `code.language_memory` | `30%` | The memory of one language server |
| `roots` | `[]` | Folders where the app looks for repositories |

### Disk

| Setting | Default | Meaning |
|---|---|---|
| `keep.outputs_days` | 30 | Days that the app keeps the long results of the tools and their images |
| `keep.checkpoints_days` | 14 | Days that the app keeps a checkpoint |
| `keep.checkpoints_per_thread` | 50 | Checkpoints of one thread |
| `keep.checkpoint_file_mb` | 10 | A larger file is not in a checkpoint |
| `keep.checkpoint_total_mb` | 500 | Size of the new files in one checkpoint |

### Memory of the app

Each minute, the window process and the engine compare their memory to these limits. A memory that is not normal is an
error of the app. If the maintainer is on, Claude studies it.

| Setting | Default | Meaning |
|---|---|---|
| `memory.window` | `1 GB` | The window process stays over this limit for 3 minutes |
| `memory.engine` | `512 MB` | The engine stays over this limit for 3 minutes |
| `memory.rise` | `256 MB` | A process rises by this much and never goes back down |
| `memory.rise_mins` | 60 | The time of a rise, from 8 to 120 minutes. The lowest point of each quarter is higher than the one before |

The three limits have the same text as the limits of memory. The text `none` turns one check off.

| Key | Default | What becomes an error of the app |
|---|---|---|
| `slow.frame_ms` | 50 | A frame of the window takes longer. The error comes at most once a minute for each page. A frame alone, under twice the limit, is only a warning |
| `slow.start_ms` | 1000 | The first image of a window comes later after the launch, or the first frame of a page after its opening |
| `slow.answer_ms` | 2000 | The engine answers a question of a window later. The time of the forge and of Claude Code does not count |
| `slow.slower_percent` | 50 | An operation takes this share more time than in the version before, at the 95th percentile, in two runs |

Zero turns one of these checks off. A debug build is slow everywhere, so it checks none of them.

Each process compares its operations every 10 minutes. It keeps the times of its last 5 versions in the `timings`
folder of the state. An operation counts only with 200 measures in a run, and when it grows by 1 ms or more. One run
can share the machine with a heavy build, so two runs of the version must be slower. A span that holds a slower one is
slower too, so the error names only the shortest one.

### The app

| Setting | Default | Meaning |
|---|---|---|
| `trace` | `false` | Write detailed traces |
| `stop_secs` | 30 | Seconds after you close the last window. Then the engine stops with Claude and the language servers |
| `maintainer.on` | no maintainer | Study the errors of the app. Link a session in the app first |
| `maintainer.per_hour` | 4 | Errors that Claude studies in one hour |

### Updates

Only an app that its installer put in place updates itself. The new version opens at the next launch.

| Setting | Default | Meaning |
|---|---|---|
| `update.repo` | the repository of the build | The GitHub repository of the releases, as `owner/name`. Empty turns the updates off |
| `update.check_hours` | 6 | Hours between two looks at the latest release. `0` turns the updates off |
| `update.token_command` | `["gh", "auth", "token"]` | The program that gives a GitHub token, for a private repository. `[]` sends no token |

## What is not a setting

| Value | Reason |
|---|---|
| The limits of memory of the app | They keep the app fast with large files |
| The order of the frames and the animations | The design system owns them |
