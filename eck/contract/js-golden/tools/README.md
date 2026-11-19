# tools - regenerating and extending the golden data

Node: v24.13.0 (the data records `produced: node v24.13.0`; `util.inspect`, `parseFloat`, `Number` come from this
Node, so use the same major version to regenerate). Windows Git Bash was used; nothing is OS specific.

## Regenerate

```
cd tools
UPSTREAM=/c/Users/Dmytro/twenty-crm-glm NODE_MODULES=/c/Users/Dmytro/twenty-crm/node_modules ./build.sh   # -> tools/upstream.cjs (2.6 MB, not kept)
for g in gen_builtins gen_rest gen_shared gen_metadata gen_validators; do node $g.js; done                     # -> ../golden/*.json
node verify.js                                                                                                 # re-computes 9 files from their inputs
```

`build.sh` runs `build.js` (esbuild JS API from `NODE_MODULES`) on `bundle.ts` with these aliases: `src` ->
`$UPSTREAM/packages/twenty-server/src`; `@` and `twenty-shared/{utils,types,constants,workspace,metadata}` ->
`$UPSTREAM/packages/twenty-shared/src/...`; `@lingui/core/macro` -> `lingui-stub.js` (returns the interpolated text);
`expr-eval-fork` -> `stub-generic.js`. `@nestjs/common`, `@sniptt/guards`, `uuid`, `lodash.camelcase`, `class-validator`
are resolved from `NODE_MODULES`. `GOLDEN_DIR` redirects the output; `LODASH_GOLDEN` is the path of
`lodash-camelcase.json` (only used to reuse its inputs for `shared-pascalCase`).

Licence guard (important): twenty-shared's `types` barrel re-exports two Enterprise-marked files
(`types/RowLevelPermissionPredicateGroupLogicalOperator.ts`, `types/RowLevelPermissionPredicateOperand.ts`), so a
plain bundle would copy their code into `upstream.cjs`. `build.js` therefore replaces every file that is listed in
`eck/docs/enterprise-files.txt` or whose first 800 bytes contain `@license Enterprise` by an empty stub and prints
`STUBBED <path>`; the build of 630 upstream files stubs exactly those two, and no golden row depends on them.
Nothing in `golden/` was produced by, or contains, Enterprise code. `upstream.cjs` is a build artefact (not kept).
The bundled twenty-server files are the ones imported at the top of `bundle.ts`
(`engine/api/rest/input-request-parsers/**`, `engine/api/rest/metadata/utils/parse-metadata-rest-pagination.util.ts`,
`engine/metadata-modules/pagination/utils/*`, `engine/api/utils/*`, `engine/api/graphql/graphql-query-runner/utils/*`,
`engine/api/common/common-args-processors/{filter-arg-processor,data-arg-processor}/**`,
`engine/api/common/common-query-runners/utils/get-find-many-page-size.util.ts`) plus twenty-shared `utils/index.ts`.
When you add imports, read the STUBBED list: a new Enterprise file will show up there.

## Files

- `build.js` - the bundler with the licence guard (`build.sh` calls it).
- `lib.js` - tagged encoding (`enc`/`dec`), seeded RNG, `run()` (captures result or throw: message, code, class,
  userFriendlyMessage), `row()`, `writeGolden()` (dedupes, escapes U+2028/2029/FEFF/0085, applies the optional rules).
  Write special characters with `String.fromCharCode` (see `CH` in lib.js): shell here-documents and some editors
  turn backslash-u escapes into raw characters.
- `gen_builtins.js` (parseInt, parseFloat, Number, String(number), util.inspect, trim, JSON.parse), `gen_rest.js`
  (Q-006, 007, 009, 010, 011), `gen_shared.js` (Q-002, Q-003, Q-013), `gen_metadata.js` (Q-015, 016, 017),
  `gen_validators.js` (Q-018, Q-019).
- `rust-harness/` - a Rust binary (its own cargo workspace, `Cargo.toml` paths point at the crm-port to measure) that
  replays rows through the CURRENT crm-port and prints tagged results; `replay.js` drives it and reports failures:
  `node replay.js [name-substring]` (env `SHOW=n` prints n failing rows per file, `BYFN=1` failures per function,
  `HARNESS=` path of the built exe). `analyze.js <file> <regexp|CRLS>` classifies failures. Build with
  `CARGO_TARGET_DIR=... cargo build` inside `rust-harness/` (crm-port has light dependencies).
- `verify.js` - independent re-computation from stored inputs. `reference/` - Node's own `util.inspect` source for
  this Node (MIT, from `process.binding('natives')`), for whoever ports `inspect`.

## Add golden data for a later queue item

1. Add the item's upstream functions to the imports and the `export { ... }` list of `bundle.ts`; `./build.sh`.
2. In a `gen_*.js`, build inputs: hand-picked edge cases FIRST (every class where a Rust port could differ: CR and
   U+2028/9, empty and short lists, null vs undefined, NaN/huge numbers, signed hex, apostrophes), then seeded random
   ones (`rng('<file name>')`); call the upstream function in `row(input, () => U.fn(...), { function: 'fn' })`;
   `writeGolden('<file name>', { source, function, extra: { notes } }, rows)`. Keep each file under about 2 MB.
3. Metadata arguments go in `extra.fixtures` in upstream's flat form; rows say `{ fixture: 'name' }`.
4. Add an adapter arm for the new file to `rust-harness/src/main.rs`, run `node replay.js <name>`, and read the first
   failures with `SHOW=5`: each must be a real divergence, not a harness artefact. Then `verify.js` (add the file to
   its table) and run the generators twice in two directories and compare hashes.
5. Rows the Rust API cannot reasonably take get `expressible: false` or an `OPTIONAL_RULES` entry in `lib.js` with a
   reason; nothing else is excluded.
