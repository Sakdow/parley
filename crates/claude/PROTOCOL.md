# The stream of Claude Code

This file gives the messages that `claude` exchanges with a program, as the crate uses them. Anthropic does not document
all of them.

- Version: Claude Code 2.1.348, model Haiku 5.5
- Date of the runs: 2026-12-17
- Second source: the types of the npm package `@anthropic-ai/claude-agent-sdk` 0.3.348. This file says when a fact comes
  only from these types.

Each message is one line of JSON. The examples below leave out the fields that the crate does not read.

## Start

```
claude -p --input-format stream-json --output-format stream-json --verbose
  --include-partial-messages --forward-subagent-text --replay-user-messages
  --permission-prompt-tool stdio --thinking-display summarized
  --permission-mode auto --session-id <uuid>
```

- `--resume <uuid>` replaces `--session-id` for a conversation that exists. The identifier stays the same.
- Without `--thinking-display summarized`, the text of the thinking blocks is empty.
- `--replay-user-messages` sends each message of the user back, with `"isReplay":true`. See Remote Control.
- The program writes nothing before the first message of the user, unless it receives `initialize`.
- `--append-system-prompt` applies to the first request of a conversation. A resumed conversation ignores a new text.

The app sends `initialize` first. The answer comes in about 0.45 s.

```json
{"type":"control_request","request_id":"app_1","request":{"subtype":"initialize"}}
{"type":"control_response","response":{"subtype":"success","request_id":"app_1","response":{
  "claude_code_version":"2.1.348","current_permission_mode":"auto",
  "commands":[{"name":"compact","description":"..","argumentHint":".."}],
  "models":[{"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","description":"..",
    "supportedEffortLevels":["low","medium","high","xhigh","max"]},
    {"value":"claude-opus-4-8","resolvedModel":"claude-opus-4-8","displayName":"Opus 4.8","overflow":true}],
  "account":{"email":"..","organization":".."}}}}
```

The list of models comes in the order of the `/model` menu. An alias such as `opus` names the newest version of its
family. `overflow` marks an older model that a newer one replaces. The first entry has the value `default`: the app
leaves it out, because "Default model" sends no model.

CAUTION: Do not log this answer. It contains the account of the user.

If the conversation of `--resume` does not exist, the program writes this result and exits with code 1. The text is also
on the error output.

```json
{"type":"result","subtype":"error_during_execution","is_error":true,
 "startup_failure_reason":"resume_target_not_found",
 "errors":["No conversation found with session ID: <uuid>"]}
```

## A turn

```json
{"type":"user","uuid":"<uuid>","parent_tool_use_id":null,"message":{"role":"user","content":"hello"}}
```

`content` is a text, or a list of `text` and `image` blocks. The answers come in this order.

| Message | Content |
|---|---|
| `command_lifecycle` | The state of the message: `queued`, then `started` |
| `system`, subtype `init` | Session, tools, MCP servers, model, skills. It comes at each turn |
| `stream_event` | The pieces of the API: `message_start`, `content_block_delta` and more |
| `assistant` | A finished block: `text`, `thinking` or `tool_use` |
| `user` | The result of a tool, with `tool_result_meta` |
| `rate_limit_event` | The two windows of the plan. It came only with the first turn of a process |
| `result` | The end of the turn |
| `command_lifecycle` | `completed` for each message that the turn read |

The messages of a subagent have `parent_tool_use_id` and `agent_id`. They come as finished blocks, without
`stream_event`.

## A message during a turn

This was an open question. It works, and the moment decides the result.

| The message comes | Result |
|---|---|
| While a tool runs, or while a permission waits | The message joins the turn after the result of the tool. There is one `result` |
| While Claude writes its last text | The message starts the next turn. There is a second `init` and a second `result` |

The message needs a `uuid`. Without it, there is no `command_lifecycle`.

```json
{"type":"command_lifecycle","command_uuid":"<uuid of the message>","state":"queued"}
{"type":"command_lifecycle","command_uuid":"<uuid of the message>","state":"started"}
{"type":"result","subtype":"success","user_message_uuids":["<first>","<second>"]}
```

- The states are `queued`, `started`, `completed` and `cancelled`.
- `user_message_uuids` in the result lists all the messages that the turn read.
- `queued_turn_count` in the result is not reliable. It was 0 while a message waited.

## Permissions

With `--permission-prompt-tool stdio`, the program asks on its output and waits for the answer on its input. No MCP tool
is necessary.

```json
{"type":"control_request","request_id":"<uuid>","request":{"subtype":"can_use_tool",
  "tool_name":"Bash","tool_use_id":"toolu_1","input":{"command":"touch b.txt"},
  "permission_suggestions":[
    {"type":"addRules","behavior":"allow","destination":"localSettings",
     "rules":[{"toolName":"Bash","ruleContent":"touch b.txt"}]},
    {"type":"setMode","mode":"acceptEdits","destination":"session"}]}}
```

The app answers with one of these bodies.

```json
{"type":"control_response","response":{"subtype":"success","request_id":"<uuid>","response":{"behavior":"allow"}}}
{"behavior":"allow","updatedInput":{"command":"touch c.txt"}}
{"behavior":"allow","updatedPermissions":[{"type":"addRules","..":".."}]}
{"behavior":"deny","message":"Not this file."}
```

- `updatedInput` replaces the input of the call. It is optional.
- `updatedPermissions` takes a suggestion as it is. The value of `destination` decides where the rule goes: `session` or
  `localSettings`.
- The message of a refusal goes to Claude as the result of the tool.
- When the program no longer waits, it sends `control_cancel_request` with the same identifier.

A question of Claude uses the same request, with the tool `AskUserQuestion` and `"requires_user_interaction":true`. The
answer is an `allow` with the choices in the input. The key is the text of the question.

```json
{"behavior":"allow","updatedInput":{"questions":[".."],"answers":{"Tea or coffee?":"Coffee"}}}
```

### A subagent in the background

This was the second open question. The same request works. It comes after the `result` of the turn that started the
agent, and an answer 3 s later was accepted.

```json
{"type":"system","subtype":"task_started","task_id":"a0da","tool_use_id":"toolu_7","is_backgrounded":true}
{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a0da","task_type":"local_agent","description":".."}]}
{"type":"control_request","request_id":"<uuid>","request":{"subtype":"can_use_tool","agent_id":"a0da","..":".."}}
```

- `agent_id` in the request is the `task_id` of the agent. `task_started` links it to the call that started it.
- `background_tasks_changed` gives the full list each time.
- When the task ends, Claude starts a turn alone. Its `init` has no `user_message_uuids`. Its result has
  `"origin":{"kind":"task-notification"}`.
- `SendMessage` to the `task_id` of an agent that ended runs the agent again. The result of the call has
  `resumedAgentId`. The `task_notification` of this run has the `tool_use_id` of the `SendMessage` call.

## Results of tools

The content of a result is a text, or a list of blocks. A block `image` has the bytes in base64, in `source.data`. Claude
Code reduces a large image before it sends it. `tool_use_result` repeats the same bytes.

`tool_result_meta` tells a refusal from a failure.

| Case | Fields |
|---|---|
| The user refused | `"non_execution_kind":"permission-rule"`, `"permission_decision":{"source":"user_reject"}` |
| A rule refused | `"non_execution_kind":"permission-rule"`, `"refused_by":"rule"` |
| The mode refused | `"non_execution_kind":"permission-rule"`, `"refused_by":"dont_ask"` |
| A hook refused | `"non_execution_kind":"permission-rule"`, `"refused_by":"hook"` |
| A stop before the call ran | `"non_execution_kind":"user-rejected"`, `"call_ended":"stopped_before_run"` |
| A stop during the call | `"non_execution_kind":"user-rejected"`, `"call_ended":"stopped_during_run"` |

## Stop

```json
{"type":"control_request","request_id":"app_4","request":{"subtype":"interrupt","cancel_queued":true}}
{"type":"control_response","response":{"subtype":"success","request_id":"app_4",
  "response":{"still_queued":[],"cancelled":["<uuid>"]}}}
```

- The answer came in 1 ms to 6 ms. The process stays open and takes the next message.
- With `cancel_queued`, the messages that wait get the state `cancelled`. Without it, they start the next turn.
- The turn then ends with a `result` of subtype `error_during_execution`. Its `terminal_reason` starts with `aborted`.
- The messages of the stopped turn get the state `cancelled` after the result.
- If the stop comes during a text, the usage in the result is 0.
- The text that Claude was writing comes as an `assistant` message with `"aborted":true`.
- A stop also ends the background agents, unless `initialize` has `"perTaskStopAffordance":true`. Then `stop_task` ends
  one of them. This comes from the types only.

### Signals

| Action | Result |
|---|---|
| `SIGINT` during a text | The result of the stopped turn, then exit code 0 in 0.7 s. `--resume` works after it |
| `SIGTERM` to the process group | The program ends its commands, then exits with code 143 in 0.7 s |
| `SIGKILL` to the process group | The Bash command of Claude stays alive, because it has its own session and group |
| Close the input while no turn runs | Exit code 0, or 1 if the last turn was stopped |

The MCP servers are in the process group of the program.

## Other requests

| Request | Answer |
|---|---|
| `get_usage` | Windows of the plan, limits of the models, extra credits and habits. About 0.75 s, no call to the model |
| `get_context_usage` with `"detail":"summary"` | `totalTokens`, `maxTokens`, `categories` and `mcpTools`, with the tokens of each tool. About 9 ms |
| `set_permission_mode` with `mode` | `{"mode":".."}`, and a `system` message with subtype `status` |
| `set_model` with `model` | `{"model":".."}`. The value `null` gives the default model |
| `stop_task` with `task_id` | No content. A `task_notification` with the status `stopped` then ends the task. An unknown id gives `invalid_task_id`. `interrupt` does not stop a subagent in the background |
| `apply_flag_settings` with `settings` | No content. The new permissions replace those of `--settings` |
| `mcp_status` | The servers and their state |
| `mcp_toggle` with `serverName` and `enabled` | No content |
| An unknown request | `"subtype":"error"` and `"error_code":"unsupported_request"` |

The two sources of limits use different units.

```json
{"type":"rate_limit_event","rate_limit_info":{"unifiedWindows":{
  "five_hour":{"utilization":0.2,"resetsAt":1797531600},"seven_day":{"utilization":0.06,"resetsAt":1797958800}}}}
{"rate_limits":{"five_hour":{"utilization":20,"utilization_precise":20.4,"resets_at":"2026-12-17T18:20:00+00:00"}}}
```

The event has fractions and seconds. The answer to `get_usage` has percents and ISO dates.

## Remote Control

Remote Control shows the session in claude.ai and in the Claude app. The user follows it there and sends messages to
it. The official SDK uses this request for its option `enableRemoteControl`, and so does the extension for VS Code.
The documentation of the SDK does not list it.

```json
{"type":"control_request","request_id":"app_7","request":{"subtype":"remote_control","enabled":true}}
{"type":"control_response","response":{"subtype":"success","request_id":"app_7",
  "response":{"session_url":"https://claude.ai/code/session_..","bridge_session_id":"..","bridge_epoch":1}}}
{"type":"system","subtype":"bridge_state","state":"connected","bridge_epoch":1}
{"type":"user","isReplay":true,"uuid":"<a new uuid>","origin":{"kind":"human"},
  "message":{"role":"user","content":[{"type":"text","text":".."}]}}
```

- `"enabled":false` ends the link. The answer has no content.
- `bridge_state` gives `connected`, `failed` or `policy_disabled`. A failure can have `failure_kind`, for example
  `ended_elsewhere`.
- A message from the Claude app comes as a replay with a `uuid` that the app never sent. It starts a turn, as a
  message of the app does.
- The replay of a message of the app has its own `uuid`. The app ignores it.
- There is one link for each process. The link ends with the process.
- The link needs a login to claude.ai, not an API key. On a Team or Enterprise plan, an owner turns it on.
- Not tested against the real program: the order of the replay and of the `init` of its turn, and where the
  permissions of that turn go. The app accepts the two orders.

## Read-only mode

The crate uses two things together:

- The permission mode `dontAsk`
- A list of denied tools, sent with `apply_flag_settings`: `Edit`, `Write` and `NotebookEdit`

The result:

- A change applies to the running session. An empty list removes it.
- The hooks of `--settings` stay active.
- A Bash command that only reads, such as `ls`, still runs. A command that writes is refused.
- The mode also refuses an MCP tool that `--allowedTools` does not name.

## Hooks

The hooks of `--settings` run for this session only. All the inputs have `session_id`, `transcript_path`, `cwd` and
`hook_event_name`.

| Event | Other fields |
|---|---|
| `SessionStart` | `source` |
| `PreToolUse` | `tool_name`, `tool_input`, `tool_use_id` |
| `PostToolUse` | The same, with `tool_response` and `duration_ms` |
| `Stop` | `stop_hook_active`, `last_assistant_message`, `background_tasks` |
| `InstructionsLoaded` | `file_path`, `memory_type`, `load_reason`, `trigger_file_path`. From the types only |

A `PreToolUse` hook that refuses gives the text `PreToolUse:Bash hook error: <reason>` to Claude.

A `Stop` hook that prints `{"decision":"block","reason":"..."}` gives the reason to Claude, and the turn goes on. The
next `Stop` of the turn has `stop_hook_active` set to `true`.

## Conversations on the disk

The path is `~/.claude/projects/<folder>/<session>.jsonl`. `<folder>` is the working folder, with `-` in place of each
character that is not a letter or a digit. If the name has more than 200 characters, it is cut and gets a hash.

## The recordings

`tests/sessions` has the output of the real program, one file for each subject. A script replaced the paths, the
account, the identifiers and the pieces of tool inputs. The tests of this crate read all the files.

| File | Content |
|---|---|
| `2.1.348-permissions.jsonl` | Permissions, a message during a tool, a stop, an image, an MCP tool |
| `2.1.348-background.jsonl` | A message during a text, an agent in the background, a stop during a text |
| `2.1.348-modes.jsonl` | A question, the mode `dontAsk` with the writing tools denied, a message that the stop cancels |
| `2.1.348-hook-refusal.jsonl` | A hook that refuses, a command that the end of the process cuts |
| `2.1.348-resumed.jsonl` | A conversation that continues in a new process |
| `2.1.348-resume-missing.jsonl` | `--resume` on a conversation that does not exist |

To make sure that a new version works, run `cargo run -p claude --example real`. It plays a short conversation with the
installed program and stops at the first message that the decoder does not know. It uses the plan of the user.

To record a new version:

1. Start the program in an empty temporary folder with the smallest model.
2. Save its output.
3. Replace all the private data.
4. Add the files next to the others, with the version in their names.
5. Run the tests. A message that the decoder does not know makes `every_message_is_known` fail.
