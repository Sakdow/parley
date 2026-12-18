Get my pull request {{pull}} ready to merge.

{{pull_request}}
{{#conflict}}

The branch `{{branch}}` has a conflict with `{{base}}`.
{{/conflict}}
{{#remarks}}

These remarks wait for an answer:

{{remarks}}
{{/remarks}}
{{^remarks}}

No remark waits for an answer.
{{/remarks}}

First say in one line for each point what you will do. A remark can be wrong: say so and keep the code. Then change the code. Do not commit, do not push and post nothing on the forge.
