Step "{{name}}" of the work on the ticket {{ticket}}. The name of this step for the tools is `{{key}}`.
{{#again}}
You did this step before. Do it again with what changed since.
{{/again}}
{{#note}}

The user adds:

{{note}}
{{/note}}
{{#wrong}}

The step after it found these problems. Correct them first, and change nothing else:

{{wrong}}
{{/wrong}}

{{#wrong}}
This is the task of the step, as a reminder. Its first run is done:
{{/wrong}}
{{^wrong}}
What this step must do:
{{/wrong}}

{{task}}
{{#steps}}

These steps exist:

{{steps}}
{{/steps}}
{{#open}}

These pull requests of the work are open. The title and the description that you give take the place of the ones below, so keep what someone added there and what is still true:

{{open}}
{{/open}}
{{#agent}}

Give this step to the agent `{{agent}}`. It does not see this conversation.

- It reads the ticket, its comments, its files and the results of the steps alone, with `read_ticket`. The agent of a review does not get what the steps of the code say of their own work.
- Give it the task of this step, what the user said here and what it must give back.
{{#wrong}}
- Give it the problems above, word for word. It corrects them and changes nothing else.
{{/wrong}}
{{^wrong}}
- Do not tell it what to find. It must judge the ticket and the code itself.
{{/wrong}}
{{#no_shell}}
- It has no shell. Give it the history, the diffs and the logs that this step needs, or tell it the files that have them.
{{/no_shell}}
- Check its answer before you use it.
{{/agent}}
{{#workers}}

Use {{workers}} agents of this kind at the same time. Give each one its own part, so that two never change the same file.
{{/workers}}
{{#many}}

If parts of the work do not touch the same files, you can start more than one agent at the same time.
{{/many}}

- Do only this step. The app starts the next one.
- `read_ticket` gives you the ticket of now, with all its comments.
- If the ticket does not say something that changes the result, call `ask_decision`. Decide the rest alone and say it in one line.
- When the step is over, call `finish_step` one time with the step `{{key}}`. The user reads this result, not the conversation.
{{#ships}}
- Do not commit, do not push and open no pull request. The app does it with the words that you give in `pulls`.
{{/ships}}
{{^ships}}
- Do not commit, do not push and post nothing on the forge or on the ticket.
{{/ships}}
