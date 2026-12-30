{{#has}}
The folder `{{path}}` has the last commit of the pull request {{pull}}, {{head}}. It is on {{folder}}.
{{#apart}}
The branch of the pull request is `{{branch}}`, and this folder is not on it. The app sends the change of this conversation on another branch, with a pull request of its own.
{{/apart}}
{{/has}}
{{^has}}
{{#path}}
CAUTION: The folder `{{path}}` does not have the last commit of the pull request {{pull}}, {{head}}. It is on {{folder}}.

{{#why}}
The app could not get this commit: {{why}} Tell it to the user with `ask_decision` before you change code there.
{{/why}}
{{^why}}
{{#own}}
- If the folder is on the branch `{{branch}}` and has no change, run `git merge --ff-only {{head}}` in it.
{{/own}}
{{^own}}
- Do not move the branch of this folder to the pull request.
{{/own}}
- Else read the pull request with `git diff {{base}} {{head}}`. Then ask the user with `ask_decision` before you change code there.
{{/why}}
{{/path}}
{{^path}}
CAUTION: No folder of this conversation has the code of the pull request {{pull}}. Ask the user with `ask_decision` before you change code.
{{/path}}
{{/has}}
