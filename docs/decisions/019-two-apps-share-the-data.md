# Parley and Parley Dev share the data

Decided on 2026-12-18. Built.

## Context

The person who makes the app uses the release every day. A change of the sources needs a test on the real threads,
with the real settings. Two copies of the data drift apart. A setting that changes in one copy is missing in the other.

The two apps are often two versions. The newer one can rename a setting, add a field to an object or change the schema.
The older one must still start, and it must not delete what the newer one wrote.

## Decision

- **Two apps, one data.** A build of the CI is Parley. Any other build is Parley Dev, with its own name, mark and dock
  entry. `./dev install` installs only Parley Dev. Both use the same state folder and the same settings file.
- **One engine at a time.** Two engines on one database would run the same thread twice. The last window that opens
  takes the data. The other engine ends its turns, then stops. Its windows say which app took the data, and a button
  takes it back.
- **A table of renamed settings.** The program reads the new name, else the old one, and writes both. A change of type
  or of meaning takes a new name, because the older program reads the old name with its old meaning.
- **Unknown fields stay.** A program that writes a row again keeps the fields that it did not read. A row that it
  cannot read stays in the database, and the program starts without it.
- **Migrations for two versions.** Each migration says if an older program can still use the database. A removal or a
  rename takes two releases: the first one reads both forms, the second one removes the old form.
- **A guard in the CI.** The engine of the last release opens the data that the new build wrote. A failure stops the
  release.

## Options

| Option | Advantage | Limit | Choice |
|---|---|---|---|
| Shared data, one engine at a time | One set of threads and settings. Each app works on all of it | Each change of a stored type must stay readable by the release | Chosen |
| A copy of the data for Parley Dev | No risk for the data of the release | Two sets of threads, and settings that drift apart | Refused |
| Two engines on one database | Both apps work at the same time | Two engines run one thread, and their states differ | Refused |
| Parley Dev reads only, and never writes | No risk for the data | A test of a change cannot run a thread | Refused |

## Result

- A new value of an enum in a stored type makes its row unreadable for the release. The release then sets the row
  aside. Add such a value only when the release can live without the row.
- A rename of a setting goes in the table `RENAMED` of `crates/engine/src/config/merge.rs`.
- A migration that removes or renames is set with `older_programs_read: false`. The release then refuses the database
  and asks for an update.
- A switch between the two apps waits for the turns that run.
