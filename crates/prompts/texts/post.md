{{#question}}
The user answers the question "{{question}}".

{{/question}}
{{#to}}
The user writes to your subagent "{{to}}", which has ended. If a tool of yours continues a subagent, such as
SendMessage, give it this message. If not, do what the user asks yourself.

{{/to}}
{{#all}}
The user writes to all the agents of this thread. The agents that still work get it in their next team tool.

{{/all}}
{{text}}
