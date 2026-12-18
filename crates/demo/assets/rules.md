# Rules of this repository

- TypeScript in strict mode. No `any`.
- A test stands beside its file: `db.ts` and `db.spec.ts`.
- An integration test ends with `.integration.test.ts`. It starts a database in Docker.
- A table name comes from the user. Always pass it through `quoteIdent`.
