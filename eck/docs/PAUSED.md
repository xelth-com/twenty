# Paused on 2026-11-20, to be resumed on 2026-11-24

The owner stopped the work on Friday evening, 2026-11-20, to save tokens.
Everything was stopped cleanly. This file says where things stand and how to
start again. When work resumes, delete it in the first commit.

## Where the work stands

Branch `eck` (local only, never pushed), at the commit that adds this file.
The status of every package is the table in `eck/docs/WORKPLAN.md`.

Served natively and proved against the reference with `different 0`:
record reads for 39 objects (with to-many relations and text ordering),
record writes, the workspace state behind `/metadata` reads, and the sign-in
exchange with sessions and API keys of our own.

**The one package in flight is WP-066** (`eck/docs/wp/WP-066-start-up-without-node.md`):
`GetCurrentUser`, the sinks, the frontend's files, the first boot with no
reference configured. Its worker was stopped about twenty minutes after it
started.

- Branch `eck-wp/066`, working copy `C:\Users\Dmytro\twenty-crm-wt\wp-066`,
  one commit `10a2013f4d` marked UNFINISHED: a new crate `crm-perm`
  (`lib.rs` only), `eck/compat/permission-intrinsics.json`,
  `eck/corpus/tools/derive-permissions.mjs`, and edits in `crm-state`.
  **None of it was built or tested**, and the worker's last step was
  repairing comments it had damaged with a script. Whoever continues reads
  each of those files first; throwing the commit away and starting the
  package afresh is a sound choice.
- Its store copy `C:\Users\Dmytro\twenty-crm-wt\wp066-store` may be
  half-prepared (the identity import may not have run). Delete it and make a
  new copy.
- The brief the worker was given is kept at
  `C:\Users\Dmytro\twenty-crm-wt\briefs\WP-066-brief.md`.

After WP-066, in this order: WP-067 (permissions enforced on records; the
two viewer-scoped objects, 83 refusals today), WP-064 (view editing), then
what the first boot without Node shows is still missing.

## What is not running any more, and how to start it

Nothing of this project runs on the laptop. The reference stack on the
server (`/opt/eck-crm-ref/stack`) was left running; it holds demo data only.

Nothing below needs a rebuild: the release binaries are in
`C:\Users\Dmytro\twenty-crm-wt\demo`.

1. The tunnel to the reference (local port 3411), in Git Bash:

   ```
   while true; do ssh -p 2231 -i ~/.ssh/id_ed25519 -o ServerAliveInterval=20 -o ServerAliveCountMax=3 -o ExitOnForwardFailure=yes -o ConnectTimeout=15 -N -L 3411:127.0.0.1:3410 ubuntu@135.125.222.64; sleep 3; done
   ```

2. The demonstration gateway (port 3410; record reads and workspace-state
   reads native, the rest forwarded):

   ```
   cd /c/Users/Dmytro/twenty-crm-wt
   ECK_CRM_LISTEN=127.0.0.1:3410 ECK_CRM_UPSTREAM=http://127.0.0.1:3411 \
   ECK_CRM_NATIVE_STORE='C:\Users\Dmytro\twenty-crm-wt\native-store-062\store' \
   ECK_CRM_NATIVE_DEFINITIONS='C:\Users\Dmytro\twenty-crm-wt\native-store-062\definitions.json' \
   ECK_CRM_UNSERVED=forward ECK_CRM_NATIVE_STATE=on RUST_LOG=warn demo/eck-crm-062.exe
   ```

   Then `http://localhost:3410/objects/people`, the demo user of the seed.
   A check against the reference:
   `node demo/check.mjs <key file>` and `node demo/check-state.mjs <key file>`.
   If a view was edited in the browser the stored state is marked stale and
   `/metadata` goes to the reference again until
   `demo/crm-import-062.exe --state-only ...` is run (usage: run it with no
   arguments).

3. The stand-in warehouse service of the thin shell (port 3470):
   `cd eck/wms-app/stand-in && PORT=3470 REQUIRE_CALLER=1 TWENTY_URL=http://127.0.0.1:3410 node server.mjs`.

The API key of the reference that the tools read (`<key file>` above) was in
a session scratchpad that a reboot may clear. A copy is kept at
`C:\Users\Dmytro\twenty-crm-wt\private\ref-api-key.txt` - outside every
repository; never printed, committed or put on a command line. Briefs and
commands should name that path from now on.

## Things to know before the first build

- `eck/target` is empty: it was deleted whole for disk space. The first
  build of anything that contains the database engine takes about an hour
  in debug and about fifty minutes in release.
- The disk is the limit on this machine (22 GB free at the pause).
  `eck/target/debug` grows past 19 GB within a day of work; it is deleted
  whole between packages. One engine-building package at a time; pure
  crates and data gathering may run beside it with a small target directory
  of their own.
- The reference keeps moving on its own (workflow runs, timeline entries).
  Before an acceptance replay, re-import `workflowRun` and
  `timelineActivity` into the store copy, as the notes of WP-053 and WP-065b
  describe.
- The large recorded set of write cases (980 steps, about an hour of the
  reference) was last run in WP-053; WP-065b did not repeat it. Run it at
  the next acceptance that touches the write path.
- Open follow-ups from the supervisor's review of the identity code are at
  the end of `eck/docs/notes/identity.md`; they must be closed before the
  gateway listens on anything but a loopback address.
