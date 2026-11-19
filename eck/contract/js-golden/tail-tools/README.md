# tail-tools - golden generators of the tail of the porting queue (Q-040 to Q-055)

Same method as `../tools/` (the supervisor's generators): upstream's REAL TypeScript is bundled with esbuild and run in
Node on generated inputs; the output is a golden file `../tail-*.json` in the format of `../README.md`. Nothing is
written from memory. This directory is separate so that the tail never edits a file the first part of the queue owns.

## Run

```
cd eck/contract/js-golden/tail-tools
export UPSTREAM_CJS=<scratch dir>/<name>.cjs          # build artefact, not committed (*.cjs is ignored here)
BUNDLE_ENTRY=bundle_q053.ts node build.js             # esbuild; prints the Enterprise files it STUBBED
node gen_metadata_filter.js                           # writes ../tail-metadata-filter.json
```

`build.js` is the supervisor's bundler with the Enterprise guard unchanged (a file listed in
`eck/docs/enterprise-files.txt`, or with `@license Enterprise` in its first 800 bytes, is replaced by an empty stub and
reported: the build stubs exactly `types/RowLevelPermissionPredicateGroupLogicalOperator.ts` and
`types/RowLevelPermissionPredicateOperand.ts`; keep it that way). Differences from `../tools/build.js`:
`BUNDLE_ENTRY` (entry file per item, default `bundle.ts`), `UPSTREAM_CJS` (output path), `EXTRA_ALIAS` (a JSON object
of extra esbuild aliases, used to stub heavy framework imports of a class under test, see `stub_q051_base.ts`),
`date-fns` aliased to the 3.6.0 copy nested under `@lingui/cli` (the checkout's root copy is 2.30.0, upstream's lock
says 4.4.0 which is not installed).

## Library versions the data was produced with

`temporal-polyfill` 0.3.0 (same as upstream's lock), `date-fns` 3.6.0 (lock: 4.4.0), `zod` 4.1.11 (lock: 4.6.7),
`marked` 17.0.1 (same), `class-validator` 0.14.0, Node v24.13.0 (ICU 77.1, tz 2025b).

## Files

- `gen_tzdata.js` - NOT a golden file: reads the time-zone offset table `crates/crm-port/data/tail_tz.json` out of the
  real polyfill (about 3 minutes; `LINKS_ONLY=1` reuses the zones already in the file). The polyfill gives no daylight
  saving after about 2035: the table reproduces that (see `PORT_TAIL_LOG.md`, Q-054).
- `gen_dates.js` (Q-054: `tail-temporal-*.json`, `tail-date-fns-local.json`, `tail-relative-date-filter.json`; runs
  children with `process.env.TZ` set for the rows that depend on the system zone), `gen_rest_envelope.js` (Q-051),
  `gen_collect.js` (Q-052), `gen_metadata_filter.js` (Q-053), `gen_args_assertions.js` (Q-046).
- `lib.js` - the supervisor's helpers (`row`, `writeGolden`, `rng`, tagged encoding), with the output directory moved
  to `..` and the bundle path taken from `UPSTREAM_CJS`.
- Other workers of the tail add their own `bundle_*.ts` / `gen_*.js` here.

## Gotchas

- Write JS with the Write/Edit tools: a shell heredoc truncated a generator and swallowed backslashes.
- `Date.now` is overridden inside the generators to feed `Temporal.Now`; the polyfill reads the system zone ONCE per
  process, hence the child processes for different default zones.
- JSON cannot carry a lone surrogate: `serde_json` rejects a file that contains one, so generators keep them out of
  the rows.
