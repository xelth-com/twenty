# Corpus v2.74.0: what was clicked, file by file

Recorded by driving the stock Twenty v2.74.0 frontend, in headless Chrome, through the gateway (`eck-crm`,
crates/crm-gateway) with recording on, signed in as the demo user `tim@apple.dev`. One scripted session per file; the
gateway was restarted between sessions, so each file is one recording. The sessions are scripts, not hand-made: they
live in `eck/corpus/tools/sessions/` and re-record the corpus after an upstream update (see "Re-recording").

The format of the files is `eck/corpus/FORMAT.md`. Only requests the recorder keeps are in them: JSON in, JSON out.
Static assets, images, server-sent events and the `/rest/sdk-client` JavaScript are not (what the browser asked
for besides is inventoried in `eck/docs/notes/first-corpus-observed.md`).

## The stack it was recorded on

The recording clone (`/opt/eck-crm-ref/stack-2740` on the server, tunnel `127.0.0.1:3481`): the pinned v2.74.0 reference's database, cloned on
2026-12-22 after its upgrade from v2.59.3, the seeded demo workspace "Apple" - **not freshly reset**. It was told its address is
`http://localhost:3480`. It holds what the v2.59.3 reference held, and the recordings contain it:

- probe objects (`eckProbe`, `eckProbeReq`) with their records, shown in the navigation as "Eck probes" and "Eck probe reqs";
- an application's `device` object ("All devices", "Devices") and the front component that adds a "Warehouse" page
  and a "Warehouse" tab on company pages (it asks `/metadata` for the current user; one `GET /rest/devices` shows up);
- the usual seed: 1,200 people, 599 companies, 150 opportunities.

Replaying against a stack with different contents will differ; replay against this one, or re-record.

## How it was recorded (differences from the v2.65.1 recording)

- The browser opened the gateway at `http://localhost:3489`; behind it the paced relay (`paced-relay.mjs`, 80 API requests a minute) with the frontend copied out of the
  v2.74.0 image. The gateway was a build of `eck` used as a plain recording proxy.
- The page moved: Home, the chats and the settings gear are below the navigation, the search is a field above it (`eck/corpus/tools/ui.mjs`, `LAYOUTS`).
- `04` was recorded twice: the first time the click for the search missed and the session typed into nothing without an error. The session now
  fails if the search panel is not open.

## Nothing was created, edited or deleted

No record was created, edited or deleted. The frontend's own mutations are in the files and are skipped by the
differential tester (`crm-difftest` replays only requests that cannot change data): sign-in, `TrackAnalytics`,
`AddQueryToEventStream` / `RemoveQueryFromEventStream`, `GenerateFrontComponentApplicationTokenPair`, `UpdateTabPresence`.

Two kinds of change to **views** (metadata, not records) were made, and undone by the session itself before it
ended: `02-table-views` shows a hidden column and hides a visible one (`UpdateViewField`), `05-kanban-and-groups`
changes the board's grouping field (`UpdateView`). The views are left as found; `position` values of the toggled
columns may differ from the seed by one place.

No token and no password is in the files: the recorder redacts JWT-shaped strings and `password` values
(`record.rs`, `redact_value`); the cookie and `Authorization` headers are never recorded.

## Sessions

### `01-navigation.jsonl` - 324 requests

Navigation: sign in, every item of the left navigation once, the settings home.

1. Open http://localhost:3489 in a fresh headless Chrome (empty profile), sign in as tim@apple.dev (e-mail, Enter, password, Enter)
2. Left navigation: Warehouse
3. Left navigation: Companies
4. Left navigation: All devices
5. Left navigation: People
6. Left navigation: Opportunities
7. Left navigation: Tasks
8. Left navigation: Notes
9. Left navigation: Dashboards
10. Left navigation: Automations (shown as "Workflows" in v2.59.3) (folder: opens its first child, "Workflows", and shows the children)
11. Left navigation: Workflow Runs (second child of the folder)
12. Left navigation: Campaigns (folder: opens its first child, "Campaigns", and shows the children)
13. Left navigation: Lists (second child of the folder)
14. Left navigation: Pets
15. Left navigation: Survey results
16. Left navigation: Employment Histories
17. Left navigation: Pet Care Agreements
18. Left navigation: Star History
19. Left navigation: Eck probes
20. Left navigation: Eck probe reqs
21. Home (the button below the navigation)
22. The inbox icon next to Home
23. The settings gear next to Home: the settings home
24. (settings home opened at /settings/profile)

### `02-table-views.jsonl` - 144 requests

Table views: People and Companies - second page, two sort columns both ways, show and hide a column.

1. Open http://localhost:3489 in a fresh headless Chrome (empty profile), sign in as tim@apple.dev (e-mail, Enter, password, Enter)
2. Left navigation: People
3. People: scroll the table down with the mouse wheel until further pages have loaded, then back to the top
4. People: Sort > Name (ascending), then click the sort chip (descending), then Reset
5. People: Sort > Linkedin (ascending), then click the sort chip (descending), then Reset
6. People: Options > Fields > hide "Linkedin"
7. People: Hidden Fields > show "Intro"
8. People: undo - hide "Intro" again, show "Linkedin" again (the view is left as found)
9. Left navigation: Companies
10. Companies: scroll the table down with the mouse wheel until further pages have loaded, then back to the top
11. Companies: Sort > Name (ascending), then click the sort chip (descending), then Reset
12. Companies: Sort > Domain Name (ascending), then click the sort chip (descending), then Reset
13. Companies: Options > Fields > hide "Address"
14. Companies: Hidden Fields > show "Employees"
15. Companies: undo - hide "Employees" again, show "Address" again (the view is left as found)

### `03-record-pages.jsonl` - 444 requests

Record pages: three people and three companies, every tab of each.

1. Open http://localhost:3489 in a fresh headless Chrome (empty profile), sign in as tim@apple.dev (e-mail, Enter, password, Enter)
2. Left navigation: People
3. People: open the record in row 1 of the list (/object/person/20202020-b305-41e7-8c72-ba44072a4c58)
   - tabs of the page, left to right: Timeline, Tasks, Notes, Files, Messages, Conversations, Calendar
   - (every tab opened once)
6. People: open the record in row 8 of the list (/object/person/20202020-b9b5-48ec-97c0-dbbfcbe8df1b)
   - tabs of the page, left to right: Timeline, Tasks, Notes, Files, Messages, Conversations, Calendar
   - (every tab opened once)
9. People: open the record in row 20 of the list (/object/person/20202020-bf43-44c6-877e-5ad51fe74ff0)
   - tabs of the page, left to right: Timeline, Tasks, Notes, Files, Messages, Conversations, Calendar
   - (every tab opened once)
12. Left navigation: Companies
13. Companies: open the record in row 1 of the list (/object/company/20202020-a305-41e7-8c72-ba44072a4c58)
   - tabs of the page, left to right: Timeline, Tasks, Notes, Files, Messages, Conversations, Calendar, Warehouse
   - (every tab opened once)
16. Companies: open the record in row 8 of the list (/object/company/20202020-a9b5-48ec-97c0-dbbfcbe8df1b)
   - tabs of the page, left to right: Timeline, Tasks, Notes, Files, Messages, Conversations, Calendar, Warehouse
   - (every tab opened once)
19. Companies: open the record in row 20 of the list (/object/company/20202020-af43-44c6-877e-5ad51fe74ff0)
   - tabs of the page, left to right: Timeline, Tasks, Notes, Files, Messages, Conversations, Calendar, Warehouse
   - (every tab opened once)

### `04-search-and-filters.jsonl` - 149 requests

Search and filters: global search (three terms); People filters - text, date, relation, combined.

1. Open http://localhost:3489 in a fresh headless Chrome (empty profile), sign in as tim@apple.dev (e-mail, Enter, password, Enter)
2. Open the search (at the top of the left navigation)
3. Global search: type "smith", wait for the results, clear the field
4. Global search: type "google", wait for the results, clear the field
5. Global search: type "enterprise", wait for the results, clear the field
6. Close the search panel (Escape)
7. Left navigation: People
8. People: text filter - Filter > Name, type "Smith"; then Reset
9. People: date filter - Filter > Creation date, type yesterday's date into the date field; then Reset
10. People: relation filter - Filter > Company, search "Google", pick Google; then Reset
11. People: combined filter - Name contains "an" and Job Title contains "engineer"; then Reset

### `05-kanban-and-groups.jsonl` - 104 requests

Kanban and groups: Opportunities as a board, switch the grouping field, a view with footer aggregates.

1. Open http://localhost:3489 in a fresh headless Chrome (empty profile), sign in as tim@apple.dev (e-mail, Enter, password, Enter)
2. Left navigation: Opportunities (its default view, "By Stage", is a board)
3. Opportunities: scroll the first board column with the mouse wheel, and back
4. Opportunities: Options > Group > Group by > Owner (the board regroups)
5. Opportunities: Options > Group > Group by > Point of Contact
6. Opportunities: Options > Group > Group by > Stage again (the view is left as found)
7. Left navigation: People - the "All People" table view carries aggregates in its footer (Unique of Emails, Empty of Phones, ...); nothing is added
8. Left navigation: Companies - its footer shows "Count all"

## Non-determinism

Not measured on v2.74.0 (no replay of this corpus yet). The rules found on v2.59.3 are in `eck/corpus/ignore.toml`.

## Re-recording

```sh
# the variables ECK_REFERENCE, ECK_GATEWAY_URL, ECK_CONTRACT_VERSION, ECK_CRM_BIN, ECK_SETTLE_PROBE_URL and ECK_SETTLE_FACTOR set, the relay running;
# port 3410 free; cargo build -p crm-gateway -p crm-difftest; Chrome installed
export CARGO_TARGET_DIR=<where cargo builds>
node eck/corpus/tools/record.mjs --rec-dir <dir outside the repo> [--only 03-record-pages]
node eck/corpus/tools/readme.mjs --rec-dir <same dir>
node eck/corpus/tools/replay.mjs --rec-dir <same dir>      # signs in, replays against both, prints the summary
node eck/corpus/tools/inventory.mjs                        # what the frontend sends
```

`record.mjs --mode direct` runs the same sessions through a plain TCP relay instead of the gateway (no recording):
the baseline for "does the frontend behave the same without the proxy"; `eck/corpus/tools/compare-net.mjs`
compares the two runs request by request.
