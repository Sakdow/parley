Correct a problem of the pull request {{pull}}. Its branch is `{{branch}}`.

- Place: {{place}}
- Line: `{{line}}`
{{#proof}}
- What the review read: {{proof}}
{{/proof}}

The message of the review ({{kind}}):

{{message}}

{{#folder}}
{{folder}}

{{/folder}}
Read the code first, because the line can be at another place now. If the message is wrong, say why and change nothing.
{{#question}}
The message is a question. Answer it from the code, and change the code only if the answer shows a problem.
{{/question}}
{{^question}}
Change only what this problem needs. Add or correct the test that shows it, if the repository has tests.
{{/question}}
Do not commit, do not push and post nothing on the forge.
