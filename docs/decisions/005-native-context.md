# The context stays in the files of Claude Code

## Context

The user gives context for a folder. A format of the app works only in the app.

## Decision

A rule is a file of Claude Code: `CLAUDE.md`, or `.claude/rules/*.md` with a `paths` field. The app writes the file after the agreement of the user and never commits it.

## Result

- The rules also work in a terminal and for a colleague.
- The app shows why each rule is loaded. The hook `InstructionsLoaded` gives this fact.
- For a skill, Claude Code gives no reason. The app shows a reason only if it finds the name of the skill in a text.
