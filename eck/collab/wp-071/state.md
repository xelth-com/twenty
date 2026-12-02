# WP-071 - the council's record

## Framing round 1 (2026-12-02, panel 8ba35a8e: gpt-6.2-astra, qwen4-max, grok-4.7, gemini-4-hydrogen-high; brief `handoffs/01`)

All four ADVISE (no blocker); they converge on every question. What the supervisor took (each claim about our code checked):

| Point | Raised by | Decision |
|---|---|---|
| One release per engine and deployment; target v2.65.1 (not a dual-release engine, not skipping ahead) | all four | **adopted**. At the end, the newest published image is measured again; if its gap classes are the same, its tag may be merged in place of v2.65.1 before cut-over |
| The sync branch must stay short: release-NEUTRAL changes (tool parameters, tool tolerance of changed answers, the importer and the gateway taking the release as data, selection generation) land on `eck` first, passing on v2.59.3; only release-specific engine changes live on the sync branch; WP-072 is not folded into it | 02 Q1, 03 Q1, 04 Q1 | **adopted**; WP-072 waits until the adoption is merged |
| The reference-against-reference diff as drafted cannot separate the release from moved data (the old reference keeps moving, 210 upgrade commands changed data) and would count schema-invalid documents as changed answers | F03-1, F04-1, F02-6, F05-5 | **adopted**: a **pinned pair from one quiescent snapshot** - both stacks restored from the same dump, one left on v2.59.3, one upgraded to v2.65.1, workers stopped during runs, digests before and after; three comparisons kept apart (frozen vs its release, v2.59.3 vs v2.65.1 on matched inputs, ours vs v2.65.1); classes SHAPE / VALUE / SCHEMA-INVALID / UNANSWERED (retried, kept in the denominator) / NONDET; a document valid on one schema only is classed, never counted as a changed answer |
| A loss of previously served cases can pass behind "0 different + refused by name", and a new baseline would freeze the loss | F02-1 | **adopted**: promotion requires every case served on v2.59.3 to be served on v2.65.1 or explained by a changed answer of the reference |
| Record writes are switched on and have no oracle in the draft | F02-2, F03-2, F04-2 | **adopted**: the write twin with read-back (`twin-write.mjs`) on the pinned v2.65.1 stack, in stage 4 |
| Tools still write to or read from `v2.59.3` paths (sign-in observation, permission twin); the sign-in twin crashes on a null refresh token; 27 reads went unanswered and were not retried | F02-3, F03-4, F05-6, F03-3 | **adopted** -> stage 1a |
| The importer reused v2.59.3's viewer-scope file | F02-4, F03-7 | **adopted**: re-measured on v2.65.1 (stage 1b) |
| A populated deployment holds native-only records and view edits: a format change must migrate a store in place, not re-import | F02-5 | **adopted**: stage 2 includes the state migration format 2 -> 3 of an existing store, proved on a store seeded with native-only records and an edited view (02-RC1) |
| The gateway compiles v2.59.3 contract files, `APP_VERSION` and a 38-key client config in as constants | F05-1 (checked: `crm-gateway/src/{state,startup,permissions,clientconfig}.rs`) | **adopted**: the release becomes data selected at start (stage 1a on `eck`, v2.59.3 behaviour unchanged) |
| `crm-import` and `crm-state` share the view row types, so the state import (stage 2) needs the v2.65.1 view rows (stage 6) | F05-2 | **adopted**: the v2.65.1 view row types move into stage 2; stage 6 is the view WRITES only |
| A non-empty `rowLevelPermissionRules` makes `crm-perm` refuse the whole role (checked: `crm-perm/src/lib.rs` `has_row_level`); the v2.65.1 upgrade logged hundreds of `create_rowLevelPermissionRule` | F04-3 | **adopted**: counted in stage 1b; caller permissions (stage 4's core) come before the People-table check of stage 3 |
| The new start-up operations were recorded against the reference's client config, which advertises `IS_AI_CHAT_INBOX_ENABLED`; ours advertises no public flag; refusal-safety cannot be measured before `GetCurrentUser` works | F04-4, F03-5, F02-7 | **adopted**: measured with OUR client config once `GetCurrentUser` is served; a caller-independent answer (presence `true`, authorizations `[]`) only with a two-caller test; otherwise refused by name, each refusal and all together injected in a browser run (02-RC2) |
| `UpdateTabPresence` is not in `startup::OWNED`, so in development mode its forwarding marks the state stale every ~30 s | F05-3 | adopted -> stage 3 |
| The two compat lists of UPSTREAM_SYNC step 6 do not exist | F04-6, F05-4 | adopted -> stage 1b, from fact file 06 (v2.65.1) |
| Formula fields: measure whether the workspace has any before deferring | F03-8 | adopted -> stage 1b |
| `webPushVapidPublicKey`, three new zone names | F05-7 | adopted -> stage 3 (client config), stage 5 (zones) |
| Doc 16 says the twin has no `--no-baseline` | F03-6 | noted: true of the tool the stage-0 worker ran (before stage 3b merged into the sync branch) |

Next: stage 1 (`eck/docs/wp/WP-071-upstream-v2.65.1.md`).
