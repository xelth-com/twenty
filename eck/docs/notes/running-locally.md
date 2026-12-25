# Running the development set-up on the laptop

What a session needs to start before it can compare anything with the
reference. Nothing here needs a rebuild: the release binaries of the
demonstration are in `C:\Users\Dmytro\twenty-crm-wt\demo` (outside the
repository). They need `ECK_CRM_NATIVE_DEFINITIONS`; a gateway since WP-087
takes the definitions from the stored state (format 6) and ignores the variable
with a warning. `definitions.json` stays beside the store: the importer,
`crm-migrate` and `crm-storediff` read it.

## The demonstration without Node (since WP-066)

Needs nothing but the gateway: no tunnel, no reference, no Node, Postgres or
Redis. A debug build of the merged code is kept as `demo/eck-crm-070b.exe`
(built 2026-11-22 after WP-064, SurrealDB 4.0.1: permissions are enforced, and
**views can be edited** - columns, table and board views, filters, sorts, with
every other session told at once); its store is `demo-store-070b` (a copy of
`wp070-store`, the base imported afresh on 2026-11-23: records, workspace state
in format 2, identity, the four seeded callers' passwords set). A board shows its
cards (WP-070 stage 1: one SELECT or join-column dimension).

```
cd /c/Users/Dmytro/twenty-crm-wt
ECK_CRM_LISTEN=127.0.0.1:3410 ECK_CRM_PUBLIC_ORIGINS=http://localhost:3410 \
ECK_CRM_NATIVE_STORE='C:\Users\Dmytro\twenty-crm-wt\demo-store-070b\store' \
ECK_CRM_NATIVE_DEFINITIONS='C:\Users\Dmytro\twenty-crm-wt\demo-store-070b\definitions.json' \
ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on \
ECK_CRM_NATIVE_WRITES=on ECK_CRM_STARTUP=on \
ECK_CRM_FRONT_DIR='C:\Users\Dmytro\twenty-crm-wt\front-2.59.3' RUST_LOG=warn demo/eck-crm-070b.exe
```

Open exactly `http://localhost:3410` (the configured public origin; another
spelling of the address is another origin and the session cookie will not
follow) and sign in as the seed's demo user. The page lands on Warehouse
with a red toast (the thin shell's page needs the application runtime, which
is not built); People, Companies and the other record pages work, and what
is not served says so by name. A check of the whole path in a headless
browser: `node eck/corpus/tools/first-boot.mjs --base http://localhost:3410 --out <dir> --password-file <file>`.

## The three processes of the development mode (a reference behind the gateway)

1. The tunnel to the reference (local port 3411), in Git Bash. The reference
   stack itself runs on the server in `/opt/eck-crm-ref/stack` and holds demo
   data only.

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

The API key of the reference that the tools read (`<key file>` above) is kept
at `C:\Users\Dmytro\twenty-crm-wt\private\ref-api-key.txt` - outside every
repository; never printed, committed or put on a command line.

## Building

- The disk is the limit on this machine. A debug build of anything that
  contains the database engine takes about an hour and several gigabytes;
  `eck/target/debug` grows past 19 GB within a day of work and is deleted
  whole between packages. One engine-building package at a time.
- The pure crates (`crm-collate`, `crm-state`, `crm-auth`, `crm-perm`) do not
  contain the engine: built alone with `-p` and a target directory of their
  own they take minutes and well under a gigabyte.

## Before an acceptance run

- The reference keeps moving on its own (workflow runs, timeline entries).
  Re-import `workflowRun` and `timelineActivity` into the store copy first,
  as the notes of WP-053 and WP-065b describe.
- The large recorded set of write cases (980 steps, about an hour of the
  reference) was last run in WP-053; WP-065b did not repeat it. Run it at
  the next acceptance that touches the write path.
- Open follow-ups from the supervisor's review of the identity code are at
  the end of `identity.md`; they must be closed before the gateway listens
  on anything but a loopback address.
