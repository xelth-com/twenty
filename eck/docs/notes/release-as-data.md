# The release as data (WP-071 stage 1a)

Which Twenty release the engine serves is data, not code: one line in `eck/REFERENCE_VERSION` (`v2.59.3` on `eck`). Pointing a
checkout at another release is that file and the directories `contract/<release>/` and `corpus/<release>/`, nothing else.

## Where the release is read

| Piece | How it takes the release |
|---|---|
| `crm-gateway` | `build.rs` reads `eck/REFERENCE_VERSION`, checks that `contract/<release>/schema/metadata.json` exists, and sets `ECK_REFERENCE_VERSION` for the compiler. `src/release.rs` has `RELEASE` and `contract_text!("<path under contract/<release>/>")`, an `include_str!` of that file. The schema, the `currentWorkspace` parts, the permission flags query, the client config and `APP_VERSION` come from there. The names of the parts of `currentWorkspace` (`WORKSPACE_PARTS` in `startup.rs`) are still a list in code: a test holds it to `compat/workspace-state.json`. |
| `crm-import` | `--release <name>` (default: the line of `<eck>/REFERENCE_VERSION`) picks `contract/<release>/schema/metadata.json`, `contract/<release>/schema/full-selection/` and `corpus/<release>/` of the state import. `--viewer-scoped @release` is `contract/<release>/viewer-scope.json`. A release name is letters, digits, `.`, `-`, `_`; a path is refused. |
| the corpus tools | `lib.mjs`: `ECK_CONTRACT_VERSION` (default: `eck/REFERENCE_VERSION`) gives `CONTRACT_VERSION`, `CONTRACT_DIR`, `CORPUS_DIR`, `CALLERS_CORPUS_DIR`; `ECK_REFERENCE` the reference's address (`REFERENCE_URL`, `REFERENCE_HOST`, `REFERENCE_PORT`); `ECK_GATEWAY_URL` the address the reference is told is its own. A tool that records, replays or compares reads and writes those directories. |

## The full-selection texts are generated

`corpus/tools/full-selection.mjs --release <name>` makes `contract/<release>/schema/full-selection/` from that release's
`schema/metadata.json`. `full-selection.test.mjs` regenerates v2.59.3's and compares every file, byte for byte, with the committed texts (209 files).

## Tools left naming v2.59.3 on purpose

`build-doc11.mjs`, `doc10-by-comparison.mjs` and `readme.mjs` write prose about the v2.59.3 observation (documents 10 and 11, the corpus README); the
tests of the group-by tools (`groupby-*.test.mjs`) and of `crm-core`, `crm-state`, `crm-import` and `crm-store` pin v2.59.3's recordings as fixtures.
The importer's data file `compat/workspace-state.json` names its reference (`Twenty v2.59.3`) in its own text.

## Tolerance of changed answers

* `sign-in-twin.mjs`: a refresh token of `null` (v2.65.1) is an answer shape. A case that needs one (`renewToken`, `signOut` with a `refreshToken`) is
  reported `not applicable to this release` and counted apart; every session the tool opened is signed out, also after a failure half way
  (`sign-in-twin-lib.mjs`, `sign-in-twin.test.mjs`).
* `crm-difftest`: a request the reference does not answer is sent again (`--a-retries`, default 2, after `--a-retry-pause-ms`, default 5000; an answer later than
  `--a-timeout-ms`, default 60000, is no answer). One still unanswered is counted `unanswered`: in `replayed`, never `equal`, in the summary line, the per-operation table and the
  report, and the exit code is not 0. `native-replay.mjs` prints `UNANSWERED n of N` from the report.
