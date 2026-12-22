# Corpus v2.74.0, other callers (WP-071)

The sessions `01-navigation` and `03-record-pages` of `../tools/sessions/`, recorded on 2026-12-22 as four other members of the seeded workspace: `admin`, `guest`,
`member` and `impersonate-only` (a role with one permission flag of its own, not recorded on v2.59.3). Same stack, relay and recording gateway as `../v2.74.0/`, by
`../tools/record-caller.mjs`. The baseline is `../v2.74.0/` (the demo user, role "Object-restricted").

`sessions.json` says per session whether the script ran to its end. `01` stops early for `guest`, `impersonate-only` (no "Automations" in their navigation) and
`member` (no "Workflow Runs"), as on v2.59.3 for the first and the last; what is recorded until there is whole.

What they are for: the permission table `../../compat/permission-intrinsics.json` (`../tools/derive-permissions.mjs`) and its tests.
