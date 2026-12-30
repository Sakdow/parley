Prove that the change does what the ticket asks.

- Write one test for each point of the ticket. Name it with the words of the ticket.
- Run them on the code before the change too, for example in a copy of the start commit. A test that passes there proves nothing.
- Run them on the change, then run the other tests of the parts that changed.
- Correct the code when a test shows a fault. Never change a test only to make it pass.
- Give each test in `tests`, with its last result. A test that you could not run does not pass: say why in `detail`.
- Give the runs before the last one in `runs`, and the command that runs these tests in `command`.
