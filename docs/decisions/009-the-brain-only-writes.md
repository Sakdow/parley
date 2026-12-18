# The brain only writes

Decided on 2026-12-17. Not built yet.

## Context

One thread runs the brain. It decides, commits and publishes the changes. It also answers four reads, takes the
snapshots and runs the purge. All of this work waits in one queue, first in, first out.

- A Stop waits behind a snapshot of all the threads, or behind a page of 40 turns with no byte limit.
- The purge truncates the write-ahead log, with a 5 s busy timeout.
- Each step is encoded four times on this thread: object, size check, journal and wire.

The product targets are a Stop in 100 ms and a change of thread in 50 ms, on a thread of 10,000 steps.

## Decision

The brain decides, commits and publishes. Nothing else runs on its thread.

- The readers answer every read. One read transaction gives the answer and the journal seq of the answer.
- The replica notes the seq of each page that it loads. It skips a change of this thread with a smaller or equal
  seq, because the page already has it.
- A page with a seq smaller than the last change that the replica applied is late. A change in between can be
  missing from it, so the replica asks for the page again.
- The brain has two queues. It empties the urgent queue first.
- The brain sends the urgent effects before it sends the changes to the windows.
- The purge has its own connection and a passive checkpoint.
- A change is encoded once. The object, the journal and the wire use the same bytes.
- A thread page ends at a number of steps or of bytes, not of turns.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| Reads on the brain | One order for all the work | A Stop waits behind the reads | Refused |
| Reads on the readers, with the seq of the answer | The brain is free. The replica stays exact | The replica compares seqs, and a late page costs a second read | Chosen |
| A copy of the state for each read | No database read | Memory grows with each window | Refused |

## Result

- A test measures a Stop during a snapshot of 5,000 threads. The work starts only if this Stop takes more than 100 ms.
- The Stop ends in less than 100 ms.
- A test opens a thread of 10,000 steps. The first page has at most the step or byte limit.
