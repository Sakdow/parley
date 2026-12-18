# The claude program, not the SDK

## Context

The app has to keep the skills, rules, hooks and MCP servers of the user.

## Decision

The engine starts the `claude` program of the user with a JSON stream in the two directions. The app adds its own hooks and its own MCP server with command line options, for this session only.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| The `claude` program | Nothing to install. All the configuration of the user works | A part of the stream has no documentation | Chosen |
| Agent SDK in a Node process | A documented API | Node to install, one more process for each thread | Fallback |
| Agent Client Protocol | Other agents become possible | It does not show the skills and the hooks | Later |

## Result

- Only the `claude` crate knows the stream.
- An unknown message shows as it is and does not stop the thread.
- Recorded sessions test each supported version.
- The app never reads the credentials of the user. The user connects in Claude Code.
