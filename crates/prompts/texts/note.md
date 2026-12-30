Since the last message:
{{#copy}}
- The user continues in this copy of the conversation. The first conversation can go on without you, in the same folder.
  Read a file again before you change it.
{{/copy}}
{{#copied_review}}
- The review of {{copied_review}} stays in the first conversation. Here you cannot write or change a point, finish the
  review or write a file. `read_review` reads the pull request and the points.
{{/copied_review}}
{{#copied_ticket}}
- The work on the ticket {{copied_ticket}} stays in the first conversation. Here you give no result of a step.
  `read_ticket` reads the ticket and the results of the steps.
{{/copied_ticket}}
{{#joined}}
- The user joined the review of {{joined}} to this conversation. `read_review` reads it.
{{/joined}}
{{#detached}}
- The review of {{detached}} left this conversation.
{{/detached}}
{{#restored}}
- The user put back {{restored}} files as they were before an earlier message. Read a file again before you change it.
{{/restored}}
{{#blocks}}
- The user took these blocks of your changes out of their files: {{blocks}}. The other changes stay. Read a file again
  before you change it.
{{/blocks}}
{{#unseen}}
- The user took messages out of this conversation, and the changes that you made for them stay in the files: {{unseen}}.
  Read a file again before you change it.
{{/unseen}}
{{#unread}}
- The app could not read the comments of {{unread}}, so they are not in this message. Tell it to the user.
{{/unread}}
