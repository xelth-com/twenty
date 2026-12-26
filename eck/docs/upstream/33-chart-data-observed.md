# What the reference answers for the charts of a dashboard: observed (WP-099)

Twenty v2.74.0, 2026-12-25. The parts that only read ran on 3590, those that write (`language`, `own`, `saved`, `gone`) and the browser on the disposable clone on 3740. Tool `eck/corpus/tools/chart-data-observe.mjs`, started by
`eck/corpus/round/chart-data.sh`; the page in a browser: `chart-data-browser.mjs`, `chart-data-browser.sh`. Recordings: `eck/contract/v2.74.0/chart-data/`, cited as `part/case` and the number of the step in brackets, counted from 0.
Where something is **from source, not run**, it says so.

**The rules exist twice: in words here, and as a program in `eck/corpus/tools/chart-data-model.mjs`.** For every chart the tool asked, it also asked the group-by request of note 15 that belongs to it, computed the chart from that answer with the model, and compared the two
key by key. A step says `agrees: true` or names the differences, and holds the group-by request. **711 charts were compared so, 710 are equal**; the one that is not is a request the group-by refuses and the chart
does not (`axes/not` 13: a part named for a field that has none is ignored). The recordings are those of the last run of each part; the run before gave the same answers, step by step.

| parts | where | runs |
|---|---|---|
| `axes`, `dates`, `aggregates`, `orders`, `relations`, `filters`, `refusals`, `callers`, `stored`, `numbers` | 3590 | two or three |
| `shapes` | 3590 | four; the cases 13 to 15 of `limits` two |
| `own`, `language`, `saved`, `gone` | 3740 | two or three |
| `refetch` (the page) | 3740 | two: the same requests, other times |

On the way 3740 once ended its own process ("JavaScript heap out of memory" at 1 GB, while two objects were made) and took 14 minutes to come back; that run was thrown away.

## 1. What is asked

1. Three queries on `/metadata`, open to every signed-in caller: `barChartData`, `lineChartData`, `pieChartData`, each `(input: {objectMetadataId, configuration, widgetId?, pageFilterValues?})`. **The configuration comes from the page, not from the stored widget**; no id
   of a widget is needed, any configuration is computed (`axes/*`: none was ever stored).
2. The page sends the configuration as it read it from the widget, with `__typename` and every null, **without** the keys that only paint: `displayDataLabel`, `displayLegend`, `axisNameDisplay`, `description`, `color`, for a pie also `displayCategoryLabel`, `showCenterMetric`
   (`refetch/charts-open`). So `showLegend`, `showDataLabels`, `showCenterMetric` of the answer are always the defaults there (true, false, true); the page paints from the widget (from source, not run). `widgetId` is not sent while the dashboard filters are off.
3. A read of the widget fills in defaults (note 32, rule 3): a pie without an order comes back with `orderBy: "VALUE_DESC"`, asked directly without one it is ordered by the field (`saved/pie` 0 against `refusals/pie` 0).
4. **The number widget has no query of its own.** The page asks the list of the records for its aggregate alone, on `/graphql`: `query AggregateOpportunities($filter) { opportunities(filter: $filter) { sumAmountAmountMicros } }`, without `first` (`refetch/charts-open`,
   `numbers/widget`); dividing by a million, percent and rounding are the page's work. A ratio is two such requests, `totalCount` with and without the option (6, 7). The total in the middle of a pie is the same request again. There is no gauge in v2.74.0.
5. Values for the filters of a dashboard (`pageFilterValues`, `widgetId`) are taken and ignored while the flag `IS_DASHBOARD_FILTERS_ENABLED` is off (`filters/page`).

## 2. When it is asked again

Measured in the page of 3740, a loaded server, in two runs; the numbers are times after the **answer** of the write.

6. **After its own write** (a card dragged to another column) the page asks **both** requests of the figures again, at once: `AggregateEckCdBoards` (138 and 46 ms, `{filter: {}}`, the footer and the count of the view) and `EckCdBoardsGroupByAggregates` (149 and 47 ms, the sums of the columns:
   `groupBy: {kind: true}`, `limit: 3`, the filter over the shown options) (`refetch/board-own`). The page finds them by their names, so all of that object go out, whatever field was written (from source, not run). The records are not read again.
7. **After somebody else's write** the same two go out when the event arrives, here 2.0 to 5.5 seconds after the answer of the other's write; the page itself waits for nothing (from source, not run) (`refetch/board-other`, `board-other-size`). For a new record the records of the
   columns are read first, `EckCdBoardsGroupByRecords`, the two 100 ms later (`board-other-new`).
8. **The charts of an open dashboard do not follow the records.** Somebody else changed a number they add up: nothing was asked in 45 seconds (`refetch/charts-other`). The charts listen to no event of the records they count (from source, not run).
9. They are asked: when the dashboard is opened, each time, also when they were just shown (`refetch/charts-open`, `charts-again`); **after "Save", every chart and number of the page**, 90 to 570 ms after the answer, also when
   nothing was changed (`charts-save`, `charts-save-nothing`); when the editor is opened (the draft is asked) and when it is left with "Cancel" (`charts-cancel`). After a Save they go out with `__typename` as the last key, which changes the ids of the lines (rule 25).

## 3. The group-by request behind a chart

10. One request per chart, `<plural>GroupBy`, with one or two axes, one aggregate, and the filter of the widget. In `groupBy` stands for an axis:
    | axis | `groupBy` |
    |---|---|
    | a relation, one target of a morph relation | `{companyId: true}` |
    | a field of the related record | `{company: {name: true}}`, `{company: {address: {addressCity: true}}}`, for a date the object of the next row inside |
    | a date | `{closeDate: {granularity, timeZone, weekStartDay}}`, granularity `DAY` when none is given |
    | a part of a composite field | `{amount: {currencyCode: true}}` |
    | MULTI_SELECT, ARRAY | `{traits: {unnest: true}}`; with `splitMultiValueFields: false` `{traits: true}` |
    | anything else | `{stage: true}` |
11. `timeZone` is the `timezone` of the configuration, UTC when there is none (`dates/zone`). **The zone, first day, language, date and number format of the caller play no part** (`language/settings`: a Member set to Kiritimati, Saturday, day first, `1.000,00`). The zone and the first day in the
    widget are those of the one who made it.
12. `firstDayOfTheWeek` 0, 1, 6 is Sunday, Monday, Saturday, none is Monday; the weekdays as an axis begin with it too (`dates/zone` 9 to 16). **7 ("as the system has it") groups from Monday and names the weeks from Sunday**: the group of 30 December is called "Dec 29, 2024 - Jan 4, 2025" (`own/days` 7). 2 to 5 are accepted and fail when the axis is weeks or weekdays
    (`refusals/configuration` 20).
13. The order: the first axis has FIELD_ASC when none is given, the second none. FIELD_* is the field with nulls last in **both** directions, a date with its granularity; a relation by its label (first name, last name), then by id; VALUE_* is the aggregate. FIELD_POSITION_* and MANUAL ask for no order
    (`orders/*`). A SELECT comes in the order of its options (`own/choices` 4: ZEBRA, APPLE, MANGO), not in that of the alphabet as note 15, rule 16 says of v2.59.3; `contract/v2.74.0/group-by/order` has the same.
14. The limit is one more than is shown, to know that there are more: 101 with one axis and for bars side by side, **5001 with two axes and `groupMode: STACKED`, and for lines with two** (`shapes/limits`).
    **Two axes without a mode lose bars without a sign**: they are asked for with 101 groups, cut as if stacked, and answered as `GROUPED` with `hasTooManyGroups: false`. 75 companies by 5 stages: 51 companies, 24 are missing and nothing says so (`shapes/limits` 13, against 7: all 75). The page paints such a chart stacked (from
    source, not run), and its editor stores STACKED with the second axis (from source, not run), but **the three charts with two axes in the dashboards of the seed have no mode**.
15. **Which 100 are shown is decided by the order asked for**, so a chart by the options' position or by hand shows any 100 of more, as the database happens to give them (`shapes/limits` 15). Empty periods and options are put in afterwards.

## 4. From the groups to the points

In this order; each step is a function of the model.

16. **The number**: the count as it is; percent times 100, not rounded; an amount divided by a million; everything else as it is; null, or what is no number, is **0**. So the sum of a text or of a relation is 0 everywhere, the least DATE is 0, and **the first or last DATE_TIME is a number of
    milliseconds**: 1795280734240 (`aggregates/date`, `aggregates/not`).
17. `omitNullValues` (a pie: `hideEmptyCategory`) drops groups with an empty axis value **and groups whose number is 0**, and switches off rules 19 and 20 (`shapes/one` 4, 6; `own/choices` 3, 13).
18. **A relation**: the names are read for the caller, by the label field of the target. **Records without a name, or with blanks for one, drop out of the chart, and their numbers with them**; `omitNullValues` has nothing to do with it (`own/names` 0: two of ten things are nowhere). A thing whose owner was
    deleted reads as having none (`ownerId: null`, the note of the case) and is counted under "Not Set" (0, 6). Two of one name become "Same (1)", "Same (2)" in the order of their ids; a record that is called "Not Set" or "Unknown" always gets a number, because those words are taken, and one that is called "Same (1)" becomes "Same (1) (1)".
    Grouped by `owner.name` instead, equal names are one bar, blanks are shown, and an empty name counts as "Not Set" (7).
19. **Empty periods** are filled for DAY, WEEK, MONTH, QUARTER, YEAR when the granularity is **given in the configuration** (the default day of rule 10 is not filled: `dates/gaps`, `dates/granularity-bar` 18 against 1), from the first to the last group, not for a pie (`dates/gaps` 6), not for a date of a related record (from the model; the seed has one day only). **At most 100, from the earliest day on**: a
    year by days ends in April, `FIELD_DESC` turns those 100 round and "the greatest first" chooses among them, and `hasTooManyGroups` is true (`own/days` 0, 8, 19).
20. **Unused options** of a SELECT or MULTI_SELECT are filled with 0, in the order of the options, unless the filter left no group at all: then the chart is empty (`own/choices` 0, `own/nothing`, `filters/widget` 13). Not for a pie, not for RATING, not for `splitMultiValueFields: false`. A filter on one option therefore shows the others with 0 (`filters/widget` 0).
    On two axes the empty places are made for every value of the second axis that occurs beside a value of the first; the row "Not Set" is not filled (`own/choices` 7, 9).
21. **The words of a value**: null is "Not Set"; an option its label; several together "Curious, Friendly"; a rating its value, "RATING_4", and so the source of an actor, "IMPORT" (`axes/probe-bar` 1, 18); true and false "Yes" and "No"; the empty currency code "Not Set"; a number and the micros of an amount in short, one decimal: 999.96 is "1k", 1500000 "1.5m", 2.55 "2.5" (rounded as the binary number is). **The axis `amount.amountMicros` is not
    divided**: 12.5 euros are "12.5m" (`own/numbers` 4).
    Days: "Nov 20, 2026", "November 2026", "Q4 2026", "2026", "Nov 16 - 22, 2026", "Nov 30 - Dec 6, 2026", "Dec 28, 2026 - Jan 3, 2027"; `NONE` on a DATE "5/1/2024". Weekdays, months and quarters of the year come as English words from the group. **A date of a related record is not put into words**: "2026-11-18"
    (`relations/axis` 10), and an option of a related record is its value, not its label (from the model: `relations/axis` 11 has only empty ones).
22. **With an order given, it is made a second time, from what is shown**; without one the points stay as the database gave them, the empty value last. FIELD_ASC and FIELD_DESC: numbers by number, days by day, options **by their label**, all other things by their words with the comparison of the language ("Äpfel" before "apple"
    before "Apple"). **"Not Set" stands where these letters fall**, amid the texts, not at an end (`orders/boolean` 1, `orders/text`); so behind numbers upwards and before them downwards (`own/numbers` 8). Names of weekdays, months and quarters of the year stay as the database ordered them, Monday first (`orders/weekday`). For a **pie** an axis of
    amounts is put in order as text: "1100b", "1200b", "120b" (`orders/amount` 2).
    **With days the comparison contradicts itself**: two days are compared by date, a day and the empty value by their words, "August" < "Not Set" < "September". So the empty bar stands in the middle: "October 2026, September 2026, Not Set, August 2026", and which month it lands beside depends on the way the list is sorted (`own/days` 9 to 18). The
    `sort` of JavaScript gives the recorded place each time; another algorithm need not. Quarters: "Not Set" before "Q1".
    FIELD_POSITION_* by the position of the option, the empty value last upwards and first downwards; for a field without options the order is the database's own, any (`orders/boolean` 5 to 8). MANUAL: `manualSortOrder` holds raw values (labels are not found: `orders/manual` 3); what is not named comes after, as it came.
23. **Then the chart is cut** to 100 bars, points or slices.

## 5. Two axes, lines, sums

24. The rows of a bar chart are objects: `indexBy` is the name of the field with its part (`stage`, `amountCurrencyCode`, `companyAddress.addressCity`), one key per value of the second axis. With one axis the key is the name of the aggregate's field, `id` for a count, and `<name>-aggregate` when that is the axis too (`own/numbers` 7).
    `keys` are at most 50; **the rows still hold the values of those that were cut** (`shapes/limits` 9). A missing combination is not a zero in the row unless rule 19 or 20 made it (`shapes/limits` 7); in a line it is 0.
25. A line: `key` is `lc_` and the first 16 hex digits of SHA-256 over `<objectMetadataId>:<JSON of the configuration as it was sent>`, then `:` and the value or the field's name; `label` the value. The same chart asked with its keys in another order has other ids. At most 50 lines of 100 points (`shapes/limits` 10).
26. **Side by side, bars times keys are at most 100**: 75 companies by 5 stages show 20, and 5 stages by 75 companies show 2 (`shapes/limits` 6, 8). Because the request had only 101 groups, the numbers of the last ones may be incomplete, and `hasTooManyGroups` says true.
27. **Values with the same words overwrite each other when there are two axes.** 1000 and 1001 are both "1k": the row keeps the last number, not the sum (`own/numbers` 2, 3); so do a text "Not Set" and an empty one (`own/words` 2). With one axis both rows are there under one name.
28. `VALUE_*` on two axes orders by the sum of a row, for the second axis by the sum of the column over the rows that are shown (bars) or all of them (lines) (`orders/second-bar`, `orders/second-line`).
29. `isCumulative` adds along the order shown, downwards too: the last day first begins with its own number and ends with 150 (`dates/gaps` 5). A pie has none.
30. `groupMode` of the answer is that of the configuration, `GROUPED` when none is given, with one axis and with two (`shapes/two` 0; what it means for the limits: rule 14). `layout: HORIZONTAL` exchanges the two names of the axes and nothing else (`shapes/two` 5). `rangeMin`, `rangeMax`, `numberFormat`, `isStacked` of a line change nothing in the answer: they are the page's (`shapes/one` 8, `shapes/two` 7).
31. `formattedToRawLookup` leads from the words back to the raw value (a boolean stays one; days are the first day of the period), without the empty one; the page needs it to open the records behind a bar. The first axis overwrites the second where they have a word in common.
32. `hasTooManyGroups`: more than was shown, on either axis, or a period cut by rule 19. It is the only sign; the page warns in the settings of the chart, not in the picture (from source, not run). A chart without a mode is the exception (rule 14).
33. **Language**: only the name of the aggregate is translated, "Alle zählen von ID", "Summe von Amount", in the language of the profile, for a key in that of `x-locale`. "Not Set", "Yes", the names of months, and the label of the field stay as they are (`language/member`, `language/key`).

## 6. Filters

34. The filter of the widget is what the page keeps (`recordFilters`, `recordFilterGroups`: field id, operand, value as text), and **the server translates it**, with the function the page uses for its lists; the engine has it as `view_filter_to_gql_filter.rs`. The zone is that of the chart. Every operand of 20 fields, one of each type, and of four of their parts was compared with that function, step by step
    (`filters/operands-*`; the group-by request of each step holds the translated filter), relative days in three zones too (`filters/zones`).
35. "Me" is the caller. **For the API key there is no "me", and the filter falls away: it counts every record** (`filters/me` 3: 1800 tasks instead of none).
36. **A filter over a field that does not exist is left out without a word** (`filters/odd` 4), one with an empty value too (3). A field of another object is refused (5); an option that does not exist, an unknown operand, and a value of the wrong shape are INTERNAL_SERVER_ERROR (0, 1, 2, 6).

## 7. Who

37. Every caller with a credential, a Guest too (`callers/readable`); the figures are those the caller may read, as in note 15, rule 31. An object that may not be read: FORBIDDEN `Permission denied: Entity performing the request does not have permission`; a field on an axis, in the aggregate or in the filter: the same, with the name of the
    field only for the aggregate (`callers/object`, `callers/field`). A Member asking for `workflowRun`: FORBIDDEN too.
38. A relation to an object the caller may not read, as an axis: FORBIDDEN, with and without its name (`callers/object` 11, 13). Signed out: UNAUTHENTICATED.
39. The extensions of all these refusals carry no `subCode`, and `userFriendlyMessage` is "An error occurred." for each of them.

## 8. What is refused, and where

40. **The query checks the shape first**: BAD_USER_INPUT, all faults in one message with commas: `aggregateOperation must be one of the following values: MIN, MAX, …`, `timezone must be a valid IANA time-zone`, `layout should not be empty` (`refusals/configuration` 0 to 19). Unknown keys and null for every option are accepted (11, 12).
41. Then, the same for the three kinds but for the first words (`Bar chart data retrieval failed`, `Line …`, `Pie …`) (`refusals/bar`, `refusals/line`, `refusals/pie`; step numbers of all three):

    | | the chart | "Save" of a widget with it (`saved/bar`, `line`, `pie`, the same numbers; the number widget: `saved/aggregate`) |
    |---|---|---|
    | an aggregate, order or granularity that does not exist (1, 19, 20) | BAD_USER_INPUT, rule 40 | **stored, then INTERNAL_SERVER_ERROR, and the page cannot be read any more** |
    | no aggregate (5) | BAD_USER_INPUT | METADATA_VALIDATION_FAILED `Aggregate operation is required for graph widget "New"` |
    | the sum of a text, of a relation (2, 3) | zeros; ordered by its value, INTERNAL_SERVER_ERROR `Unknown aggregate field: sumFText` | stored; **the pie of the page then fails, because its default order is by value** |
    | RAW_JSON, FILES, `id`, `position`, `deletedAt` as an axis (6, 7, 11 to 13; also `searchVector`: `axes/not`) | BAD_USER_INPUT `Invalid widget configuration: … Field "id" is not supported in groupBy` | **stored** |
    | the other side of a relation (8) | BAD_USER_INPUT `… Unidentified field in groupBy: attachmentsId` | **stored** |
    | a composite field without its part (9) | INTERNAL_SERVER_ERROR `Query execution failed: … Composite field fCurrency requires a subfield to be specified` | BAD_USER_INPUT `Chart "New": Composite field "fCurrency" requires a subfield. Allowed: amountMicros, currencyCode` |
    | a part that does not exist (18); of a field without parts (17) | BAD_USER_INPUT; the part is ignored | BAD_USER_INPUT, both |
    | a field that does not exist, axis or aggregate (4, 14) | NOT_FOUND `Field metadata not found: <id>` | BAD_USER_INPUT `Chart "New": groupByFieldMetadataId "…" not found.` |
    | an axis of another object (15) | BAD_USER_INPUT `… Unidentified field in groupBy: species` | BAD_USER_INPUT `… must belong to objectMetadataId "…".` |
    | the aggregate of another object (`refusals/configuration` 25) | zeros | the same |
    | a zone that does not exist (22) | BAD_USER_INPUT | **stored** |
    | a day of a text (21) | the granularity is ignored | stored |
    | a filter over a field that does not exist (23) | **counts everything** (rule 36) | BAD_USER_INPUT `Chart "New": One of the chart filters uses field id "…", but it was deleted. Please remove or replace this filter rule.` |
    | a filter over a field of another object (24) | BAD_USER_INPUT | BAD_USER_INPUT |
    | an unknown operand, a value of the wrong shape (25, 26) | INTERNAL_SERVER_ERROR | METADATA_VALIDATION_FAILED, `Operand "LIKES" of a chart filter of widget "New" is not supported on field type "SELECT". Supported operands: …` |
    | a filter that is a text (27) | BAD_USER_INPUT `filter must be an object` | stored letter by letter, `{"0": "f", "1": "S", …}` |

42. **Three wrong words break a dashboard**: once an unknown aggregate, order or granularity is stored, every read of the layout is INTERNAL_SERVER_ERROR `Enum "GraphOrderBy" cannot represent value: "SIDEWAYS"`, so the page cannot be opened to take the widget out; a "Save" sent without it repairs it (`saved/bar` 1, 19, 20, `thenSavedWithoutIt`). An engine that refuses
    them before it writes takes nothing from the page.
43. Also refused by the query: two fields with many values, both split: BAD_USER_INPUT `Split multiple values can only be enabled when one grouped field is multi-value.` (`shapes/lists` 3); **a DATE_TIME with the granularity NONE**: INTERNAL_SERVER_ERROR `Cannot parse date string as PlainDate` (`dates/granularity-bar` 0, `own/days` 24), a DATE works; COUNT_UNIQUE_VALUES and the percentages of a morph
    relation: INTERNAL_SERVER_ERROR `Data validation error.` (`aggregates/others`); an object that does not exist: NOT_FOUND `Object metadata not found`.

## 9. When a field, an option or the object goes (`gone/chart`)

44. **Nothing happens to the widgets.** Their configurations keep the ids; only the deletion of the object takes its charts away with it (7).
45. A field deleted: a chart that has it as an axis or aggregate is NOT_FOUND `Field metadata not found: …`; **a chart that only filters by it answers without the filter**, with greater numbers and no sign (4). A field switched off: everything goes on (2).
46. An option taken away: its records have none now, "Not Set" (1); a chart that filters by it is INTERNAL_SERVER_ERROR `invalid input value for enum …`, with the name of the schema in the text.
47. **One such chart blocks "Save" of the whole dashboard**: `Chart "kinds by hand, two of them": Filter on "Kind" uses option(s) "ONE" that do not exist. Allowed values: "TWO", "THREE".`, `… but it was deleted. Please remove or replace this filter rule.` (1, 4, 5). The same when **the object is switched off**: `objectMetadataId "…" not found.`, while its charts are answered as
    before (6).

## 10. What was not observed

- Filters of a dashboard with the flag on: `pageFilterValues`, the bindings, the total of the pie under them.
- A date and an option of a related record with several values (rules 19, 21).
- The browser beyond section 2: the settings of a chart, the click on a bar.
- A record edited on the dashboard's own page (a table widget beside a chart).
- Charts under a rule that hides single records from a caller.

## 11. What is left changed on 3740

Nothing but `updatedAt` values and hashes. The objects, dashboards and records of `own`, `gone`, `saved` and the browser are deleted (no table is left), and the Member's language, zone, first day and formats were set back; both read in the database after the last run.
