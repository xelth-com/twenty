# GLM porting log

One entry per queue item, per `GLM_AGENT_BRIEF.md`.

## session preamble
Before the first item the branch's `eck/` workspace tree had been deleted
from git by an eck-snapshot migration that moved it to the ignored `.eck/`
directory (commit 9fab1ad1eb). The brief, the check script and the allowlist
all define `eck/` as the tracked location, so commit bd5afca8ef restored the
tree from c80317ba23 (byte-identical to `.eck/`, verified) and allow-listed
the `.gitignore` ignore line the tooling appends. All work happens under
`eck/`; `.eck/` (tool metadata) is left untouched.

## Q-001 port_errors
status: done
upstream: packages/twenty-server/src/engine/api/common/common-query-runners/errors/common-query-runner.exception.ts, packages/twenty-server/src/engine/api/graphql/graphql-query-runner/errors/graphql-query-runner.exception.ts, packages/twenty-server/src/engine/api/graphql/direct-execution/errors/graphql-direct-execution.exception.ts, packages/twenty-server/src/engine/api/rest/input-request-parsers/rest-input-request-parser.exception.ts, packages/twenty-server/src/engine/core-modules/record-transformer/record-transformer.exception.ts, packages/twenty-server/src/engine/record-filter/exceptions/record-filter.exception.ts, packages/twenty-server/src/engine/constants/standard-error-message.constant.ts
tests: 0 of 0 upstream cases (no spec files); 15 own
not ported: nothing
doubts: `CustomException` (src/utils/custom-exception.ts) was modelled as the
  struct `CustomException<C> { message, code, user_friendly_message }` per the
  queue note; the base class itself was not read. `userFriendlyMessage` is a
  lingui descriptor upstream; stored as the English text of `msg` (none of
  these seven files interpolates). `PortError` adds the code-less
  `BadRequest(String)` and `UserInputError(String)` variants the later parser
  items need; their `user_friendly_message()` is None by design.

## Q-056 error_mapping
status: done
upstream: packages/twenty-server/src/engine/api/common/common-query-runners/utils/common-query-runner-to-rest-api-exception-handler.util.ts, packages/twenty-server/src/engine/api/common/common-query-runners/utils/common-query-runner-to-graphql-api-exception-handler.util.ts, packages/twenty-server/src/engine/api/graphql/workspace-query-runner/utils/record-filter-graphql-api-exception-handler.util.ts, packages/twenty-server/src/engine/core-modules/record-transformer/utils/record-transformer-graphql-api-exception-handler.util.ts, packages/twenty-server/src/engine/api/rest/utils/workspace-query-runner-rest-api-exception-handler.util.ts, packages/twenty-server/src/engine/core-modules/graphql/utils/graphql-errors.util.ts (opened for the error-class extension codes)
tests: 0 of 0 upstream cases (no spec files); 15 own
not ported: the dispatcher branches for RecordShareException, UsageLimitException, ThrottlerException and TwentyOrmException (not Q-001 exception types; they fall through to the rethrow); the RecordValidationRuleException branch (Enterprise-licensed feature - exception and branch both left out); the CommonSelectFieldsException TYPE is not modelled, only its `'fields' parameter invalid. <message>` message format is ported as format_common_select_fields_rest_error
doubts: `NotFoundError(error)` upstream keeps message=exception.message with subCode/userFriendlyMessage extensions - reproduced as GraphqlApiException { code, message, sub_code, user_friendly_message }; only the four error classes the ported handlers construct are in GraphqlErrorCode, not the whole 16-value ErrorCode enum

## Q-002 query_constants
status: done
upstream: packages/twenty-shared/src/constants/{QueryMaxRecords,QueryDefaultLimitRecords,QueryMaxRecordsFromRelation,MutationMaxMergeRecords,DefaultNumberOfGroupsLimit,FieldForTotalCountAggregateOperation}.ts, packages/twenty-shared/src/types/ObjectRecordGroupBy.ts, packages/twenty-server/src/engine/api/common/constants/default-id-order-by-tiebreaker.constant.ts, packages/twenty-server/src/engine/api/common/common-select-fields/constants/max-selection-depth.constant.ts, packages/twenty-server/src/engine/api/graphql/graphql-query-runner/constants/connection-max-depth.constant.ts, packages/twenty-server/src/engine/api/common/common-query-runners/utils/get-find-many-page-size.util.ts, packages/twenty-server/src/engine/api/utils/is-ascending-order.util.ts, packages/twenty-server/src/engine/api/utils/get-effective-scan-order.util.ts, packages/twenty-server/src/engine/api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-order/utils/is-order-by-direction.util.ts
tests: 4 of 4 upstream cases (get-find-many-page-size.util.spec.ts); golden query-getFindManyPageSize.json 1200 rows replayed (golden_query_get_find_many_page_size); 9 own (8 behaviour tests incl. the NaN one + the golden test)
not ported: nothing (the type-only parts of ObjectRecordGroupBy.ts stay in TS)
doubts: the record-count constants are f64 (upstream compares parsed JS
  numbers such as Number('2.5') against them, so integers would lose cases);
  depths stay u32. default_id_order_by_tiebreaker returns a serde_json entry
  because every upstream caller appends it to a JSON order-by list.
  Math.min NaN fixed (review 01): `Math.min(NaN, 200)` is NaN
  (get-find-many-page-size.util.ts:16) while `f64::min` ignores the NaN; 44 golden rows (`last: NaN` with no `first`) failed before.
rules: regexes=none; js-runtime=Math.min NaN branch (query-getFindManyPageSize.json replayed); fixes=none pending

## Q-003 shared_basics
status: partial
upstream: packages/twenty-shared/src/utils/validation/isEmptyObject.ts, packages/twenty-shared/src/utils/typeguard/isPlainObject.ts, packages/twenty-shared/src/utils/validation/isValidUuid.ts, packages/twenty-shared/src/utils/validation/escapeForIlike.ts, packages/twenty-shared/src/utils/strings/capitalize.ts, packages/twenty-shared/src/utils/strings/pascalCase.ts, packages/twenty-shared/src/utils/strings/camelToSnakeCase.ts, packages/twenty-shared/src/utils/graphql/graphql-get-typename.util.ts; node_modules/lodash.camelcase/index.js 4.3.0 (ported, see lodash_camel_case.rs); @sniptt/guards build/guards/{structural,convenience}.js (isObject, isNonEmptyString)
tests: 34 of 41 upstream its ported (grep -cE '^\s*(it|test)\(' per spec: isEmptyObject 17 its, isPlainObject 4, capitalize 2, camelToSnakeCase 5, pascalCase 5, escapeForIlike 6, isValidUuid 2 = 41; ported camelToSnakeCase 5/5, capitalize 2/2, pascalCase 5/5, isPlainObject 4/4 (the `undefined` assertion of "should return false for primitives" is a test of its own: `is_plain_object_should_return_false_for_primitives`), escapeForIlike 6/6, isEmptyObject 10/17 (the `undefined` it is `should_return_false_for_undefined`), isValidUuid 2/2); golden replayed: lodash-camelcase.json 638, shared-pascalCase.json 983, shared-string-helpers.json 445, shared-isEmptyObject-isPlainObject.json 46 required (4 not expressible, 4 optional skipped and counted: 2 NaN rows and 2 rows with an `undefined` property inside an object, which a `serde_json::Value` cannot hold), plus new data from tools/gen_lodash_extra.js: lodash-camelcase-extra.json 3860, shared-pascalCase-extra.json 3860, shared-capitalize-extra.json 7187; 10 own (3 behaviour tests + 7 golden_* tests)
not ported: 7 isEmptyObject its need JS values JSON cannot express: "should return false for function", "should return true for Date object (as it has no enumerable keys)", "should return true for object created with Object.create(null)", "should return true for object with inherited properties only", "should return true for object with non-enumerable properties only", "should return false for array with custom properties", "should return false for Date object with custom properties"
doubts: `camel_case` is now lodash.camelcase 4.3.0 ported from its source: `deburr` (table generated from the library's own `deburredLetters` by tools/gen_deburr_table.js), apostrophe removal, `hasUnicodeWord` / `asciiWords` / `unicodeWords` (the `reUnicodeWord` alternation with its lookaheads and backtracking written by hand over UTF-16 code units, the regex crate having no look-around), `createCompounder`, `upperFirst` with `reUnicode` symbols. The contraction groups of `reUnicodeWord` are omitted: every `'` and U+2019 is removed before `words`, so they cannot match. `capitalize` (twenty-shared) was wrong for a first character outside the BMP: JS `charAt(0)` is one UTF-16 unit, so such a string is returned unchanged (found by shared-capitalize-extra.json, fixed). `is_empty_object` / `is_plain_object` take `Option<&Value>` (`None` = undefined). `to_lowercase` / `to_uppercase` of Rust stand for JS `toLowerCase` / `toUpperCase` (full Unicode mappings, final sigma, U+0130): 11,000+ golden rows agree; Unicode-version differences between Node 24 and Rust 1.97 are possible for newly added letters.
rules: regexes=lodash reUnicodeWord / reHasUnicodeWord / reAsciiWord / reLatin / reComboMark / reApos hand-coded as scans over UTF-16 units (Rust `regex` kept only for isValidUuid / uuidValidate); js-runtime=toLowerCase/toUpperCase via std, lodash.camelcase port (lodash-camelcase.json, shared-pascalCase.json, the three -extra files replayed), charAt(0) semantics of capitalize; fixes=none pending

## Q-004 composite_type_definitions
status: done
upstream: packages/twenty-shared/src/types/composite-types/{composite-type.interface,composite-type-definitions,actor,address,currency,emails,full-name,links,phones,rich-text}.composite-type.ts, packages/twenty-shared/src/constants/CurrencyCode.ts, packages/twenty-shared/src/constants/RichTextBlocknoteDeprecationReason.ts (opened for the blocknote deprecationReason)
tests: 0 of 0 upstream cases (data, no spec); 11 own
not ported: the random uuid v4 id each ACTOR source option mints per boot (not reproducible); the richTextValueSchema z.object (Q-042 territory); the *Metadata TS types
doubts: crm-port now depends on the crm-core crate (path dependency) for FieldType, as later queue items require. Upstream ACTOR source has isRequired: true while crm_core's SubField.required is false - crm-core's `required` is the stored-document rule, not the write-input rule; the drift test pins names/kinds to crm-core strictly and documents that single `required` divergence instead of hiding it. CURRENCY_CODES was generated mechanically from the TS enum (154 members). CompositeProperty is Clone but not Copy because FieldType::Unknown(String) is not Copy.

## Q-005 null_equivalent
status: done
upstream: packages/twenty-server/src/engine/record-filter/constants/null-equivalent-values.constant.ts, packages/twenty-server/src/engine/record-filter/utils/is-null-equivalent-text-field-value.util.ts, packages/twenty-server/src/engine/record-filter/utils/is-null-equivalent-array-field-value.util.ts, packages/twenty-server/src/engine/record-filter/utils/is-null-equivalent-raw-json-field-value.util.ts, packages/twenty-server/src/engine/record-filter/utils/find-postgres-default-null-equivalent-value.util.ts
tests: 38 of 38 upstream its ported (text 4/4, array 6/6, raw-json 7/7, find 21 its expanded to 27 asserts); 3 own
not ported: nothing
doubts: the predicates take Option<&Value> (None = undefined) per the conventions; find_postgres_default_null_equivalent_value collapses the repeated per-key ternaries of the ADDRESS/PHONES arms into shared helpers with the same outcome. default_composite_field_null_equivalent_value reproduces the upstream key ORDER (addressState before addressCountry before addressPostcode) because JSON.stringify consumers depend on it

## Q-006 rest_filter_tokenizer
status: done
upstream: packages/twenty-shared/src/utils/filter/get-open-quote-after-character.ts, packages/twenty-shared/src/utils/filter/split-filter-array-items.ts, packages/twenty-server/src/engine/api/rest/input-request-parsers/filter-parser-utils/{check-filter-query,is-wrapped-in-single-root-conjunction,parse-filter-content,add-default-conjunction}.util.ts
tests: 20 of 20 upstream its (grep -cE '^\s*(it|test)\(': add-default-conjunction 8, check-filter-query 2, parse-filter-content 10; each ported); golden rest-filter-tokenizer.json 1658 rows replayed (golden_rest_filter_tokenizer: addDefaultConjunctionIfMissing, checkFilterQuery, parseFilterContent, splitFilterArrayItems, isWrappedInSingleRootConjunction); 4 own (3 behaviour tests + the golden test)
regexes: root conjunction ^(or|and|not)\((.+)\)$ -> ^(or|and|not)\(([^\n\r\u{2028}\u{2029}]+)\)$ (JS `.` excludes LF, CR, U+2028, U+2029; parse-filter.util.ts:20-22); the regex is shared with parse_filter (Q-007)
own tests were wrong in commit bc2f13743c and fixed in 75ab239402
not ported: nothing
doubts: Conjunction + ROOT_FILTER_CONJUNCTION_REGEX are declared here rather than in Q-007's module (they live in parse-filter.util.ts upstream), per the queue note about the TS import cycle. is_wrapped_in_single_root_conjunction compares the closing index to chars().count()-1 where upstream compares to .length-1 (UTF-16 length); identical for every string whose last character is ')' (the golden rows agree). check_filter_query returns the concrete RestInputRequestParserException; PortError gained From impls for all six families this item
rules: regexes=root conjunction (see the regexes line); js-runtime=none; fixes=none pending

## Q-007 rest_filter_parser
status: done
upstream: packages/twenty-server/src/engine/api/rest/input-request-parsers/filter-parser-utils/{parse-base-filter,format-field-values,parse-filter,parse-filter-rest-request}.util.ts
tests: 13 of 13 upstream its (grep -cE '^\s*(it|test)\(' parse-base-filter 5, format-field-values 2, parse-filter 6; no it.each); golden rest-filter-parser.json 2513 rows replayed (golden_rest_filter_parser: parseFilterRestRequest, parseFilter, parseBaseFilter, formatFieldValue; NaN stays NaN in the replay, `FieldValue::to_json` is not used); 7 own (4 behaviour tests from the first session, 2 added with this fix: one-quote value, line terminators in the base-filter regex, + the golden test; `js_substring` has its own test in js.rs)
regexes: parseBaseFilter validity ^(.+)\[(.+)\]:(.+)$ -> ^([^\n\r\u{2028}\u{2029}]+)\[([^\n\r\u{2028}\u{2029}]+)\]:([^\n\r\u{2028}\u{2029}]+)$ (parse-base-filter.util.ts:26; compiled once in a OnceLock); the root conjunction regex is shared with Q-006 and listed there
not ported: nothing
doubts: FieldValue is its own enum (Text/Number/Bool/Array/Object(Vec<(String,FieldValue)>)) because serde_json::Value cannot carry the NaN of parseFloat('a') - the queue said "use serde_json::Value" for the unopened FieldValue type, but its own note to keep NaN as f64 forces this; to_json() maps NaN to null and canonicalises integral f64 to JSON integers (JS prints 1, not 1.0) - the golden replay does not use it. js.rs numbers are exact since FIX-1 (parseInt/parseFloat of 20+ digit values). parse_filter_rest_request takes Option<&str>: upstream returns {} for any non-string query value, which only None can express here. The lone-quote panic is fixed: a value of ONE quote character made `chars[1..0]` panic (21 golden rows); JS `value.substring(1, value.length - 1)` swaps its arguments and returns the quote itself (format-field-values.util.ts:43), now through `js_substring` (js.rs, JS semantics: NaN and negatives to 0, clamp to the length, swap); the same helper replaces the slice in the `in` / `containsAny` branch (line 20). The one `unwrap()` on the `not` branch is gone (parse_filter_content yields at least one element, so the fallback is unreachable).
rules: regexes=parseBaseFilter validity (see the regexes line) + root conjunction (Q-006); js-runtime=js_parse_int, js_parse_float (FIX-1), js_substring (rest-filter-parser.json replayed); fixes=none pending

## Q-008 rest_path_parser
status: done
upstream: packages/twenty-server/src/engine/api/rest/input-request-parsers/path-parser-utils/parse-core-path.utils.ts
tests: 13 of 13 upstream its (12 + the 4-method it.each as one ported test); 1 own
not ported: nothing
doubts: method is Option<&str> (None = spec requests without a method, never PATCH). The ^/rest strip uses strip_prefix, which like upstream's anchored replace also eats the prefix of /restful/... paths; split('/').filter(Boolean) drops empty segments as upstream does

## Q-009 rest_order_by_parser
status: done
upstream: packages/twenty-server/src/engine/api/rest/input-request-parsers/order-by-parser-utils/{utils/parse-order-by-rest-request-common.util,add-default-order-by-id.util,parse-order-by-rest-request.util}.ts, packages/twenty-server/src/engine/api/rest/input-request-parsers/order-by-with-group-by-parser-utils/parse-order-by-for-records-rest-request.util.ts
tests: 7 of 7 upstream its (grep -cE '^\s*(it|test)\(' parse-order-by-rest-request.util.spec.ts = 7); golden rest-order-by-parser.json 1233 rows replayed (golden_rest_order_by_parser: parseOrderByRestRequest, parseOrderByForRecordsWithGroupByRestRequest); 4 own (3 behaviour tests + the golden test)
not ported: nothing
doubts: the TRUE rule of the split (the earlier doubt, "keeps only the FIRST '[' part", was wrong): `const [fieldName, directionWithRightBracket] = orderByItem.split('[')` keeps the FIRST and the SECOND element of the full split, the rest is dropped: `a[AscNullsFirst[x]` is accepted with direction `AscNullsFirst`, `a[b[c]` reports direction `b` (parse-order-by-rest-request-common.util.ts:31). `replace(']', '')` removes the first `]` only. The direction check is the JS `in` operator on the enum object, so every own property name of Object.prototype (constructor, toString, valueOf, hasOwnProperty, isPrototypeOf, propertyIsEnumerable, toLocaleString, __proto__, __defineGetter__, __defineSetter__, __lookupGetter__, __lookupSetter__) passes and becomes the direction string in the output (`a[toString]` -> `{"a":"toString"}`); the list is Node v24.13.0's `Object.getOwnPropertyNames(Object.prototype)`. `fieldResult['__proto__'] = <string>` sets no key (so `__proto__` alone and the deepest `a.__proto__` contribute nothing), while the wrapping `{ [field]: fieldResult }` creates a real own `__proto__` key (`__proto__.a` -> `{"__proto__":{"a":"AscNullsFirst"}}`). The empty-object entry of the no-parameter case stays in the output as upstream produces it; a query value that is not a string (array, object, number) is the same as an absent one (`typeof orderByQuery !== 'string'`).
rules: regexes=none; js-runtime=`in` operator on the enum (Object.prototype names), `__proto__` assignment, split/replace semantics (rest-order-by-parser.json replayed); fixes=none pending

## Q-010 rest_pagination_params
status: done
upstream: packages/twenty-server/src/engine/api/rest/input-request-parsers/limit-parser-utils/parse-limit-rest-request.util.ts, packages/twenty-server/src/engine/api/rest/input-request-parsers/depth-parser-utils/parse-depth-rest-request.util.ts, packages/twenty-server/src/engine/api/rest/input-request-parsers/starting-after-parser-utils/parse-starting-after-rest-request.util.ts, packages/twenty-server/src/engine/api/rest/input-request-parsers/ending-before-parser-utils/parse-ending-before-rest-request.util.ts
tests: 13 of 13 upstream its (grep -cE '^\s*(it|test)\(': limit 5, depth 4, starting_after 2, ending_before 2; each ported); golden rest-pagination-params.json 298 required rows replayed (golden_rest_pagination_params: parseLimitRestRequest incl. the rows with defaultLimit/maxLimit, parseDepthRestRequest, parseStartingAfterRestRequest, parseEndingBeforeRestRequest); 3 own (2 behaviour tests + the golden test; the first log said 3 behaviour tests, it was 2)
not ported: the 20 optional rows of rest-pagination-params.json (NaN / Infinity / -0 query values: an Express query value is never one of them and a `serde_json::Value` cannot hold them); the test counts them (`optional_skipped == 20`)
doubts: limit/depth first branch on JS truthiness ('', 0, null falsy; '0' and [] truthy) then coerce with Number() semantics - both now in js.rs (js_truthy, js_number, js_string_to_number, js_to_string), exact since FIX-1/FIX-2 (`0b1`, `0o7`, a leading U+FEFF, a leading U+0085 and `1e+21` in the messages were the 19 failing rows, all from the shared helpers). The limit stays f64 because '2.5' is a legal limit upstream. `parse_depth_rest_request` now returns f64, not u32: for the query value '-0' JS returns `-0` (`+'-0'` is -0 and `[0, 1].includes(-0)` is true; golden row 273), which an integer type cannot say. The two `.expect("truthy")` calls are gone (`Option::filter` instead). Error messages interpolate the RAW query value via js_to_string (so -1 prints '-1', arrays print '1,2')
rules: regexes=none; js-runtime=js_truthy, js_number (Number()/unary plus), js_to_string (FIX-1; rest-pagination-params.json replayed); fixes=none pending

## Q-011 rest_flag_params
status: done
upstream: packages/twenty-server/src/engine/api/rest/input-request-parsers/{soft-delete-parser-utils/parse-soft-delete-rest-request,upsert-parser-utils/parse-upsert-rest-request,view-id-parser-utils/parse-view-id-rest-request,group-by-with-records/parse-include-records-sample-rest-request,fields-parser-utils/parse-fields-rest-request,aggregate-fields-parser-utils/parse-aggregate-fields-rest-request,group-by-parser-utils/parse-group-by-rest-request,order-by-with-group-by-parser-utils/parse-order-by-with-group-by-rest-request}.util.ts; packages/twenty-shared/src/utils/validation/isDefined.ts (read: `!isUndefined(value) && !isNull(value)`, lines 3-5)
tests: 32 of 32 upstream its (grep -cE '^\s*(it|test)\(': soft_delete 5, upsert 5, viewId 2, fields 5, aggregate 6, group_by 5, order_by-with-group-by 4); golden rest-flag-params.json 300 required rows replayed (golden_rest_flag_params; the 8 functions plus the 8 `isDefined` rows against `shared_basics::is_defined`); 4 own (include_records_sample has no spec of its own; null-as-undefined; aggregate key order; the golden test)
not ported: nothing of the specs. 11 optional rows of rest-flag-params.json are counted in the test, not hidden: 9 differ because `serde_json` is not `JSON.parse` (aggregate, group_by and order_by each for `[1e999]`, for nesting over 128 and for the lone surrogate escape `"\ud800"` - rows 223, 233, 234, 255, 265, 266, 287, 297, 298, the classes declared in the js.rs header "JSON.parse differences (declared)", FIX-3b), 2 cannot be given to the port at all (an `undefined` inside an array, a NaN isDefined input)
doubts: the earlier claim "a JSON null IS defined upstream, so fields=Null throws" was wrong and its test pinned it: upstream `isDefined` is `!isUndefined(v) && !isNull(v)` (isDefined.ts:3-5), so a null `fields` returns `undefined` and a null `aggregate` returns `{}`; the wrong doc comment and the assertion are deleted, `shared_basics::is_defined` carries the rule with its citation. The flag readers (soft_delete, upsert, include_records_sample, viewId) answer false / undefined for null either way. The `fields` parser trims with `js_trim` (JS whitespace, FIX-2). Aggregate keys are the string form of the item (js_to_string, FIX-1), `__proto__` creates no key (`acc['__proto__'] = true` sets the prototype slot) and integer-like keys come first (`js_order_own_keys`). `fields` returns Vec<String> in the Set's insertion order. The order_by-with-group-by BadRequest's second upstream argument (the code string) is only a NestJS description and is not carried. Test support: the golden loader replaces an unpaired surrogate escape by U+FFFD and parses with `unbounded_depth` (a row is nested deeper than 128), both only for the golden files
rules: regexes=none; js-runtime=isDefined rule, js_trim, js_to_string, own-key order, `__proto__` assignment, JSON.parse differences declared (rest-flag-params.json replayed); fixes=none pending

## Q-012 build_cursor_page
status: done
upstream: packages/twenty-server/src/engine/api/utils/build-cursor-page.util.ts, packages/twenty-server/src/engine/api/types/{cursor-page.type,cursor-page-flags.type,cursor-pagination-direction.type}.ts
tests: 3 of 3 upstream its; 1 own
not ported: nothing
doubts: takes Vec<TItem> by value (upstream's non-mutation is guaranteed by ownership rather than a copy); limit is usize

## Q-013 metadata_pagination
status: done
upstream: packages/twenty-server/src/engine/metadata-modules/pagination/utils/{parse-graphql-metadata-pagination,paginate-metadata-items-by-id,paginate-metadata-ordered-items,build-metadata-cursor-page,to-cursor-connection,find-many-items-with-cursor-pagination}.util.ts, packages/twenty-server/src/engine/api/rest/metadata/utils/{parse-metadata-rest-pagination,paginate-metadata-rest-items}.util.ts
tests: 12 of 12 upstream its (ordered-items spec 3/3; find-many spec 9 its: the two it.each tables ported against parse_graphql_metadata_pagination where the error is thrown, the connection-level expectations of the four fake-QueryBuilder its reproduced through find_many_items_with_cursor_pagination over the full dataset, the take(11) default-size case as its in-memory equivalent); 4 own (paging messages, REST parser)
not ported: findManyWithCursorPagination (the QueryBuilder variant) itself - its orderBy/andWhere/take SQL assertions have no portable counterpart; paginate-by-id-cursor.util.ts (REST, repository-based) - not in the queue's file list either
doubts: decodeCursorIdOrThrow uses the uuid PACKAGE's validate (shape-only, nil passes) - added shared_basics::uuid_validate, distinct from Twenty's is_valid_uuid. crm_core decode_cursor is stricter than upstream's decodeCursor (rejects non-object JSON) but every divergent input lands in the same UserInputError. localeCompare/< on ids is byte order for the lowercase-hex inputs, per the queue note; limit stays f64 (REST permits array/object coercion quirks) and JS slice truncation at take sites

## Q-014 filter_helpers
status: done
upstream: packages/twenty-server/src/engine/api/common/common-query-runners/utils/is-record-filter-empty.util.ts, packages/twenty-server/src/engine/record-filter/utils/assert-array-operator-value-is-non-empty-array-or-throw.util.ts, packages/twenty-server/src/engine/record-filter/utils/resolve-filter-key-field-metadata.util.ts (plus the two flat-entity lookup utils it calls, read for the indirection)
tests: 9 of 9 upstream its (is-record-filter-empty 9/9); 2 own for the two un-specced functions
not ported: nothing
doubts: and/or with a null value count as empty (upstream maps undefined to []); a defined NON-array and/or value would throw a TypeError upstream - here it counts as non-empty. resolve_filter_key_field_metadata takes three plain maps (name->id, join-column->id, id->field) with upstream's universalIdentifier indirection collapsed, per the queue note

## Q-015 resolve_order_by_leaves
status: done
upstream: packages/twenty-server/src/engine/api/utils/resolve-order-by-leaves.utils.ts, packages/twenty-server/src/engine/metadata-modules/field-metadata/utils/is-composite-field-metadata-type.util.ts, packages/twenty-server/src/engine/metadata-modules/flat-field-metadata/utils/{is-morph-or-relation-flat-field-metadata,build-field-maps-from-flat-object-metadata}.util.ts, packages/twenty-shared/src/utils/fieldMetadata/isMorphRelationHead.ts, packages/twenty-server/src/engine/metadata-modules/field-metadata/utils/compute-morph-or-relation-field-join-column-name.util.ts, packages/twenty-shared/src/types/RelationType.ts
tests: 16 of 16 upstream its ported (flatten 5, lenient/strict 2, RAW_JSON cursor 1, relation target resolution 2, permissions 3, no-valid-nested-direction 1, getCursorValueForLeaf 2); 0 own beyond the ported ones
not ported: assertFieldIsReadableOrThrow itself (permission hook) - the walk takes an AssertFieldIsReadable closure parameter and the three permission spec cases run through a test closure emulating it, including the timeline-activity rule the third case actually exercises
doubts: this item starts the port_metadata view (PortFieldMetadata/PortObjectMetadata/FieldMapsForObject, RelationType) with exactly the attributes this walk reads; build_field_maps_from_object_metadata reuses crm_core's join_column_name. The FlatEntityMaps universalIdentifier indirection is collapsed to HashMap<id,_>. Upstream asserts isNullable in fixtures but the walk never reads it - not in the view yet (Q-016 will need it). assertFieldIsReadable is a type alias to keep clippy's complexity lint quiet

## Q-016 cursor_keyset_filter
status: done
upstream: packages/twenty-server/src/engine/api/utils/{build-cursor-keyset-condition,build-cursor-leaf-where-condition,compute-cursor-arg-filter}.util.ts
tests: 24 of 24 upstream its (the whole compute-cursor-arg-filter.utils.spec.ts, one ported test per it)
not ported: nothing
doubts: the gtStrict/lt asymmetry ported as written (queue note). PortFieldMetadata gained is_nullable (`isNullable !== false`: only explicit false blocks the NULL branch). The default null check derives isStrictly NULL/NOT_NULL from the leaf condition as upstream's default parameter does. Outputs are serde_json Values and compared byte-for-byte against the spec's expectations

## Q-017 order_by_columns_to_select
status: done
upstream: packages/twenty-server/src/engine/api/utils/compute-order-by-leaf-column.util.ts, packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/{build-order-by-columns-to-select,build-columns-to-select}.ts, packages/twenty-server/src/engine/metadata-modules/field-metadata/utils/compute-column-name.util.ts (computeCompositeColumnName)
tests: 11 of 11 upstream its (build-order-by-columns 6/6, build-columns 5/5); 1 own for computeOrderByLeafColumn (no spec)
not ported: computeColumnName's non-composite/foreign-key half (not read by these files); build-columns-to-return.ts and get-all-selectable-column-names.util.ts (see the queue's duplicate_detection note)
doubts: flat column names reuse crm_core::composite_column_name / join_column_name (pascalCase of an already-camelCase sub-field name == upper_first). Outputs are serde_json objects of `true` keyed by column, insertion order preserved (id last in build_columns_to_select). A field id without metadata would throw upstream's FlatEntityMapsException - skipped here, fixtures never miss

## Q-018 filter_operators
status: done
upstream: packages/twenty-server/src/engine/api/common/common-args-processors/filter-arg-processor/constants/filter-operators.constant.ts, packages/twenty-server/src/engine/api/common/common-args-processors/filter-arg-processor/types/filter-operator.type.ts, packages/twenty-server/src/engine/api/common/common-args-processors/filter-arg-processor/utils/{get-operators-for-field-type,parse-number-value,validate-array-operator-value-or-throw,validate-is-empty-array-operator-value-or-throw,validate-is-operator-filter-value-or-throw,validate-operator-for-field-type-or-throw,validate-string-operator-value-or-throw}.util.ts, packages/twenty-shared/src/constants/FieldReferenceFilterOperators.ts, packages/twenty-shared/src/utils/filter/utils/isFieldReferenceFilterOperator.ts, packages/twenty-shared/src/utils/filter/utils/parseFieldReferenceFilterValue.ts
tests: 29 of 29 upstream its (get-operators 5/5 with the it.each expanded, parse-number 4/4, array 3/3, is-empty-array 4/4, is-value 5/5, operator-for-type 5/5, field-reference 3/3); 2 own (remaining type mappings, field-reference recognition)
not ported: nothing
doubts: parse_number_value returns Value::Null for parseFloat's NaN (JSON cannot carry NaN; logged here and true to the spec's expectation of NaN in spirit only). FilterOperator is &str (the union's members are all static strings). An unknown FieldType answers an empty operator list where upstream's assertUnreachable is compile-time only

## Q-019 validate_simple_fields
status: done
upstream: packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/{validate-text-field,validate-boolean-field,validate-number-field,validate-numeric-field,validate-uuid-field,validate-raw-json-field,validate-array-field,validate-rating-and-select-field,validate-multi-select-field,validate-overridden-position-field}-or-throw.util.ts
tests: 86 of 88 upstream its (text 10/10, boolean 9/10, number 13/13, numeric 7/7, uuid 5/5, raw-json 10/11, array 7/7, rating-and-select 5/5, multi-select 7/7, position 11/11); 2 own (message interpolation, code parameter)
not ported: the two spec cases that pass a JavaScript FUNCTION as the value (boolean, raw-json) - no JSON representation exists; every other input of those specs is ported
doubts: validators take JsValue (js.rs) because undefined and NaN are unreachable with serde_json alone; inspect() reproduces Node's util.inspect for the JSON domain ('x', [ 1, 2, 3 ], { key: 'value' }, undefined, NaN, ''). The error code is a parameter so Q-035's filter-side twins reuse the same functions with INVALID_ARGS_FILTER. The rating/select options-missing and multi-select options-missing errors use STANDARD_ERROR_MESSAGE as their friendly text

## FIX-1 js.rs numbers (and FIX-2 whitespace)
status: done
upstream: format-field-values.util.ts:30,33; parse-number-value.util.ts:19; parse-limit-rest-request.util.ts:19; validate-numeric-field-or-throw.util.ts (the callers); the behaviour itself comes from Node v24.13.0 and is checked by the golden files, not recalled
tests: 4 golden files replayed: js-parseInt.json 861, js-parseFloat.json 883, js-Number.json 899 (+1 optional), js-String-number.json 528 (tests golden_js_parse_int, golden_js_parse_float, golden_js_number, golden_js_string_number); FIX-2: js-string-trim.json 211 (golden_js_string_trim; `js_is_whitespace`, `js_trim`, `js_trim_start`, `js_trim_end` replace Rust's `trim`: the one JS-mirroring `.trim()` left in non-test code, the fields parser of rest_flag_params.rs, now uses `js_trim`); `golden_loader_decodes_all_tags` from Fix 0
not ported: JSON.parse (declared in the module doc of js.rs under "JSON.parse differences (declared)"; see Fix 3b)
doubts: the 1 optional row of js-Number.json (row 893, `Number([undefined])` = 0) is skipped and counted: `undefined` nested in an array cannot be held by `serde_json::Value`. Hex / octal / binary strings are converted with exact rounding at any length (digit-bits kept to 128 plus a sticky bit, then scaled by a power of two); decimal strings through `str::parse::<f64>` (correctly rounded). `js_number_to_string` takes the shortest digits of `{:e}`, then re-rounds to the same digit count with exact `{:.Ne}` formatting (ECMAScript picks the closest of the equally short candidates; Rust's shortest printer picked `...139.3` where JS prints `...139.2`, row 339). The golden loader needs serde_json's `float_roundtrip` feature (added as a dev-dependency of crm-port only): without it serde_json parses a golden number such as `123456789.12345679` one ulp off, which made 21 rows fail. The production code that turns a JSON request body into `f64` through serde_json without that feature has the same one-ulp error against JS: see the report, a decision for the owner of the gateway.
rules: regexes=none; js-runtime=js_parse_int, js_parse_float, js_string_to_number, js_number_to_string, js_is_whitespace/js_trim_start (js-parseInt/parseFloat/Number/String-number replayed); fixes=none pending

## FIX-3 js.rs inspect
status: done
upstream: Node v24.13.0 lib/internal/util/inspect.js (copy in eck/contract/js-golden/tools/reference/): formatValue, formatRaw (array and plain-object paths), formatPrimitive, formatNumber, strEscape, formatArray, formatProperty, groupArrayElements, reduceToSingleString, isBelowBreakLength, getStringWidth
tests: js-util-inspect.json 731 required rows + the 29 optional rows replayed (golden_js_util_inspect; the optional rows hold undefined / NaN / -0 inside arrays and objects, which the new `JsTree` value type can hold, so none is skipped); js-util-inspect-extra.json 681 rows (golden_js_util_inspect_extra), new data generated for this fix with tools/gen_inspect_extra.js: long multi-line strings (the ` +\n` splitter), strings over 10000 units, arrays over 100 items, column grouping with wide/combining/zero-width characters, integer-like key order, odd keys, 400 deep seeded random values; 1 own test (inspect_basics, values checked against `node -e`)
not ported: nothing of the JSON domain. Outside it (declared in the js_inspect.rs module doc): Map, Set, Date, RegExp, Error, typed arrays, functions, getters, symbols, bigint, circular references, custom inspect, prototype chains, sparse arrays
doubts: (1) `getStringWidth` (column grouping of arrays of more than 6 items) uses ICU's per-code-point width, measured on Node v24.13.0 for every code point by tools/gen_width_table.js (`node --expose-internals`) and embedded as the 493 ranges of js_string_width_table.rs: the data is Node's, not recalled; Node first normalises to NFC, which this port does not (matters only for combining sequences that compose into a character of a different width, e.g. decomposed Hangul). (2) object keys are put in JS own-key order (array-index keys ascending first, then insertion order) when a `serde_json::Value` is converted to `JsTree`. (3) the new generator and data file are additions under eck/contract/js-golden/, no existing file edited.
rules: regexes=none (Node's strEscape / keyStrRegExp are hand-coded scans: `^[a-zA-Z_][a-zA-Z_0-9]*$` -> is_plain_key); js-runtime=js_number_to_string (Fix 1), util.inspect port, getStringWidth table (js-util-inspect.json + js-util-inspect-extra.json replayed); fixes=none pending

## FIX-3b JSON.parse declared
status: done
upstream: none (declaration only)
tests: js-JSON-parse.json (264 rows, informational) is not replayed: no code was written
not ported: a JSON parser. The module doc of js.rs lists, under "JSON.parse differences (declared)", the classes in which serde_json differs from `JSON.parse`: `1e999` / `-1e999`, lone surrogate escapes, nesting over 128, `-0`, integers beyond 2^64. The doc comment was written in the Fix 1 commit (it belongs to the js.rs header)
doubts: see Q-011 (the 11 optional rows of rest-flag-params.json depend on these classes)
rules: regexes=none; js-runtime=none; fixes=none pending
