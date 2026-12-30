# Design system

The crate `ui` has all that a screen needs: colors, texts, icons, motion and components. A screen takes its parts from
`ui::prelude`. `./dev check` refuses a raw color and a raw text size in `window`.

`./dev gallery` shows all the parts, in dark and in light.

## Direction

A quiet tool for long days. Greys make the structure and the text makes the order. There are few boxes and one accent.

- **One accent.** The orange says only one thing: this waits for you. A screen without a pending question has no orange.
- **One primary button** on a screen. It is the inverse of the background and not orange.
- **No decoration.** An animation explains where a part comes from. A part that you use often has no animation.
- **Nothing moves** when a text arrives. The live text grows at the end only.
- **The mark.** An owl whose eyes are two voices that send waves to each other. Your voice is on the left, in the color
  of the text. The voice of Claude is on the right, in teal. The teal is in the mark, in a wait, on a step where Claude
  works, on the count of the agents and on the icon of `CLAUDE.md`. It always says "Claude".
- **The form says the kind.** A ticket has a tinted square with an icon. A pull request has the round face of its author.
  A thread has a bubble. Only an agent has a face with eyes.
- **Five mark hues.** Blue, violet, rose, amber and sage tell people and repositories apart. A name always gets the
  same hue. The hues also give the kind of a file on its icon, and they color the notes of a Markdown text. A hue is never
  the only sign: the name or the letter stays beside it. Only the orange says that something waits.
- **Workspace signs.** A hue, a drawing and an emblem tell the windows apart. They come from the name, and the user can
  change them. They stay quiet: the drawing fades before the name, and the band takes 5 % of the hue.

## Colors

`cx.colors()` gives a role and never a name of a color. A change of one role touches no other role.

| Role | Use |
|---|---|
| `window` | The top bar and the sidebar |
| `pane` | The work area |
| `raised` | A message, a card, a menu |
| `hover`, `active` | A row under the mouse, the selected row |
| `line`, `line_strong` | A separation, the edge of a part that you can click |
| `text_strong`, `text`, `text_soft`, `text_faint` | Four levels of text. The strong one is for a title, the name of a row and a button |
| `signal`, `signal_text` | The accent, and the accent as a text |
| `claude` | The voice of Claude in the mark, in a wait and on what Claude does now |
| `face`, `eyes` | The face of an agent and its eyes |
| `dev_build` | A build for development: the line at the top, the badge, and the voice of Claude in the mark |
| `inverse`, `on_inverse` | The primary button and its text |
| `added`, `removed` and their `_back` | A diff |
| `link`, `selection` | A link, a selected text |
| `keyword`, `string`, `function`, `number`, `type_name`, `comment`, `punctuation` | Code |
| `hues` | The five mark hues. `hues.of(name)` gives the hue of a name, `hues.at(index)` a hue that the user chose, `hues.behind(hue)` its background |

A theme is three values: a base, an accent and a contrast. The user can change all three. The app moves a text color
until its contrast ratio is 4.5 on its background, so each choice stays readable. Tests measure these ratios. The main
text is not pure white or pure black: about 12 to 14 on the pane, so long reading does not tire the eyes.

## Text

| Function | Size | Use |
|---|---|---|
| `type_page` | 22 | The title of a page |
| `type_title` | 14, medium | The title of a part |
| `type_message` | 15 | What people and Claude write |
| `type_page_text` | 14 | The text of a page in Markdown, such as a file or the description of a ticket |
| `type_body` | 13 | Rows, buttons, labels |
| `type_small` | 12 | The second line of a row |
| `type_code` | 12.5 | Code |
| `type_key` | 11 | A key of the keyboard |

The fonts are Geist and Geist Mono, under the OFL license. The user can choose others. Numbers have the same width, so
a count does not move the text beside it. A conversation is at most 660 px wide.

## Space

Distances come from a base of 4. The space in a group is smaller than the space between two groups.

| Constant in `size` | Pixels |
|---|---|
| `SIDEBAR` | 260 |
| `TOP_BAR`, `TAB_BAR`, `SUBJECT_HEAD` | 44, 40, 64 |
| `NAV_ROW`, `TREE_ROW`, `CODE_LINE` | 30, 26, 20 |
| `ROW_TWO`, `ROW_ONE` | 60, 40 |
| `BUTTON_TEXT`, `BUTTON`, `BUTTON_SMALL` | 30, 28, 26 |
| `ICON`, `ICON_SMALL`, `TAG` | 16, 14, 20 |
| `RADIUS_SMALL`, `RADIUS`, `RADIUS_FIELD`, `RADIUS_CARD`, `RADIUS_FLOATING` | 5, 6, 8, 10, 12 |
| `BOARD`, `PAGE`, `READING` | 1040, 1000, 720 |
| `TALK`, `WRITE` | 660, 688 |
| `BOARD_MARGIN`, `PAGE_MARGIN`, `PAGE_SIDE` | 28, 24, 236 |

A page that lists works takes `BOARD`, because its rows have columns. A page that the user reads takes `PAGE`, and its
text takes `READING`. A conversation takes `TALK`, with a thread or with an agent. The box where the user writes takes
`WRITE`, so its text starts where the conversation starts.

## Components

| Part | Use |
|---|---|
| `Button` | An action. Variants: `primary`, `quiet`, `small`, `icon`, `round`. States: `disabled`, `busy`, `selected` |
| `CopyButton`, `command_line` | Copies a text and says it for two seconds, a command to run in a terminal |
| `Row` | A line of a list that you can click. `boxed` draws a frame around it, `hint` shows its keys on hover |
| `two_lines`, `card_rows`, `plain_rows` | A title with its detail, rows in one card, rows without a card |
| `LensHead` | The header of the panel: Back, Forward, the name of the subject and its detail, its actions, then the buttons of the panel |
| `Segmented` | A choice between two to four values. `counted` adds a number to a value |
| `Pager` | One item among others, `‹ 3 of 7 ›`, with the keys that go to the one before and after it |
| `Switch` | A setting that is on or off. On is filled in the color of the main action, off is an outline |
| `CheckRow` | A line that the user ticks: a box, a title, a mark and a detail at the end. Without `on_toggle` it shows no box and the reason instead |
| `Stepper` | A number between a minus and a plus. A click moves it by one step, Shift and a click by ten |
| `Field`, `text_area`, `field_area` | A text of one line, a text of several lines, the same in a `write_box` |
| `code_editor` | The code editor |
| `markdown`, `markdown_soft`, `prose` | A short text in Markdown, the same in a quiet color, a text that fills a column. See [Markdown](#markdown) |
| `Document` | A Markdown file as a page that scrolls, with the facts at its top, its titles as targets of links and the images of its repository |
| `DiagramView` | One Mermaid diagram on a whole page: the wheel zooms, the mouse moves the drawing, `0` fits it |
| `Menu`, `floating`, `floating_at`, `tip`, `with_menu` | What opens above the page. `with_menu` holds a button and the menu that floats from it. `Menu::keyboard` moves in the menu with the arrows. A `disabled` item shows the reason in its detail |
| `Toast`, `ToastLine`, `Banner` | A failure that goes away, what the user just did with "Undo", a news that stays. `Banner::leaves` draws a line that gets shorter until an action leaves. `Banner::bare` shows only words, without a mark |
| `over_page`, `Stand` | A window over the page, at a place that stays the same: in the middle, under the limits, or at the side |
| `Notice` | A card at the bottom of the sidebar: what happened outside the page, its action and "Later" |
| `Empty` | A page with nothing: the reason and what to do |
| `board_nothing` | The same under the head of a list, in words only |
| `Meter`, `Dot`, `Waves` | A gauge, a state, a wait |
| `Avatar`, `RepoMark`, `ChangeLetter` | A person or Claude in a disc, a repository in a square, the letter of a changed file. The first two take the hue of the name |
| `NavRow`, `SideRow`, `side_title`, `side_foot` | A page of the app in the sidebar, a conversation under it, the name of a group, the foot |
| `Crumbs` | The path of the page in the top bar |
| `WorkMark` | The mark of a ticket, of a pull request or of a thread |
| `board_page`, `board_head`, `board_title`, `WorkRow` | A page of lists: its head, the name of a group with its count, a row with what waits and its action |
| `SubjectHead`, `SubjectFact`, `SubjectChip` | The head of a ticket, of a pull request or of a thread: its mark, its title, its facts on one line, its chips and its actions. `SubjectFact::open` holds the menu of a fact, under it |
| `SubjectTabs`, `SubjectTab` | The tabs under this head. A tab says what it holds, and shows waves while Claude works in it |
| `StepLine` | The steps of a work on one line: an icon for each one that ran, a dot for the others |
| `WorkSplit`, `result_page`, `result_bar`, `ResultLine` | The result of a step beside its conversation, the page of the result, the line above it, one problem or one test |
| `ticket_answers`, `result_strong` | The closed questions of a ticket with a line between them, the answer under a question |
| `result_label`, `run_line`, `result_words`, `code_word` | The quiet name of a list in a result, one run of the tests with its counts, words on one line, a name of the code among them |
| `TaskCard`, `parting`, `old_band` | What Claude got for a step, the start of a step in the conversation, the line above a result that can be wrong |
| `RoundTrack`, `RoundCard`, `RoundBar` | The steps of a review, what the pull request asks, the bar that sends |
| `map_surface`, `MapNode`, `map_lines`, `MapBadge` | The map of a pull request: the surface that the user moves, a part, the lines between the parts, the count of comments or the step on a part. `MapCamera` has the place and the scale of the drawing |
| `map_card`, `map_changes`, `map_picked`, `map_way` | The card beside the map: the list of the changes, the part that the user picked, the way to a comment |
| `RemarkRow`, `RemarkCard`, `RemarkProof` | A comment of a review in the list, open, and its proof |
| `Discussion` | A discussion of the forge, with the box that answers |
| `FieldRow`, `field_card`, `pick_menu` | A field of a ticket, the card of the fields, the menu that changes one |
| `QuestionRow`, `choice_list`, `ChoiceRow`, `advised`, `answer_box` | A question in the list, its choices, the words beside the one that Claude would take, the box for another answer |
| `AgentLine`, `PickLine`, `PageTab`, `split_page` | An agent in a list, a profile or a step in a list, the tabs of a page, a list beside what is open |
| `AgentFace`, `FaceShape`, `agent_head` | The face of an agent with its eyes, its form, the top of the page of an agent |
| `FacePicker`, `sheet_page`, `prompt_box` | The page that changes a profile or a step: the face, the sheet, the prompt |
| `TalkCard`, `WriteBox`, `talk_room` | The conversation with an agent, the box that writes to it, and the agents of one thread over the conversation of the one that the user picked |
| `CodeTab`, `FileTab`, `CopyRow`, `ChangedCopy` | The tabs of the page Code, the open files, a worktree, the changes of a worktree |
| `FilePick` | The name of the open file or of the function of the cursor, in its bar. It opens the list of the others |
| `ask_card`, `named_card`, `message_foot`, `nothing_here` | The window that asks, the ticket that it recognized, the foot of a message box, a search without a result |
| `side_panel`, `panel_group`, `PanelLine`, `context_bar`, `tool_line` | A panel on the right of the page, a group of lines, a line that opens, the bar of the context, a server with its switch |
| `dialog`, `drop_card`, `limit_line` | A dialog that asks one thing, a card under a button of the top bar, a limit with its bar |
| `sheet_body` | The part of a dialog that scrolls, between its title and its foot. Its last lines fade while others wait below |
| `Sign`, `Band`, `Emblem` | The signs of a workspace, the band at the top of the sidebar, the emblem in a square of four cells |
| `PictureViewer` | An image at the size of the window: zoom, move, copy and open in the app of the system |
| `Picture`, `picture_page`, `picture_block` | An image of the disk or a drawing in memory, over a line of facts. It fits its place or has its real size. It gives back its memory when it rests. The page fills its place, the block sits among the lines of a thread |
| `SafeSvg` | The only way to draw an SVG that is not an asset of the app. It opens no file and no address |
| `Framed` | A picture of the user in the band or the emblem, with its zoom and its move. It fills its frame and keeps its corners |
| `crumb`, `top_line` | The emblem and the name of the workspace in the top bar, the line of its hue along the top of the window |
| `HuePicker`, `look_editor`, `look_panel` | The choice of a hue (Auto, then the five hues), the band in a card over the controls of the look, the controls of the look in a panel under the band |
| `Mark`, `Wordmark`, `dev_badge` | The mark of the app, the mark with the name, the badge of a build for development |
| `icon`, `key_hint`, `section_title`, `edge_grip` | Small parts. `edge_grip` is the edge that the mouse drags to change a width |
| `whole_label` | A small text that shows whole or not at all, on a line without much room |
| `page_column`, `page_line` | The column of a page in the middle of the window, a line of a list in this column |
| `page_title`, `page_marks`, `page_link` | The head of a page: the title and its actions, the marks under the title, a link that opens elsewhere |
| `page_body`, `page_section` | The text of a page with its facts on the right, the title of a part of the text |
| `form_part` | A part of a form: a title and its help over the controls |
| `fact`, `fact_line`, `fact_group` | A fact in words, a fact with a part as its value, a group of facts with a small title |
| `label_line`, `sub_line` | A name in a column of fixed width, then its controls. The controls of a group line up. A sub line belongs to the line above it, and its name steps in |
| `StepCard` | A card in the thread. Its buttons are right under what they act on. Its rows go from edge to edge |
| `ToolLine` | One tool in the thread: its mark, what Claude did, the file or the command, its folder in grey, and how it ended at the end. Red when it failed, orange when declined, waves while it runs |
| `EventLine` | One event of the thread on one line: its icon, a sentence, who did it and in how much time, its hour. `folds` adds a chevron, for a run of tools or for an answered question. `hue` colors the icon, `quote` adds a line under the sentence |
| `TeamRow` | The agents of a turn on one line: their count, what they do, their faces, a chevron. Waves while one works |
| `lens_page`, `lens_sections`, `lens_section` | A page of the panel that scrolls in the width of reading, its sections, and one section with its small title |
| `lens_page_with`, `lens_section_with` | A page of the panel with a part that stays at the bottom, such as a box. It holds a table, so it takes the width of the panel up to `PAGE`. A section with something at the end of its title, such as filters |
| `lens_title`, `lens_scroll`, `faint_line` | The title of a subject with its lines of facts, sections that scroll without the keyboard, a line that says why a section is empty or waits |
| `file_icon` | The icon of a file or of a folder, from `FileIcon::of` or `FileIcon::folder`. Faded for a file that Git ignores |
| `FileLine` | A file of a pull request: a check when the user read it, its icon, its name and its folder, its comments, its added and removed lines |
| `TurnFiles`, `FileChip`, `line_counts` | The files of a turn on one line: their count and size, "Review", then a chip for each of the largest files, with its added and removed lines |
| `PlanList`, `PlanMark` | The numbered steps of a plan, with the one that runs |
| `QueuedMessage` | A message that waits for the end of the turn. A dashed edge at rest, a solid edge in its editor |
| `OutputBlock`, `shown_lines` | What a tool gave back as a text. A long text opens in place, a failed command shows its end. `start` says that the text is only the start of the whole one |
| `Tag` | A short label with an optional dot of its tone, or of a hue of its own |

A page that the user reads uses one model: an error, a pull request. The head has the title, a line under it and
the marks of the state. The actions are on the right of the title. The text is on the left, and the facts are in a
column of 236 px on the right. In a narrow place, the actions go under the title, and the facts go above the text.

Each part that you can click has these states: rest, hover, focus, pressed and disabled. It also has a role and a name
for a screen reader.

## Markdown

All the texts in Markdown have one style. The module `prose` of `ui` holds it.

| Part | Look |
|---|---|
| Title | 18, 15 and 14 px on a page, 18, 16 and 15 px in a conversation |
| List | The marks are at the left edge, in the faint color |
| Link | The color of the text, with a line under it |
| Code in a sentence | On the `hover` surface, at 12.5 px |
| Block of code | On the `window` surface, without a head. The language and the copy button show under the pointer |
| Table | No frame. A line under the head and between the rows |
| Note, such as `[!NOTE]` | A line of 2 px and a title in its hue. Never the orange of the signal |
| `<details>` | A title with a chevron. A click opens the part in place |
| Mermaid block | The drawing in a frame, at most 480 px high. Under the pointer: Source, Copy, Expand |
| Image of the repository | At most the width of the column |
| Image of the web | Its text and a link. Nothing loads from the network |

The crate `diagram` draws the diagrams with the colors and the fonts of the look on screen. The work runs beside the
window. While Claude writes a block, its source shows. A link opens the browser only for the web and for mail. A link to a
file opens the panel.

## Icons

The icons are in `crates/ui/assets/icons`. They have a grid of 16 px and a line of 1.35 px. An icon alone in a button
needs a name, because the tip and the screen reader use it.

The icons of the files are in `crates/ui/assets/files`. They come from Catppuccin vscode-icons, under the MIT license.
Each color of an icon is a mask, and the app gives it a hue. They have one size, 16 px. None is orange.

## Mark

The layers of the mark are in `crates/ui/assets/brand`. Each one is a mask, and the app gives it the color of its
voice. The icons for the system are in `packaging/linux`.

| Place | Part |
|---|---|
| The top bar | `Mark` at 22 px, with the badge in a build for development |
| The first page | `Wordmark` at 40 px |
| A wait | `Waves` at 14 px |

The mark keeps its form at each size. At 20 px and less, a wait has two thicker waves on each side.
In a wait, each wave lights from the source to the middle and back in 1.6 s. The graphics card animates the light, so
a wait causes no render. If the system asks for less motion, the waves stay still.

## Motion

| Function | Use |
|---|---|
| `motion::rise` | A menu or a dialog that opens |
| `motion::fade` | A part that replaces another one |
| `motion::late` | A wait. It shows only after 300 ms |

If the system asks for less motion, nothing moves.

## Words

- The text is in English and short. The users are engineers: a label has one to three words, a detail one short
  sentence at most. Remove every word that adds nothing.
- A button is a verb: "Fix", not "OK".
- An error says what happened, then what to do.
- A wait shows nothing for 300 ms, then one quiet line.
