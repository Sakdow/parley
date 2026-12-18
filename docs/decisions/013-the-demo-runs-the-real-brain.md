# The demo runs the real brain

Decided on 2026-12-17. Not built yet.

## Context

The demo answers the window without the engine. The window tests use it, so it is a second engine with its own
answers.

- It answers a thread query without paging, so a page never says that there is more.
- Its frames skip JSON.
- It drops the effects that it does not know.
- A new query is written twice, once in the engine and once in the demo.

No window test meets the real engine. Paging, the catch-up after a lost connection and long threads have no window
test.

## Decision

Two steps.

1. A contract test plays one story on the demo and on the engine with the fake Claude. It compares the two replicas.
   A test fixture of 10,000 steps measures the opening and the change of thread.
2. The demo becomes the real brain loop, with a database in memory and a scripted set of effects. The effects are
   a trait, which also gives the engine its unit tests.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| Keep the demo apart | Fast window tests | Two engines that drift | Refused |
| Window tests on the real engine only | One engine | Slow tests that need processes | Refused |
| Contract test now, real brain in the demo next | One engine, fast tests | A trait for the effects | Chosen |

## Result

A query that exists in the engine and not in the demo fails the contract test.
