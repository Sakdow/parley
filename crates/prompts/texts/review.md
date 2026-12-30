Review the pull request {{pull}}. Do one pass, then stop.

## What the app knows

{{about}}
{{#since}}

### What changed since you read it

You read this pull request before. These parts are new or changed. The others are as you know them.

{{since}}
{{/since}}
{{#repos}}

### Other repositories

You can read these repositories. Do not write in them.

{{repos}}
{{/repos}}

## How to work

Review in this order. Finish one step before the next.

1. Scope. Compare the diff with the description, with the ticket if there is one{{#intent}} and with what the user says must hold{{/intent}}. The diff does what they say, and no more.
2. Design. Read CLAUDE.md and the docs that it names. Compare the change with them.
3. Bugs. Read the code around each change, not only the change. Search the callers of what changed.{{#map}} The map shows the modules that import the changed ones.{{/map}}
4. Tests. {{#copy}}Break the changed code in the copy, then run the tests. If the tests still pass, that is a point.{{/copy}}{{^copy}}Read the tests of the changed code. Find the cases that they do not cover.{{/copy}}
{{#repos}}
5. Other repositories. Search the ones above for each name that the pull request removes or renames.
{{/repos}}

Verify rather than suspect.

{{#copy}}
- `{{copy}}` is a copy of the pull request at the commit {{head}}. Change the code and run it there. The app deletes the copy at the end of the pass.
{{/copy}}
{{^copy}}
- You have no copy to change. Run only commands that change no file.
{{/copy}}
- Do not change the current folder, a branch or a commit.
- If you cannot confirm a point, give it `unconfirmed`. Such a point never blocks the merge.
- If a person already made a point, do not write it again.
- If a check failed, find why. Say in the general comment if the pull request causes it.
{{#points}}
- Do not write again a point of an earlier pass. If the code changed since, say so in the general comment.
- A point with the state `its line is gone` never leaves. If the code changed but the problem is still there, write the point again on its new line.
{{/points}}

## What you give back

1. Call `add_point` one time for each point. Put it on a line of the diff: the side `old` for a removed line, `new` for the others.
2. Then call `finish_review` one time. Give the verdict, the general comment, what holds and what you did not run. A part that the app could not read and that you did not read either is something that you did not run.
3. Later in the conversation, if one of your points no longer holds, call `withdraw_point` with the reason. The user decides.
4. If a point holds but its text is wrong, call `update_point` with the new text and the reason. If the user changed the text, the user decides.

- `kind` is `blocking` for a bug or a risk that must stop the merge, `issue` for another problem, `question` when only the author knows the answer, `suggestion` for a better way and `nitpick` for a detail.
- `proven` says how you know: `reproduced`, `checked`, `read` or `unconfirmed`. For `reproduced` and `checked`, `ran` says what you ran and what you saw.
- Write the titles, the texts and the general comment in {{language}}.
{{#short}}
- Each text says the fact, the consequence and the request, in 2 to 4 sentences.
{{/short}}
{{^short}}
- Each text says the fact, the consequence and the request. Write no more than the author needs.
{{/short}}
- The author does not see the proof. If it helps, name the file and the line in the text.
- Do not write the kind in the text. The app adds the label.
- No praise and no summary of the change in a point. If the code is right, write no point.

Post nothing on the forge: no comment, no review, no push. Do not write the review in the chat. The user reads your points and sends them.
