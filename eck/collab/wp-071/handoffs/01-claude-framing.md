# Handoff 01 - Claude: framing of WP-071 (adopting upstream Twenty v2.65.1)

Date: 2026-12-02. Base commit: the tip of `eck-sync-review` (= `eck-sync/v2.65.1`, `e9c526f47c`).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on purpose (parts of it are
Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## What this is

A fork of Twenty CRM whose engine (Rust + SurrealDB, under `eck/`) serves Twenty's stock frontend with no Node, Postgres or Redis. Its law: serve
or refuse - an answer equals what the reference server (stock Twenty from the official image) answers, or the request is refused by name; a
wrong answer is the only failure. It has tracked the reference v2.59.3 (source base `twenty/v2.60.0`) and has shipped, each accepted by a council
like this one: native record reads and writes, permissions, the workspace state and view editing, identity and sign-in, start-up without Node,
group-by (boards). How a release is taken: `eck/docs/UPSTREAM_SYNC.md`. The plan: `eck/docs/WORKPLAN.md`; the design: `eck/docs/ARCHITECTURE.md`.

## Question

How should the fork adopt `twenty/v2.65.1` - the order of work, the oracles that prove each step, and the process that makes the next release
cheaper? Upstream published six minor releases (v2.60 to v2.65) in thirteen days: whatever we commit to here is paid again at every release.

## Task state

- **Done (stage 0, observation only):** a second reference stack, v2.65.1, as a clone of the v2.59.3 reference's database upgraded by the new image
  (same records and ids); the tag merged into `eck-sync/v2.65.1` without a conflict, the fork guard passes; the corpus tools take the reference and the
  release as parameters; the v2.65.1 contract (schema) and its diff; the v2.65.1 frontend's corpus (five sessions, 1,198 requests) and its first boot
  on our gateway; the importer and every oracle against v2.65.1; fact file 06 re-derived. All of it in **`eck/docs/upstream/16-v2.65.1-contract-diff.md`
  (read it whole; section 7 is the gap list)**, `eck/docs/upstream/06-what-node-needs-from-records.md`, `eck/corpus/v2.65.1/README.md`.
- **The draft of the adoption**: `eck/docs/wp/WP-071-upstream-v2.65.1.md`, the last two sections ("Stage 0 - what it found", "The adoption - DRAFT").
- **Not in scope**: anything not switched on today (search, files, live updates, workflows, the AI chat), the reach (an application for stock Twenty).

## Evidence (summary of doc 16; the numbers are there)

- Record roots of the 45 remaining objects identical; `accessGroup`, `recordShare`, `workflowVersion` gone; `accountOwner` / `handle` added on two
  objects. Records and identity import and verify with 0 differences; records read without the identity layer: 318 equal, 0 different of 435.
- **The workspace-state import stops** (the importer reads v2.59.3's schema, full-selection texts and corpus; the v2.65.1 view types changed), and
  everything that needs the state stops behind it: permissions (so every read as a caller), start-up, view writes, the state replay, group-by as a caller.
- The new frontend stops at `GetCurrentUser` (11 new fields); it adds `UpdateTabPresence` (every ~30 s), `GetOnlineWorkspaceMemberIds`,
  `CurrentUserApplicationAuthorizations`, and `GetAgentChatOpenThreadsSummary` at start-up; 18 documents changed (views, navigation, page layouts, ...).
- Changed answers seen so far: `getAuthTokensFromLoginToken` gives `refreshToken: null` (`renewToken` deprecated); a group's `__typename` is
  `<Object>GroupByConnection`; 72 of 763 recorded group-by answers differ live (release vs moved data not separated).
- Fact file 06: Node now writes stored formula fields after record events; a channel-visibility listener on `workspaceMember`; the AI-chat objects can be
  renamed `inbox*` by a feature flag.

## Alternatives weighed

1. **One release per engine, adopted on the sync branch** (the draft): `eck` stays on v2.59.3 until everything switched on passes on v2.65.1. Cost:
   a long-lived sync branch that `eck` merges into; nothing ships on v2.65.1 until the end.
2. **An engine serving two releases** (the release a property of the store): ships capability by capability; every rule twice, two state formats.
3. **Skip ahead**: wait and adopt whatever release is newest when the work starts (v2.66+), measuring again; avoids adopting a release already old.

Current preference: 1, with a reference-against-reference diff as stage 1 (send every recorded read to both live references; same records, so a
difference is the release's) and the release-parametrised importer and recordings, so the same machinery measures the next release in a day.

## Questions

- **Q1.** Is the draft's decision 1 (one release per engine, adopted on the sync branch) right, or 2 or 3? What breaks with each over several releases?
- **Q2.** Is the reference-against-reference diff a sound first stage? What can it not separate (the upgrade commands change data; the old reference
  keeps moving), and how should the difference be classified so that no changed answer is missed?
- **Q3.** The order of stages 2-7 in the draft, and what can run in parallel. Is anything in the gap list missing from them, or mis-ordered?
- **Q4.** Which frozen recordings must be made again on v2.65.1 (permissions 2,317 cases, group-by 790, view writes, sign-in 91, field types),
  and which can be replaced by the live twins? What must stay compared against frozen answers, and why?
- **Q5.** The new frontend's own operations (`UpdateTabPresence`, `GetOnlineWorkspaceMemberIds`, the inbox summaries): answer as the reference
  does, as a sink, or refuse by name - and how to know a refusal does not stop the page?
- **Q6.** The cadence: six releases in thirteen days. What must exist so that adopting a release is a routine of hours, not a package of weeks -
  and which release should this package target?

Answer by number, with file and line where you cite. Findings most severe first. Keep it under 1,500 words.
