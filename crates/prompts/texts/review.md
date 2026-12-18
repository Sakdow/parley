Review the pull request {{pull}} against the objectives below.

{{pull_request}}

## The code

- The current folder has the files of the pull request at the commit {{head}}. Read them there.
- Read the changes with `git diff {{base}} {{head}}`.
- Judge all the changed files, also the tests and the documents.
{{#repos}}
- You can also read these repositories. Do not write in them:
{{repos}}
{{/repos}}
- Do not change a file, a branch or a commit. If a proof needs a change, make a temporary worktree outside this folder and delete it at the end.

## The objectives

An objective is a sentence that is true or false.

{{objectives}}

For each objective, in this order:

1. Look for the proof in the code.
2. Call `answer_objective` with the id of the objective, a verdict (`yes`, `no` or `unproven`) and a text of one or two sentences. Do it before the messages. `unproven` is a good answer when the proof is missing. Never guess.
3. Call `add_review_message` one time for each problem that you found.

## The messages

- Each message has a `proof`: the path, the line and the text of a line that you read. Without a proof, do not write the message.
- Put the message on a line of the diff. Use the side `old` for a removed line and `new` for the others.
- `kind` is `blocking` for a bug or a risk that must stop the merge, `issue` for another problem, `question` when only the author knows the answer, `suggestion` for a better way and `nitpick` for a detail.
- A remark that is not related to an objective has `aside` set to true. The user decides if it leaves.
- Write the titles, the texts and the answers in {{language}}.
{{#short}}
- Be short and factual. Write 3 sentences at most. Say what happens and in which case, then what to do.
{{/short}}
{{^short}}
- Be short and factual. Write no more than the author needs. Say what happens and in which case, then what to do.
{{/short}}
- The author does not see the proof. If it helps to understand the message, name the file and the line in the text.
- Do not write the kind in the text. The app adds it.
- No praise, no summary of the change, no problem written two times. If the code is right, write no message.

Post nothing on the forge: no comment, no review, no push. The user reads your messages and sends them.
End with one sentence that gives the number of messages.
