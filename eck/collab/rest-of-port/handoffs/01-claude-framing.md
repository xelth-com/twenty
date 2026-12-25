# Handoff 01 - Claude: the cut of the rest of the port

Date: 2026-12-25. Base commit: `f9997c4c66`.

## Question

Most of the remaining effort is about to go along one plan: about twenty packages that take the engine from "73 of the
frontend's 502 operations answered" to "finished". Is the cut right: the definition of finished, the order, and four
design choices that are expensive to change later?

## Task state

- Done: phases 0-4 on Twenty v2.74.0 (records read and written natively with permissions, sign-in, state reads from an
  imported copy of a reference workspace, view writes). Oracles in the round: record replay, state replay, store-call
  net, row-rule twin, group-by twin, migration twin (`eck/docs/notes/v2.74.0-oracles.md`).
- Measured 2026-12-25: the stock frontend has 502 operation documents beside the record operations it builds at run
  time. By root field: 36 native, 37 partial, 17 refused by name, 412 answered by one generic refusal. Not served at
  all: `/rest`, files, search, record events on the live stream. State reads are a frozen import (only view rows
  change); no workspace exists without importing one from a running reference.
- Not in scope of this question: review of any package's code.

## The plan

Finished = every operation the stock frontend can send is answered natively and proved equal to the reference by an
oracle, or refused by name under a recorded decision (classes: Enterprise-licensed upstream code, which we never read;
cloud billing; the vendor's cloud; an outside service a deployment does not have; administration of the Node
deployment itself). `/rest`, files, search and live updates served. What Node's worker did around a write is done by
our own tasks. A deployment is our one service and SurrealDB, nothing else.

Each package: observe the reference, write the rule down, build it, a twin against the reference with 0 different.
- Wave 1, running in parallel now: 072 record reads still refused (cursor pages, a withheld value judged per record,
  a to-many list without a stated order); 073 write side effects (cascades of delete, destroy, restore; timeline
  activities); 074 search; 075 navigation items and page layouts written; 076a data-model writes observed; 077a
  identity and settings writes observed; 081 REST reads through the same executor; 083 locales; 085 the surface map
  (the count as a tool, every generic refusal worded from one table of decisions).
- Wave 2: 076 data model served; 077 identity and settings served; 078 files; 079 record events on the live stream;
  080 record writes still refused (upsert, merge, duplicates, nested and connect inputs, rich text as Markdown);
  084 hardening (state reads checked against the caller, a reverse proxy's address, the preflight).
- Wave 3: 081 REST writes; 082 a workspace from nothing (`workspace create`, sign-up, onboarding).
- After the first release: 090 outbound webhooks; 091 workflows; 092 mail and calendar; 093 AI chat, agents, MCP;
  094 applications; 095 admin panel, two-factor, export.
- Refused by decision, not planned: billing, the enterprise licence, SSO, row-level rule conditions, cloud domains.

## Evidence

- `eck/docs/ARCHITECTURE.md` - the phases and decisions D4 (native or refused by name), D5 (released only when equal to
  the reference), D6 (the event log is written in the write's transaction).
- `eck/docs/notes/v2.74.0-state.md`, `eck/compat/workspace-state.json` - what the state layer serves today.
- `eck/crates/crm-gateway/src/app.rs`, `proxy.rs`, `startup.rs`, `state.rs`, `native.rs` - routing by root field.

## Alternatives weighed

1. **Search**: rank at query time over the store's rows with a port of Postgres's text-search vector and rank, no
   stored index, versus an index kept on write. Preference: no index first; equality is the hard part.
2. **A workspace from nothing**: ship per release a recorded template (the state of a fresh reference workspace,
   given new ids on create, through the importer that exists) versus deriving the standard objects from upstream's
   sources as code. Preference: the recorded template.
3. **Files**: bytes on disk under the store's directory, rows in SurrealDB, addresses signed with a secret of our own,
   versus bytes inside SurrealDB. Preference: on disk.
4. **What needs a runtime we do not have** (workflow code steps and logic functions run JavaScript, applications
   install code, AI needs a model provider, mail and calendar need providers): serve the data side natively
   (definitions, lists, runs as records) and refuse execution by name, versus embedding a JavaScript runtime, versus
   an optional Node sidecar. Preference: serve the data, refuse execution, no sidecar.

Current preference: as stated under each.

## Questions

- **Q1.** Is the definition of finished sound? What would a user of the stock frontend still hit that it does not cover?
- **Q2.** Order and dependencies: what is cut wrong (a package that should come earlier, be split, or be merged)?
- **Q3.** For each of the four choices: agree or disagree, and the failure you foresee.
- **Q4.** Which package is most likely to look done while not being equal to the reference, and what oracle would catch it?
- **Q5.** What is missing entirely?

Answer by number. Keep it under 700 words.
