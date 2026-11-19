# GLM_FIXES - work through this list, in this order, before any new queue item

Rules for this list:

- The data is in `eck/contract/js-golden/*.json` (format: its README). Never edit a file there and never skip, filter or
  weaken a row. A row that you believe is wrong: add `## OPEN QUESTION <file> row <index>` to `eck/docs/GLM_LOG.md` with
  the input, the expected value and your reason, and carry on with the other rows. Rows with `"expressible": false`
  are skipped (name them in the log); rows with `"optional": true` may be skipped only if the test counts them and
  the log names the reason.
- One commit per fix, message `eck(port): fix <id> <module> - <one line>`. Before each commit run
  `cargo test -p crm-port`, `cargo fmt -p crm-port -- --check`, `cargo clippy -p crm-port --all-targets -- -D warnings`
  and see all three pass. Then update the log entry named in the block, in the same commit.
- Each fix adds ONE test named `golden_<file name, dashes as underscores>` that reads the file with
  `include_str!("../../../contract/js-golden/<file>.json")`, replays every replayable row through the Rust function and
  asserts `replayed == N` (the N of the block). When rows fail, the test panics with the first 5 failing rows: file row
  index, input, expected, got.
- Do not hand-roll "what JS does" from memory. The rows are what JS does. Where a block names a Node or lodash source,
  read it.
- No new third-party crate. Only `eck/crates/crm-port`, `eck/Cargo.lock` and `eck/docs/GLM_LOG.md` change.

## Fix 0 - test support: the golden loader (before Fix 1)

Add `eck/crates/crm-port/src/golden.rs`, compiled only for tests (`#[cfg(test)] mod golden;` in lib.rs). It provides:
`load(json_text) -> Golden { function, rows }`; a `Row { function: Option<String>, fixture: Option<String>, input: Value,
output: Option<Value>, throws: Option<Throws>, expressible: bool, optional: bool }`; the tagged-value rules of the
README (`{"$js": "undefined" | "NaN" | "Infinity" | "-Infinity" | "-0" | "Set" | "Date" | "function"}`); a
`replay(golden, |row| -> Outcome)` driver that skips `expressible: false`, compares output or throws (message exactly;
code when the row's code is not null; userFriendlyMessage when the row has one), and collects failures; and the
"first 5 failing rows" panic. `tools/rust-harness/src/main.rs` in the data package shows the decoding of every input
shape; copy its helpers (`clean`, `tag`, `num`). The tagged `undefined` property of an object equals an absent property.

Acceptance: `cargo test -p crm-port` passes with a test `golden_loader_decodes_all_tags` that loads
`lodash-camelcase.json` (638 rows) and asserts `rows.len() == 638`. Log: no entry.

## Fix 1 - js.rs numbers (shared base of seven items)

What is wrong: `js_parse_int` (js.rs:57) turns 20+ digit values into 2^63 (`digits.parse::<u64>().unwrap_or(u64::MAX >> 1)`,
js.rs:92) and trims with Rust's whitespace set; `js_parse_float` (js.rs:100) returns NaN for `InfinityX` (the comment at
js.rs:236 says so; JS returns Infinity); `js_string_to_number` (js.rs:119) accepts a signed hex (`-0x10` is NaN in JS),
rejects `0b`/`0o` prefixes (JS accepts), and trims the wrong whitespace set; `js_number_to_string` (js.rs:204) prints
every integral number through `i64` (saturating at 2^63) and never uses exponent form. Upstream calls: `parseInt(value)`
and `parseFloat(value)` (format-field-values.util.ts:30,33; parse-number-value.util.ts:19), `+query.limit`
(parse-limit-rest-request.util.ts:19), `Number(value)` (validate-numeric-field-or-throw.util.ts), `String(number)` in
template literals. Upstream passes no radix.

Implement exactly:

- `parseInt(s)`: skip leading JS whitespace (Fix 2); optional `+`/`-`; if the next two characters are `0x` or `0X` and at
  least one hex digit follows, read hex digits, else read ASCII decimal digits; no digit means NaN; stop at the first
  other character (so `1e2` is 1). Convert a decimal digit string with `str::parse::<f64>()` (correct rounding at any
  length); hex with `u128` when it fits and `f64` accumulation otherwise; `-0` stays `-0`.
- `parseFloat(s)`: skip leading JS whitespace; optional sign; if the rest STARTS WITH `Infinity` the result is
  +-Infinity whatever follows; otherwise the longest prefix of the form `digits [. digits] [e|E [+|-] digits]` or
  `. digits [exponent]` (an exponent without digits is not consumed; `.` alone and `e5` are NaN); no hex; `1e1000` is
  Infinity; `-0` stays `-0`.
- `Number(string)`: trim both ends with the JS whitespace set; empty is 0; `0x`/`0X`, `0o`/`0O`, `0b`/`0B` prefixes with
  at least one valid digit, UNSIGNED only (`-0x10` and `+0x10` are NaN); `Infinity` with an optional sign and nothing
  after it; otherwise the WHOLE string must be a decimal literal (`5.`, `.5`, `1e3` ok; `.`, `1_000`, `12abc`,
  `InfinityX` NaN). `js_number` of an array goes through `js_to_string`.
- `String(number)` = ECMAScript Number::toString: NaN, `Infinity`, `-Infinity`, `0` for both zeros; otherwise take the
  shortest round-trip digits and exponent from `format!("{:e}", x.abs())`: with k digits and decimal exponent n (the
  value is 0.d1d2... x 10^n): if k <= n <= 21 print the digits then n-k zeros; if 0 < n <= 21 put the point after n digits;
  if -6 < n <= 0 print `0.` then -n zeros then the digits; otherwise print `d[.ddd]e+N` / `e-N` with the sign always shown.
  Use it everywhere a number is interpolated into a message (`js_to_string`, limit, depth, aggregate keys, validators).

Replay (every row): `js-parseInt.json` N=861; `js-parseFloat.json` N=883; `js-Number.json` N=899 (+1 optional);
`js-String-number.json` N=528. Tests `golden_js_parse_int`, `golden_js_parse_float`, `golden_js_number`,
`golden_js_string_number`; the tagged values `NaN`, `Infinity`, `-Infinity`, `-0` in outputs compare as those f64 values.
Current Rust fails 55, 82, 21, 102 rows.

Log (new entry `## FIX-1 js.rs numbers`, status done): `tests: <4 files> replayed 861+883+899+528`; `not ported: JSON.parse
(see Fix 3b)`; `doubts`: the 1 optional row skipped and why.

## Fix 2 - js.rs whitespace and trim

What is wrong: Rust `str::trim` / `char::is_whitespace` trims U+0085 and keeps U+FEFF; JS does the reverse
(`parseFloat('\u00855')` is NaN, `parseInt('\uFEFF5')` is 5, `' a'.trim()` keeps U+0085, `String.trim` keeps U+200B and
U+180E). Used in js.rs (`.trim()` at js.rs:58, 101, 120) and `rest_flag_params.rs` (the fields parser trims each name).

Implement `js_is_whitespace(c)`: U+0009 U+000A U+000B U+000C U+000D U+0020 U+00A0 U+1680 U+2000..=U+200A U+2028 U+2029
U+202F U+205F U+3000 U+FEFF, nothing else; `js_trim`, `js_trim_start`. Replace every `.trim()`/`.trim_start()` that mirrors a
JS call in non-test code (`grep -n "trim()" src/*.rs`).

Replay: `js-string-trim.json` N=211, test `golden_js_string_trim` (current Rust fails 36). Log: add to entry FIX-1.

## Fix 3 - js.rs `inspect` (util.inspect)

What is wrong: `JsValue::inspect` (js.rs:308-385) is exact only for the spec's inputs. Rows show the differences:
a string with `'` prints `"it's"` (double quotes; backticks when it holds both quote kinds); control characters print
escaped (`'a\tb'`, `'a\x00b'`, `'\x1B'`); `-0` prints `-0`; numbers print as `String(number)` (`1e+21`, `1e-7`,
`12345678901234567000`); keys that are not plain identifiers print quoted (`'$x': 1`); nesting deeper than 2 prints
`[Object]` / `[Array]`; arrays of more than 6 short items print in columns over several lines; anything wider than the
line limit breaks over lines with 2-space indentation; long arrays print `... n more items`.

Port from `tools/reference/node-v24.13.0-lib-internal-util-inspect.js.txt` (Node's own source; read `formatValue`,
`formatPrimitive`, `strEscape`, `formatList`/`formatArray`, `groupArrayElements`, `reduceToSingleString`,
`isBelowBreakLength` with the default options). Implement for the JSON domain plus `undefined`, `NaN`, `-0`,
`Infinity`. Keep `JsValue` and add whatever recursion you need over `serde_json::Value`.

Replay: `js-util-inspect.json` N=731 required rows (+29 optional rows with undefined/NaN/-0 nested inside an array or
object, which `serde_json::Value` cannot hold: skip them and say so). Test `golden_js_util_inspect`; current Rust fails 538.
Log: entry FIX-3 `js.rs inspect`, status done, `not ported`: the 29 optional rows (nested undefined/NaN/-0).

## Fix 3b - declare `JSON.parse` (no code beyond a doc comment)

`js-JSON-parse.json` is informational. serde_json differs from `JSON.parse` on `1e999` (Infinity), lone surrogates,
nesting over 128, `-0` and integers beyond 2^64. Add one doc comment in js.rs listing these classes under the heading
`JSON.parse differences (declared)`, and mention them in the `doubts` of Q-011. Do not write a JSON parser. No test.

## Fix 4 - Q-003 shared_basics

What is wrong: `camel_case` (shared_basics.rs:148, with `words` at :102) is not lodash.camelcase 4.3.0: it fails 340 of
the 638 rows of `lodash-camelcase.json` (digits next to letters, apostrophes, no deburring: `hello2world` -> `hello2World`,
`don't stop` -> `dontStop`, `café au lait` -> `cafeAuLait`, `Straße` -> `strasse`). Upstream `pascalCase`
(packages/twenty-shared/src/utils/strings/pascalCase.ts:4) is `capitalize(camelCase(str))`. `is_empty_object` (:29) and
`is_plain_object` (:39) take `&Value`, so the spec cases that pass `undefined` were dropped
(isEmptyObject.test.ts `undefined`; isPlainObject.test.ts:24).

Do: read `C:/Users/Dmytro/twenty-crm/node_modules/lodash.camelcase/index.js` and port `deburr` (the Latin-1 Supplement and
Latin Extended-A letter table), `words` (both `reAsciiWord` and `reUnicodeWord` paths; the Rust `regex` crate has no
look-around, so write the unicode word scan by hand), the apostrophe removal and `createCompounder`. `pascal_case` =
`capitalize(camel_case(x))`. Change `is_empty_object` and `is_plain_object` to take `Option<&Value>` (`None` is
`undefined`) and port the two dropped spec cases as tests named after their `it` titles.

Replay: `lodash-camelcase.json` N=638 (fails 340); `shared-pascalCase.json` N=983 (fails 495);
`shared-isEmptyObject-isPlainObject.json` N=46 (fails 2: the tagged-undefined rows; 4 rows are `expressible: false` and
4 optional with NaN/Infinity/-0 or an undefined property nested in an object); `shared-string-helpers.json` N=445
(passes today; must stay green). Tests `golden_lodash_camelcase`, `golden_shared_pascal_case`,
`golden_shared_is_empty_object_is_plain_object`, `golden_shared_string_helpers`.

Log, entry Q-003: `status: partial`; `tests: 34 of 41 upstream its` (the 33 ported earlier plus isEmptyObject(undefined);
the isPlainObject(undefined) assertion inside `primitives` is ported too); `not ported`: quote the title of each of
the 7 remaining `it`s (function, `new Date()`, `Object.create(null)`, inherited-only, non-enumerable, array with custom
property, Date with custom property); `own`: recount the `#[test]` functions that are not upstream cases.

## Fix 5 - Q-006 rest_filter_tokenizer

What is wrong: the root-conjunction regex `Regex::new(r"^(or|and|not)\((.+)\)$")` (rest_filter_tokenizer.rs:136) uses
`.`, which also matches CR, U+2028 and U+2029; upstream's JS `.` does not (parse-filter.util.ts:20-22). Upstream wraps
`or(a<CR>b)` in `and(...)`; Rust returns it unchanged. This regex is also used by `parse_filter`.

Do: write `(.+)` as `([^\n\r\u{2028}\u{2029}]+)`.

Replay: `rest-filter-tokenizer.json` N=1658 (fails 16, all with CR/U+2028/U+2029); functions in `row.function`:
addDefaultConjunctionIfMissing, checkFilterQuery, parseFilterContent, splitFilterArrayItems,
isWrappedInSingleRootConjunction. Test `golden_rest_filter_tokenizer`.
Log, entry Q-006: add `regexes: root conjunction ^(or|and|not)\((.+)\)$ -> ^(or|and|not)\(([^\n\r\u{2028}\u{2029}]+)\)$`; add the line
"own tests were wrong in commit bc2f13743c and fixed in 75ab239402"; `own` = recount.

## Fix 6 - Q-002 query_constants

What is wrong: `get_find_many_page_size` (query_constants.rs:117-128) uses `page_size.min(QUERY_MAX_RECORDS)`; `Math.min`
returns NaN when either argument is NaN (get-find-many-page-size.util.ts:16), `f64::min` ignores it. 44 rows fail
(`last: NaN` with no `first`).

Do: return NaN when `page_size` is NaN. `first`/`last` stay `Option<f64>` (`None` = undefined or null).
Replay: `query-getFindManyPageSize.json` N=1200, test `golden_query_get_find_many_page_size`.
Log, entry Q-002: add `doubts: Math.min NaN fixed (review 01)`.

## Fix 7 - Q-007 rest_filter_parser

What is wrong (189 failing rows): (a) `parse_base_filter` regex `^(.+)\[(.+)\]:(.+)$` (rest_filter_parser.rs:67) has the same
`.` problem as Fix 5 (upstream parse-base-filter.util.ts:26) - 157 rows with CR/U+2028/U+2029; (b) `format_field_value` for a
value that is one quote character slices `chars[1..chars.len().saturating_sub(1)]` = `chars[1..0]` and panics
(rest_filter_parser.rs:218); JS `value.substring(1, value.length - 1)` (format-field-values.util.ts:43) swaps its
arguments and returns the quote itself - 21 rows panic; (c) NUMERIC/NUMBER values use `js_parse_int`/`js_parse_float`
(Fix 1) and `FieldValue::to_json` turns NaN into null (the golden expects the tagged NaN: replay must see NaN).

Do: character class in the regex; add a `js_substring(s, start, end)` helper to js.rs with JS semantics (NaN/negative
-> 0, clamp to length, swap when start > end) and use it in both substring sites; make sure no function in the
module can panic on any input.
Replay: `rest-filter-parser.json` N=2513 (functions parseFilterRestRequest, parseFilter, parseBaseFilter, formatFieldValue).
Test `golden_rest_filter_parser`.
Log, entry Q-007: `regexes:` both regexes with their Rust form; `own` = 4; `doubts`: the lone-quote panic fixed.

## Fix 8 - Q-009 rest_order_by_parser

What is wrong (438 failing rows): (a) `const [fieldName, directionWithRightBracket] = orderByItem.split('[')`
(parse-order-by-rest-request-common.util.ts:31) keeps only the SECOND element of the split; Rust `splitn(2, '[')`
(rest_order_by_parser.rs:71) keeps the whole tail: `a[AscNullsFirst[x]` is accepted upstream (direction `AscNullsFirst`)
and rejected by Rust; `a[b[c]` reports direction `b` upstream, `b[c` in Rust. The log's doubt states the opposite of what
JS does. (b) `direction in OrderByDirection` (:35) is the `in` operator: every property name of `Object.prototype`
(`constructor`, `toString`, `valueOf`, `hasOwnProperty`, `isPrototypeOf`, `propertyIsEnumerable`, `toLocaleString`,
`__proto__`, `__defineGetter__`, ...) passes the check and becomes the direction string in the output
(`a[toString]` -> `[{"a":"toString"},{"id":"AscNullsLast"}]`). (c) assigning to the key `__proto__` creates no key.

Do: split like JS (`split('[')`, take element 0 and 1); accept the Object.prototype names as directions;
reproduce (c) as the rows show. Replay: `rest-order-by-parser.json` N=1233 (functions parseOrderByRestRequest,
parseOrderByForRecordsWithGroupByRestRequest). Test `golden_rest_order_by_parser`.
Log, entry Q-009: replace the doubt about "the FIRST '[' part" with the true rule; `own` = recount.

## Fix 9 - Q-010 rest_pagination_params

What is wrong (19 failing rows): number coercion of the query value (`0b1`, `0o7`, a leading U+FEFF, a leading U+0085)
and `1e+21` in messages; all come from Fix 1/Fix 2. Do: nothing new if Fix 1-2 are exact; fix whatever remains.
Replay: `rest-pagination-params.json` N=298 (+20 optional rows with NaN/Infinity/-0 query values: skip and say so);
functions parseLimitRestRequest (incl. rows with defaultLimit/maxLimit), parseDepthRestRequest,
parseStartingAfterRestRequest, parseEndingBeforeRestRequest. Test `golden_rest_pagination_params`.
Log, entry Q-010: `own` = recount (log says 3); `not ported`: the 20 optional rows.

## Fix 10 - Q-011 rest_flag_params

What is wrong (82 failing rows): (a) the doc at rest_flag_params.rs:25 and the test at :309 say a JSON `null` is
"defined"; upstream `isDefined` (twenty-shared/src/utils/validation/isDefined.ts) is `!isUndefined(v) && !isNull(v)`: a
null `fields` returns `undefined`, a null flag is false; (b) the `fields` parser trims with Rust's whitespace (Fix 2);
(c) aggregate keys built from non-string items must use `String(x)` (Fix 1) and the key `__proto__` creates no key.
Do: delete the wrong claim and the test that pins it; treat `Some(Value::Null)` as undefined in every parser of the
module; use `js_trim`.
Replay: `rest-flag-params.json` N=300 (+11 optional rows: NaN/Infinity/-0 values, undefined inside an array, and JSON
text that `serde_json` cannot parse like `JSON.parse` - declared in Fix 3b). Functions: parseSoftDeleteRestRequest,
parseUpsertRestRequest, parseIncludeRecordsSampleRestRequest, parseViewIdRestRequest, parseFieldsRestRequest (a Set:
tagged `{"$js":"Set","values":[...]}`), parseAggregateFieldsRestRequest, parseGroupByRestRequest,
parseOrderByWithGroupByRestRequest, isDefined (no port function: assert the rule in a unit test). Test
`golden_rest_flag_params`.
Log, entry Q-011: remove the "null IS defined" doubt; `doubts`: the 11 optional rows.

## Fix 11 - Q-013 metadata_pagination

What is wrong (139 failing rows, 130 of them panics): `paginate_metadata_ordered_items` slices
`items[start..end.max(start)]` (metadata_pagination.rs:277) without clamping to `items.len()`; JS `slice` clamps
(paginate-metadata-ordered-items.util.ts:35-38). Every forward page shorter than `limit + 1` panics, including an empty
list: with the REST default limit 60 that is every list under 61 items. The other failures are `limit=0b1` (Fix 1) and
cursors that Node's lenient base64 accepts (optional rows).
Do: clamp both bounds to `items.len()` (and start to <= end); add own tests for an empty list, one item, limit larger than
the list, cursor on the last element.
Replay: `metadata-pagination.json` N=1821 (+10 optional rows: cursors with a trailing newline that Node's
`Buffer.from(..., 'base64')` skips; `crm_core::decode_cursor` is strict by design - skip them and say so). Functions
paginateMetadataOrderedItems, paginateMetadataItemsById, parseGraphqlMetadataPagination, parseMetadataRestPagination.
Test `golden_metadata_pagination`.
Log, entry Q-013: `status: partial`; `tests`: count per row (the two `it.each` tables are 14 rows, the file has 24 cases)
and name the five `it`s ported without their QueryBuilder assertions (orderBy/andWhere/take) by title; `not ported`:
those assertions and `findManyWithCursorPagination`; `doubts`: the strict base64 decoder.

## Fix 12 - Q-015 resolve_order_by_leaves (and port_metadata)

What is wrong (247 failing rows): upstream `getFlatFieldsFromFlatObjectMetadata` filters out morph-relation HEAD
fields (`.filter((f) => !isMorphRelationHead(f))`, get-flat-fields-for-flat-object-metadata.util.ts:18), so
`buildFieldMapsFromFlatObjectMetadata` never sees them; `build_field_maps_from_object_metadata` (port_metadata.rs:109)
inserts every field. Upstream: `Field "ownerHead" does not exist or is not sortable` (strict) / the entry is skipped
(lenient); Rust accepts `ownerHeadId` as a scalar leaf.
Do: skip fields for which `is_morph_relation_head()` is true when building both maps.
Replay: `resolve-order-by-leaves.json` N=1508; build the metadata view from `fixtures.main` (flat form, see README).
Test `golden_resolve_order_by_leaves`.
Log, entry Q-015: `tests: 16 of 16`, but say that the three permission its run against a test closure that encodes
the expected result (`assertFieldIsReadableOrThrow` is not ported); `doubts`: morph heads.

## Fix 13 - Q-016 cursor_keyset_filter

What is wrong (176 failing rows): all of them involve the morph-relation head (Fix 12). Do: nothing else expected; if rows
still fail after Fix 12, fix the module. Replay: `compute-cursor-arg-filter.json` N=911, test `golden_compute_cursor_arg_filter`.
Log, entry Q-016: add `golden compute-cursor-arg-filter.json 911 rows replayed`.

## Fix 14 - Q-017 order_by_columns_to_select

What is wrong (216 failing rows): 172 are morph heads (Fix 12); 44 are `build_columns_to_select`:
`let relation_value_defined = relation_value.is_some();` (order_by_columns_to_select.rs:129) treats a `relations`
value of null as defined, upstream `!isDefined(relationValue)` (build-columns-to-select.ts:67 and :97) does not.
Do: a `Some(Value::Null)` relation value is undefined. Replay: `order-by-columns-to-select.json` N=1397 (functions
buildOrderByColumnsToSelect, buildColumnsToSelect; fixtures.main). Test `golden_order_by_columns_to_select`.
Log, entry Q-017: `doubts`: isDefined(null).

## Fix 15 - Q-018 filter_operators

What is wrong (121 failing rows, 26 not even replayable): (a) `parse_number_value` (filter_operators.rs:151-166) returns
JSON null for NaN and prints integral results through `i64`: `parseFloat('99999999999999999999')` is `1e20` upstream and
`9223372036854775807` here; the spec expects `NaN` and the test asserts `Value::Null` (an altered assertion); (b)
`validate_array_operator_value_or_throw` (:192) and `validate_string_operator_value_or_throw` pass the user-friendly
text `Invalid filter: "{operator}" operator requires an array` with the placeholder unfilled; upstream's lingui
template interpolates `operator` (validate-array-operator-value-or-throw.util.ts:19) and the third validator in the
same file already interpolates: the golden `userFriendlyMessage` is the interpolated text; (c) the validators take `&Value`,
so `undefined` input cannot be passed.
Do: return `f64` (or a `JsValue`) from `parse_number_value` so NaN and big numbers are exact; interpolate the operator
in both messages; make the validators take `JsValue` or `Option<&Value>`. Replace the altered NaN assertion by the
spec's: the result `is_nan()`.
Replay: `filter-operators.json` N=821 (functions getOperatorsForFieldType, parseNumberValue,
validateOperatorForFieldTypeOrThrow, validateStringOperatorValueOrThrow, validateArrayOperatorValueOrThrow,
validateIsEmptyArrayOperatorValueOrThrow, validateIsOperatorFilterValueOrThrow). Test `golden_filter_operators`.
Log, entry Q-018: remove "NaN in spirit"; `status: done`; `own` = recount (log says 2).

## Fix 16 - Q-019 validate_simple_fields

What is wrong (206 failing rows): messages embed `util.inspect` (Fix 3) and numbers (Fix 1); three overridden-position
spec cases are not ported and not declared: "should throw when value is an array", "... an object"
(`Invalid position value { key: 'value' } for field "testField"`) and "... NaN" (`Invalid position value NaN ...`);
the test comment says "all 11 its" and the log "position 11/11" while the spec has 13.
Do: after Fix 3, port those three cases as tests named by title; make no other change unless rows fail.
Replay: `validate-simple-fields.json` N=1170 (18 rows with a function value are `expressible: false`: the two
queue-approved cases); ten functions in `row.function`; `options` is absent for the validators without an option
list and `undefined` (tagged) when the option list is missing. Test `golden_validate_simple_fields`.
Log, entry Q-019: `status: partial`; `tests: 86 of 88`; `not ported`: quote the two titles ("should throw when value is a
function" of validate-boolean and of validate-raw-json); remove the sub-count `position 11/11` (it is 13/13).

## Fix 17 - the log, once

Recount every entry Q-001 to Q-019 with the rule of the brief (grep `it(` per spec; each `it.each` row counts): known
wrong: Q-007 own (6, is 4), Q-008 tests (13, is 16 by rows), Q-010 own (3, is 2), Q-018 own (2). Every entry gets a line
`rules: regexes=<each with its Rust form or none>; js-runtime=<helpers used and the golden file replayed>; fixes=none pending`.
Acceptance: the three cargo commands pass; no new test.

When Fix 0 to 17 are committed and `cargo test -p crm-port` runs every `golden_*` test above, continue with the queue
(Q-020 on); for every later item that uses a JS built-in, a regex, or an upstream helper with an undefined/null
distinction, ask the supervisor for golden data first.
