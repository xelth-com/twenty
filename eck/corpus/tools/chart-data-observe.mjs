// What stock Twenty answers for the charts of a dashboard (WP-099, note 33). Every chart is asked twice: as the page asks it, and as the group-by request of note 15
// that `chart-data-model.mjs` names for it; the chart computed from the second is compared with the first, exactly.
//
//   bash eck/corpus/round/chart-data.sh <part,part|all> <out name>     on the server, through `wt.sh runfree`
//
// The parts read the seed; `own` and `gone` make objects of their own for what the seed does not hold, `saved` a dashboard, and delete them at the end; `language` puts the profile it changes back.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { sleep, CONTRACT_DIR } from './lib.mjs';
import { CALLERS, ORIGIN, PLURAL, Slow, as, ask, closeSessions, gql, setKey, setOut, setPart, writeJson } from './live-lib.mjs';
import { aggregateKey, chartFrom, groupByRequest, uniqueLabels } from './chart-data-model.mjs';

const META = { route: '/metadata' };
const cap = (s) => s[0].toUpperCase() + s.slice(1);
const uuid = () => crypto.randomUUID();
const DOCS = {
  bar: 'query BarChartData($input: BarChartDataInput!) { barChartData(input: $input) { data indexBy keys series { key label } xAxisLabel yAxisLabel showLegend showDataLabels layout groupMode hasTooManyGroups formattedToRawLookup } }',
  line: 'query LineChartData($input: LineChartDataInput!) { lineChartData(input: $input) { series { key label data { x y } } xAxisLabel yAxisLabel showLegend showDataLabels hasTooManyGroups formattedToRawLookup } }',
  pie: 'query PieChartData($input: PieChartDataInput!) { pieChartData(input: $input) { data { key value } showLegend showDataLabels showCenterMetric hasTooManyGroups formattedToRawLookup } }',
};

// ---- the data model ------------------------------------------------------------------------------------------------------------------------------------------

const world = { objects: {}, fields: {} }; const plural = { ...PLURAL };
const load = async () => {
  const d = await ask(await as('admin'), 'query Objects { objects(paging: { first: 200 }) { edges { node { id nameSingular namePlural labelIdentifierFieldMetadataId fieldsList { id name label type options relation { targetObjectMetadata { nameSingular } } morphRelations { sourceFieldMetadata { id name label } targetObjectMetadata { nameSingular } } } } } } }', {}, META);
  for (const { node: o } of d.objects.edges) {
    plural[o.nameSingular] = o.namePlural; const fields = o.fieldsList.map((f) => ({ id: f.id, name: f.name, label: f.label, type: f.type, options: f.options ? [...f.options] : undefined, target: f.relation?.targetObjectMetadata?.nameSingular, of: o.nameSingular, relation: f.relation, morphRelations: f.morphRelations }));
    // a relation to one of several objects: one more field for each of them; the answer calls it as the whole, the database by its target (note 10, section on morph relations)
    for (const f of o.fieldsList) for (const m of f.morphRelations ?? []) if (!fields.some((x) => x.id === m.sourceFieldMetadata.id)) fields.push({ ...m.sourceFieldMetadata, name: `${f.name}${cap(m.targetObjectMetadata.nameSingular)}`, type: f.type, target: m.targetObjectMetadata.nameSingular, of: o.nameSingular });
    for (const f of fields) world.fields[f.id] = f; world.objects[o.nameSingular] = { id: o.id, fields, label: fields.find((f) => f.id === o.labelIdentifierFieldMetadataId) };
  }
};
const field = (objectName, name) => world.objects[objectName].fields.find((f) => f.name === name) ?? (() => { throw new Error(`no field ${objectName}.${name}`); })();

/** The configuration as it is stored: `{ stored }` is one read from a widget, `x`, `y`, `of` are names of fields (`amount.currencyCode`: with a part), the rest as in the type. */
const configuration = (kind, objectName, { stored, x, by, order, manual, y, yBy, yOrder, yManual, of = 'id', op = 'COUNT', ...more }) => {
  if (stored) return stored;
  const axis = (name) => { const [f, ...sub] = name.split('.'); return [field(objectName, f).id, sub.length ? sub.join('.') : undefined]; };
  const base = { configurationType: `${kind.toUpperCase()}_CHART`, aggregateFieldMetadataId: field(objectName, of).id, aggregateOperation: op }; const [xId, xSub] = axis(x); const set = (o) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined));
  if (kind === 'pie') return { ...base, ...set({ groupByFieldMetadataId: xId, groupBySubFieldName: xSub, dateGranularity: by, orderBy: order, manualSortOrder: manual }), ...more };
  const [yId, ySub] = y ? axis(y) : [];
  return { ...base, ...set({ primaryAxisGroupByFieldMetadataId: xId, primaryAxisGroupBySubFieldName: xSub, primaryAxisDateGranularity: by, primaryAxisOrderBy: order, primaryAxisManualSortOrder: manual,
    secondaryAxisGroupByFieldMetadataId: yId, secondaryAxisGroupBySubFieldName: ySub, secondaryAxisGroupByDateGranularity: yBy, secondaryAxisOrderBy: yOrder, secondaryAxisManualSortOrder: yManual, ...(kind === 'bar' ? { layout: 'VERTICAL' } : {}) }), ...more };
};

// ---- asking ---------------------------------------------------------------------------------------------------------------------------------------------------

const send = async (caller, document, variables, more) => {
  for (let attempt = 0; ; attempt++) {
    try { return await gql(caller ? await as(caller) : null, document, variables, more); } catch (e) { if (!(e instanceof Slow) || attempt >= 6) throw e; console.log('  (too slow, asked again)'); await sleep(15000); }
  }
};
const errorOf = (json) => json.errors && { errors: json.errors };
const namesOf = async (objectName, ids, caller) => {
  const { label } = world.objects[objectName]; const names = new Map(); if (!ids.length || !label) return names;
  const part = { FULL_NAME: '{ firstName lastName }', LINKS: '{ primaryLinkUrl primaryLinkLabel }', EMAILS: '{ primaryEmail }' }[label.type] ?? '';
  for (let i = 0; i < ids.length; i += 200) {
    const q = `query Names($ids: [UUID!]) { ${plural[objectName]}(filter: { id: { in: $ids } }, first: 200) { edges { node { id ${label.name} ${part} } } } }`; const r = await send(caller, q, { ids: ids.slice(i, i + 200) }); if (r.json.errors) return names;
    for (const { node } of r.json.data[plural[objectName]].edges) names.set(node.id, label.type === 'FULL_NAME' ? `${node[label.name]?.firstName ?? ''} ${node[label.name]?.lastName ?? ''}`.trim() : node[label.name]);
  }
  return names;
};
const OPERATION = { COUNT: 'Count all', COUNT_UNIQUE_VALUES: 'Count unique values', COUNT_EMPTY: 'Count empty', COUNT_NOT_EMPTY: 'Count not empty', COUNT_TRUE: 'Count true', COUNT_FALSE: 'Count false', PERCENTAGE_EMPTY: 'Percent empty', PERCENTAGE_NOT_EMPTY: 'Percent not empty', MIN: 'Min', MAX: 'Max', AVG: 'Average', SUM: 'Sum' };

// the indexes of a new object are made by a job, and until then the data model takes no change
const metadata = async (query, variables) => { for (let i = 0; ; i++) { try { return await ask(await as('admin'), query, variables, META); } catch (e) { if (i === 100 || !/deferred schema operation/.test(e.message)) throw e; await sleep(8000); } } };
const records = async (query, variables) => ask(await as('admin'), query, variables);
const plainly = (v) => (Array.isArray(v) ? v.map(plainly) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, plainly(v[k])])) : v);
const differences = (a, b, at = '', out = []) => {
  if (out.length > 8) return out;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) differences(a[k], b[k], `${at}/${k}`, out);
  else if (JSON.stringify(a) !== JSON.stringify(b)) out.push({ at, computed: a === undefined ? 'nothing' : a, answered: b === undefined ? 'nothing' : b });
  return out;
};

/** The filter of a widget as a filter of records, by the function the reference and its page share; the image holds it, the source tree does not. */
const { computeRecordGqlOperationFilter: shared } = await import('/app/packages/twenty-shared/dist/utils/index.mjs'); const members = {};
const filterOf = async (c, caller) => {
  if (caller !== 'key') members[caller] ??= (await ask(await as(caller), 'query Me { currentUser { workspaceMember { id } } }', {}, META)).currentUser.workspaceMember.id;
  return shared({ fieldMetadataItems: Object.values(world.fields), recordFilters: c.filter.recordFilters ?? [], recordFilterGroups: c.filter.recordFilterGroups ?? [], filterValueDependencies: { timeZone: c.timezone ?? 'UTC', currentWorkspaceMemberId: members[caller] } });
};

/** The chart computed from the group-by request, or why it cannot be. */
const compute = async (kind, objectName, c, { caller, filter }) => {
  const { aggregate, ...variables } = groupByRequest(kind, c, world); const O = cap(objectName); const root = `${plural[objectName]}GroupBy`;
  const document = `query Equivalent($groupBy: [${O}GroupByInput!]!, $filter: ${O}FilterInput, $orderBy: [${O}OrderByWithGroupByInput!], $limit: Int) { ${root}(groupBy: $groupBy, filter: $filter, orderBy: $orderBy, limit: $limit) { groupByDimensionValues ${aggregate} } }`;
  if (filter || c.filter) variables.filter = filter ?? await filterOf(c, caller);
  const r = await send(caller, document, variables); const request = { document, variables }; if (r.json.errors) return { request, refused: r.json.errors[0].message };
  const groups = r.json.data[root]; const labels = {};
  const bare = (id, sub, i, axis) => { const f = world.fields[id]; return f && ['RELATION', 'MORPH_RELATION'].includes(f.type) && !sub && f.target ? { f, i, axis } : null; };
  for (const b of [kind === 'pie' ? bare(c.groupByFieldMetadataId, c.groupBySubFieldName, 0, 'x') : bare(c.primaryAxisGroupByFieldMetadataId, c.primaryAxisGroupBySubFieldName, 0, 'x'), bare(c.secondaryAxisGroupByFieldMetadataId, c.secondaryAxisGroupBySubFieldName, 1, 'y')].filter(Boolean)) {
    const ids = [...new Set(groups.map((g) => g.groupByDimensionValues[b.i]).filter((v) => typeof v === 'string'))]; labels[b.axis] = uniqueLabels(ids, await namesOf(b.f.target, ids, caller));
  }
  const words = `${OPERATION[c.aggregateOperation]} of ${world.fields[c.aggregateFieldMetadataId].label}`;
  const prefix = `lc_${crypto.createHash('sha256').update(world.objects[objectName].id).update(':').update(JSON.stringify(c)).digest('hex').slice(0, 16)}:`;
  return { request, groups, chart: chartFrom(kind, c, world, { groups, key: aggregate, labels, aggregateWords: words, prefix }) };
};

/** The probe holds texts of many thousand letters; a recording names them by their length and their beginning. */
const shorten = (v) => { const text = (t) => (t.length > 300 ? `<${t.length} characters: ${t.slice(0, 40)}>` : t);
  return typeof v === 'string' ? text(v) : Array.isArray(v) ? v.map(shorten) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [text(k), shorten(x)])) : v; };

let agreed = 0; const disagreed = [];
/** `charts`: `[what, kind, object, short configuration, { caller, filter, raw, input }]`; `raw` is a configuration sent as it is, without a comparison. */
const kase = async (id, title, charts, { note } = {}) => {
  const steps = [];
  for (const [what, kind, objectName, short, more = {}] of charts) {
    const { caller = 'admin', filter, raw, input, locale } = more; const asItIs = 'raw' in more; const c = asItIs ? raw : configuration(kind, objectName, short); const variables = { input: { objectMetadataId: world.objects[objectName]?.id ?? objectName, configuration: c, ...input } };
    const r = await send(caller, DOCS[kind], variables, { ...META, ...(locale ? { headers: { 'x-locale': locale } } : {}) }); const answer = r.json.data?.[`${kind}ChartData`];
    const step = { step: what, as: caller ? `${caller} (${CALLERS[caller]?.role ?? caller})` : 'nobody', chart: kind, object: objectName, ...(short ? { fields: short } : {}), request: { route: '/metadata', document: `${cap(kind)}ChartData`, variables }, status: r.status, response: r.json };
    if (answer && !asItIs) {
      const twin = await compute(kind, objectName, c, { caller, filter }); step.groupBy = twin.request;
      if (twin.refused) { step.groupBy.refused = twin.refused; step.agrees = 'the group-by request is refused'; } else {
        const wrong = differences(plainly(twin.chart), plainly(answer)); if (twin.groups.length <= 12) step.groupBy.answer = twin.groups; else step.groupBy.groups = twin.groups.length;
        step.agrees = wrong.length === 0 ? true : { differences: wrong };
      }
      if (step.agrees === true) agreed += 1; else disagreed.push(`${id} [${what}] ${step.agrees.differences ? JSON.stringify(step.agrees.differences).slice(0, 700) : twin.refused}`);
    }
    steps.push(step);
  }
  writeJson(path.basename(id), { case: id, title, ...(note ? { note } : {}), documents: DOCS, at: new Date().toISOString(), steps: steps.map((s) => ({ ...s, response: shorten(s.response), ...(s.groupBy?.answer ? { groupBy: { ...s.groupBy, answer: shorten(s.groupBy.answer) } } : {}) })) });
  console.log(`  ${id}: ${steps.map((s) => (s.response.errors ? `!${s.response.errors[0].extensions?.code}` : s.agrees === true ? '=' : s.agrees === undefined ? 'read' : 'DIFFERS')).join(' ')}`);
  return steps;
};

// ---- the parts ------------------------------------------------------------------------------------------------------------------------------------------------

const P = 'eckProbe'; const O = 'opportunity';
const GRANULARITIES = ['NONE', 'DAY', 'WEEK', 'MONTH', 'QUARTER', 'YEAR', 'DAY_OF_THE_WEEK', 'MONTH_OF_THE_YEAR', 'QUARTER_OF_THE_YEAR'];
const PARTS = {};

PARTS.axes = async () => {
  const probe = ['fSelect', 'fRating', 'fMultiSelect', 'fArray', 'fBoolean', 'fText', 'fNumber', 'fUuid', 'fDate', 'fDateTime', 'fCurrency.amountMicros', 'fCurrency.currencyCode', 'fAddress.addressCity', 'fAddress.addressLat', 'fFullName.firstName', 'fEmails.primaryEmail', 'fPhones.primaryPhoneNumber', 'fLinks.primaryLinkUrl', 'fActor.source', 'fActor.name', 'fRelation', 'fRelation.name', 'fMorphRelationCompany'];
  for (const kind of ['bar', 'line', 'pie']) await kase(`axes/probe-${kind}`, `One axis of every type, counted (${kind})`, probe.map((x) => [x, kind, P, { x }]));
  await kase('axes/not', 'What cannot be an axis', ['id', 'position', 'deletedAt', 'fRawJson', 'fFiles', 'fRichText', 'fRichText.markdown', 'fCurrency', 'fFullName', 'fAddress', 'fMorphRelation', 'attachments', 'searchVector', 'fText.nothing', 'fCurrency.nothing', 'fRelation.nothing', 'fRelation.accountOwner'].map((x) => [x, 'bar', P, { x }]));
  await kase('axes/seed', 'The axes a dashboard would have', [['stages', 'bar', O, { x: 'stage' }], ['stages, the amount', 'bar', O, { x: 'stage', of: 'amount', op: 'SUM' }], ['the stages of a pie', 'pie', O, { x: 'stage' }], ['the traits of the pets', 'bar', 'pet', { x: 'traits' }], ['the traits together', 'bar', 'pet', { x: 'traits', splitMultiValueFields: false }],
    ['the species', 'bar', 'pet', { x: 'species' }], ['kibble', 'bar', 'pet', { x: 'species', of: 'averageCostOfKibblePerMonth', op: 'AVG' }], ['the state of the tasks', 'pie', 'task', { x: 'status' }], ['work policy', 'bar', 'company', { x: 'workPolicy' }], ['cities', 'bar', 'company', { x: 'address.addressCity', order: 'VALUE_DESC' }]]);
};

PARTS.dates = async () => {
  for (const kind of ['bar', 'pie']) await kase(`dates/granularity-${kind}`, `Every granularity of a DATE_TIME and of a DATE (${kind})`, [...GRANULARITIES.map((by) => [`closeDate ${by}`, kind, O, { x: 'closeDate', by }]), ...GRANULARITIES.map((by) => [`fDate ${by}`, kind, P, { x: 'fDate', by }]), ['no granularity at all', kind, O, { x: 'closeDate' }]]);
  await kase('dates/zone', 'The time zone and the first day of the week', [...['Pacific/Kiritimati', 'America/Los_Angeles', 'Europe/Berlin'].flatMap((timezone) => ['DAY', 'WEEK', 'MONTH'].map((by) => [`${by} in ${timezone}`, 'line', O, { x: 'closeDate', by, timezone }])),
    ...[0, 1, 6, 7].flatMap((firstDayOfTheWeek) => ['WEEK', 'DAY_OF_THE_WEEK'].map((by) => [`${by}, first day ${firstDayOfTheWeek}`, 'bar', O, { x: 'closeDate', by, firstDayOfTheWeek }])), ['a created time by day in Berlin', 'bar', P, { x: 'createdAt', by: 'DAY', timezone: 'Europe/Berlin' }]]);
  await kase('dates/gaps', 'Empty periods', [['days', 'bar', O, { x: 'closeDate', by: 'DAY' }], ['days, the last first', 'bar', O, { x: 'closeDate', by: 'DAY', order: 'FIELD_DESC' }], ['days, the greatest first', 'bar', O, { x: 'closeDate', by: 'DAY', order: 'VALUE_DESC' }], ['days without the empty ones', 'bar', O, { x: 'closeDate', by: 'DAY', omitNullValues: true }], ['days, added up', 'line', O, { x: 'closeDate', by: 'DAY', isCumulative: true }],
    ['days, added up, the last first', 'line', O, { x: 'closeDate', by: 'DAY', isCumulative: true, order: 'FIELD_DESC' }], ['days of a pie', 'pie', O, { x: 'closeDate', by: 'DAY' }], ['weeks and stages', 'bar', O, { x: 'closeDate', by: 'WEEK', y: 'stage', groupMode: 'STACKED' }], ['stages and months', 'bar', O, { x: 'stage', y: 'closeDate', yBy: 'MONTH', groupMode: 'STACKED' }], ['days and stages', 'line', O, { x: 'closeDate', by: 'DAY', y: 'stage' }],
    ['days with an unset date', 'line', 'task', { x: 'dueAt', by: 'DAY' }], ['through a relation', 'bar', O, { x: 'company.createdAt', by: 'MONTH' }]]);
};

const AGGREGATES = ['COUNT', 'COUNT_UNIQUE_VALUES', 'COUNT_EMPTY', 'COUNT_NOT_EMPTY', 'PERCENTAGE_EMPTY', 'PERCENTAGE_NOT_EMPTY'];
PARTS.aggregates = async () => {
  await kase('aggregates/number', 'Every aggregate of a number', [...AGGREGATES, 'MIN', 'MAX', 'AVG', 'SUM'].map((op) => [op, 'bar', P, { x: 'fSelect', of: 'fNumber', op }]));
  await kase('aggregates/currency', 'Every aggregate of an amount', [...AGGREGATES, 'MIN', 'MAX', 'AVG', 'SUM'].map((op) => [op, 'bar', O, { x: 'stage', of: 'amount', op }]));
  await kase('aggregates/boolean', 'Every aggregate of a yes or no', [...AGGREGATES, 'COUNT_TRUE', 'COUNT_FALSE'].map((op) => [op, 'bar', P, { x: 'fSelect', of: 'fBoolean', op }]));
  await kase('aggregates/date', 'The aggregates of a time and of a date', [...['MIN', 'MAX', 'COUNT_UNIQUE_VALUES', 'PERCENTAGE_EMPTY'].flatMap((op) => [[`closeDate ${op}`, 'bar', O, { x: 'stage', of: 'closeDate', op }], [`fDate ${op}`, 'bar', P, { x: 'fSelect', of: 'fDate', op }]])]);
  await kase('aggregates/others', 'The counts of the other types', ['fText', 'fMultiSelect', 'fArray', 'fRating', 'fCurrency', 'fAddress', 'fEmails', 'fFullName', 'fRelation', 'fFiles', 'fRawJson', 'fMorphRelationCompany'].flatMap((of) => ['COUNT_UNIQUE_VALUES', 'PERCENTAGE_NOT_EMPTY'].map((op) => [`${of} ${op}`, 'pie', P, { x: 'fSelect', of, op }])));
  await kase('aggregates/not', 'Aggregates that do not fit the field', [['SUM', 'fText'], ['AVG', 'fRating'], ['MIN', 'fSelect'], ['COUNT_TRUE', 'fNumber'], ['SUM', 'fDate'], ['MAX', 'fRating']].map(([op, of]) => [`${op} of ${of}`, 'bar', P, { x: 'fSelect', of, op }]));
};

const ORDERS = ['FIELD_ASC', 'FIELD_DESC', 'FIELD_POSITION_ASC', 'FIELD_POSITION_DESC', 'VALUE_ASC', 'VALUE_DESC'];
PARTS.orders = async () => {
  for (const [name, o, x, more] of [['select', O, 'stage', {}], ['multi-select', 'pet', 'traits', {}], ['rating', P, 'fRating', {}], ['number', P, 'fNumber', {}], ['text', P, 'fText', {}], ['job-title', 'person', 'jobTitle', {}], ['boolean', P, 'fBoolean', {}], ['month', O, 'closeDate', { by: 'MONTH' }], ['weekday', O, 'closeDate', { by: 'DAY_OF_THE_WEEK' }], ['amount', O, 'amount.amountMicros', {}], ['currency', O, 'amount.currencyCode', {}], ['relation', O, 'company', {}], ['relation-part', O, 'company.name', {}]]) {
    await kase(`orders/${name}`, `The orders of ${o}.${x}`, [['none', 'bar', o, { x, ...more }], ...ORDERS.flatMap((order) => ['bar', 'pie'].map((kind) => [`${order} ${kind}`, kind, o, { x, ...more, order }]))]);
  }
  await kase('orders/manual', 'An order made by hand', [['all', 'bar', O, { x: 'stage', order: 'MANUAL', manual: ['MEETING', 'NEW', 'CUSTOMER', 'PROPOSAL', 'SCREENING'] }], ['some', 'bar', O, { x: 'stage', order: 'MANUAL', manual: ['MEETING', 'NOTHING', 'NEW'] }], ['none given', 'bar', O, { x: 'stage', order: 'MANUAL' }], ['by the label', 'bar', O, { x: 'stage', order: 'MANUAL', manual: ['Meeting', 'New'] }], ['of a pie', 'pie', O, { x: 'stage', order: 'MANUAL', manual: ['PROPOSAL', 'NEW'] }],
    ['with a place for the empty one', 'bar', P, { x: 'fSelect', order: 'MANUAL', manual: ['TWO', 'Not Set', 'ONE'] }], ['of the second axis', 'bar', O, { x: 'closeDate', by: 'MONTH', y: 'stage', yOrder: 'MANUAL', yManual: ['MEETING', 'NEW'], groupMode: 'STACKED' }]]);
  for (const kind of ['bar', 'line']) await kase(`orders/second-${kind}`, `The orders of the second axis (${kind})`, [['none', kind, O, { x: 'closeDate', by: 'MONTH', y: 'stage', ...(kind === 'bar' ? { groupMode: 'STACKED' } : {}) }], ...ORDERS.map((yOrder) => [yOrder, kind, O, { x: 'closeDate', by: 'MONTH', y: 'stage', yOrder, ...(kind === 'bar' ? { groupMode: 'STACKED' } : {}) }]),
    ...ORDERS.map((order) => [`the first axis ${order}`, kind, O, { x: 'stage', order, y: 'closeDate', yBy: 'MONTH', yOrder: 'FIELD_ASC', ...(kind === 'bar' ? { groupMode: 'STACKED' } : {}) }])]);
};

PARTS.shapes = async () => {
  const two = { x: 'closeDate', by: 'MONTH', y: 'stage', of: 'amount', op: 'SUM' };
  await kase('shapes/two', 'Two axes: stacked, side by side, added up, lying', [['no mode', 'bar', O, two], ['stacked', 'bar', O, { ...two, groupMode: 'STACKED' }], ['side by side', 'bar', O, { ...two, groupMode: 'GROUPED' }], ['stacked and added up', 'bar', O, { ...two, groupMode: 'STACKED', isCumulative: true }], ['side by side and added up', 'bar', O, { ...two, groupMode: 'GROUPED', isCumulative: true }], ['lying', 'bar', O, { ...two, layout: 'HORIZONTAL' }],
    ['lines', 'line', O, two], ['lines, stacked', 'line', O, { ...two, isStacked: true }], ['lines, added up', 'line', O, { ...two, isCumulative: true }], ['without the empty ones', 'bar', O, { ...two, groupMode: 'STACKED', omitNullValues: true }], ['lines without the empty ones', 'line', O, { ...two, omitNullValues: true }]]);
  await kase('shapes/one', 'One axis: options that change the numbers', [['added up', 'bar', O, { x: 'stage', isCumulative: true }], ['lying', 'bar', O, { x: 'stage', layout: 'HORIZONTAL' }], ['a mode with one axis', 'bar', O, { x: 'stage', groupMode: 'STACKED' }], ['the empty value', 'bar', P, { x: 'fSelect' }], ['without it', 'bar', P, { x: 'fSelect', omitNullValues: true }], ['a pie with it', 'pie', P, { x: 'fSelect' }], ['a pie without it', 'pie', P, { x: 'fSelect', hideEmptyCategory: true }],
    ['the axis is the field that is added up', 'bar', P, { x: 'fNumber', of: 'fNumber', op: 'SUM' }], ['a range and a number format', 'bar', O, { x: 'stage', rangeMin: 10, rangeMax: 30, numberFormat: 'FULL' }], ['the options of the picture', 'bar', O, { x: 'stage', displayDataLabel: true, displayLegend: false, axisNameDisplay: 'BOTH', color: 'red', description: 'words' }], ['the same of a pie', 'pie', O, { x: 'stage', displayDataLabel: true, displayLegend: false, showCenterMetric: false, displayCategoryLabel: true }]]);
  await kase('shapes/lists', 'A field with many values on two axes', [['split', 'bar', 'pet', { x: 'traits', y: 'species', groupMode: 'STACKED' }], ['the other way round', 'bar', 'pet', { x: 'species', y: 'traits', groupMode: 'STACKED' }], ['not split', 'bar', 'pet', { x: 'traits', y: 'species', splitMultiValueFields: false, groupMode: 'STACKED' }], ['both of that kind', 'bar', P, { x: 'fMultiSelect', y: 'fArray', groupMode: 'STACKED' }], ['both, not split', 'bar', P, { x: 'fMultiSelect', y: 'fArray', splitMultiValueFields: false, groupMode: 'STACKED' }]]);
  await kase('shapes/limits', 'More groups than a chart shows', [...['bar', 'line', 'pie'].map((kind) => [`599 names (${kind})`, kind, 'company', { x: 'name' }]), ['the greatest first', 'bar', 'person', { x: 'jobTitle', order: 'VALUE_DESC' }], ['days of a long time', 'bar', 'pet', { x: 'birthday', by: 'DAY' }], ['months of a long time', 'line', 'pet', { x: 'birthday', by: 'MONTH' }],
    ['75 companies by 5 stages, side by side', 'bar', O, { x: 'company', y: 'stage', groupMode: 'GROUPED' }], ['the same, stacked', 'bar', O, { x: 'company', y: 'stage', groupMode: 'STACKED' }], ['5 stages by 75 companies, side by side', 'bar', O, { x: 'stage', y: 'company', groupMode: 'GROUPED' }], ['the same, stacked', 'bar', O, { x: 'stage', y: 'company', groupMode: 'STACKED' }], ['the same, lines', 'line', O, { x: 'stage', y: 'company' }], ['cities by policies, stacked', 'bar', 'company', { x: 'address.addressCity', y: 'workPolicy', groupMode: 'STACKED' }], ['cities by policies, lines', 'line', 'company', { x: 'address.addressCity', y: 'workPolicy' }], ['75 companies by 5 stages, no mode', 'bar', O, { x: 'company', y: 'stage' }], ['5 stages by 75 companies, no mode', 'bar', O, { x: 'stage', y: 'company' }], ['599 names by the order of the options, which a text has not', 'bar', 'company', { x: 'name', order: 'FIELD_POSITION_ASC' }]]);
};

PARTS.relations = async () => {
  await kase('relations/axis', 'A relation as an axis', [['the company', 'bar', O, { x: 'company' }], ['the owner', 'pie', O, { x: 'owner' }], ['the contact', 'bar', O, { x: 'pointOfContact' }], ['the assignee', 'bar', 'task', { x: 'assignee' }], ['the assignee by state', 'bar', 'task', { x: 'assignee', y: 'status', groupMode: 'STACKED' }], ['state by assignee', 'line', 'task', { x: 'status', y: 'assignee' }], ['one of several kinds', 'bar', 'pet', { x: 'polymorphicOwnerRocket' }],
    ['its name', 'bar', O, { x: 'company.name' }], ['its city', 'bar', O, { x: 'company.address.addressCity' }], ['the first name of the owner', 'bar', O, { x: 'owner.name.firstName' }], ['a time of it', 'bar', O, { x: 'company.createdAt', by: 'DAY' }], ['a choice of it', 'bar', O, { x: 'company.workPolicy' }], ['its amount', 'bar', O, { x: 'company.employees' }], ['the actor', 'pie', O, { x: 'createdBy.source' }], ['the name of the actor', 'pie', O, { x: 'createdBy.name' }]]);
};

const chartFilter = (objectName, filters, groups = []) => ({ recordFilters: filters.map(([name, operand, value, more = {}]) => { const [f, sub] = name.split('.'); const m = field(objectName, f); return { id: uuid(), fieldMetadataId: m.id, operand, value, type: m.type, label: m.label, ...(sub ? { subFieldName: sub } : {}), ...more }; }), recordFilterGroups: groups });
PARTS.filters = async () => {
  const root = uuid(); const inner = uuid(); const day = { x: 'stage' };
  await kase('filters/widget', 'The filter of the widget', [
    ['one of', 'bar', O, { ...day, filter: chartFilter(O, [['stage', 'IS', '["NEW","MEETING"]']]) }, { filter: { stage: { in: ['NEW', 'MEETING'] } } }],
    ['none of', 'bar', O, { ...day, filter: chartFilter(O, [['stage', 'IS_NOT', '["NEW"]']]) }, { filter: { not: { stage: { in: ['NEW'] } } } }],
    ['a text', 'bar', O, { ...day, filter: chartFilter(O, [['name', 'CONTAINS', 'a']]) }, { filter: { name: { ilike: '%a%' } } }],
    ['an amount', 'bar', O, { ...day, filter: chartFilter(O, [['amount.amountMicros', 'GREATER_THAN_OR_EQUAL', '500000']]) }, { filter: { amount: { amountMicros: { gte: 500000000000 } } } }],
    ['a day in the zone of the chart', 'bar', O, { ...day, timezone: 'Pacific/Kiritimati', filter: chartFilter(O, [['closeDate', 'IS', '2026-12-22']]) }, { filter: { and: [{ closeDate: { gte: '2026-12-21T10:00:00Z' } }, { closeDate: { lt: '2026-12-22T10:00:00Z' } }] } }],
    ['the same without a zone', 'bar', O, { ...day, filter: chartFilter(O, [['closeDate', 'IS', '2026-12-22']]) }, { filter: { and: [{ closeDate: { gte: '2026-12-22T00:00:00Z' } }, { closeDate: { lt: '2026-12-23T00:00:00Z' } }] } }], ['a time given as a day', 'bar', O, { ...day, filter: chartFilter(O, [['closeDate', 'IS_BEFORE', '2026-12-22']]) }],
    ['empty', 'bar', P, { x: 'fRating', filter: chartFilter(P, [['fSelect', 'IS_EMPTY', '']]) }, { filter: { fSelect: { is: 'NULL' } } }],
    ['two, both', 'bar', O, { ...day, filter: chartFilter(O, [['stage', 'IS', '["NEW","MEETING"]'], ['name', 'CONTAINS', 'a']]) }, { filter: { and: [{ stage: { in: ['NEW', 'MEETING'] } }, { name: { ilike: '%a%' } }] } }],
    ['two, one of them', 'bar', O, { ...day, filter: chartFilter(O, [['stage', 'IS', '["NEW"]', { recordFilterGroupId: root }], ['name', 'CONTAINS', 'e', { recordFilterGroupId: root }]], [{ id: root, logicalOperator: 'OR' }]) }, { filter: { or: [{ stage: { in: ['NEW'] } }, { name: { ilike: '%e%' } }] } }],
    ['a group in a group', 'bar', O, { ...day, filter: chartFilter(O, [['stage', 'IS', '["NEW"]', { recordFilterGroupId: root }], ['name', 'CONTAINS', 'e', { recordFilterGroupId: inner }], ['name', 'CONTAINS', 'o', { recordFilterGroupId: inner }]], [{ id: root, logicalOperator: 'OR' }, { id: inner, parentRecordFilterGroupId: root, logicalOperator: 'AND' }]) }, { filter: { or: [{ stage: { in: ['NEW'] } }, { and: [{ name: { ilike: '%e%' } }, { name: { ilike: '%o%' } }] }] } }],
    ['the owner is me', 'bar', O, { ...day, filter: chartFilter(O, [['owner', 'IS', '{"isCurrentWorkspaceMemberSelected":true,"selectedRecordIds":[]}']]) }, { filter: { id: { is: 'NULL' } } }],
    ['nothing in it', 'bar', O, { ...day, filter: {} }], ['nothing that fits', 'bar', O, { ...day, filter: chartFilter(O, [['name', 'CONTAINS', 'zzzz']]) }, { filter: { name: { ilike: '%zzzz%' } } }], ['nothing that fits, by day', 'line', O, { x: 'closeDate', by: 'DAY', filter: chartFilter(O, [['name', 'CONTAINS', 'zzzz']]) }, { filter: { name: { ilike: '%zzzz%' } } }]]);
  const el = field(P, 'fRelation').target && (await records('{ companies(first: 1) { edges { node { id } } } }')).companies.edges[0].node.id; const ids = JSON.stringify({ isCurrentWorkspaceMemberSelected: false, selectedRecordIds: [el] });
  const TWO = { IS: '1', IS_NOT: '1', GREATER_THAN_OR_EQUAL: '1', LESS_THAN_OR_EQUAL: '1' }; const words = (value) => ({ CONTAINS: value, DOES_NOT_CONTAIN: value }); const lists = (value) => ({ IS: value, IS_NOT: value });
  const DAY_VALUES = { IS: '2024-05-01', IS_RELATIVE: 'PAST_3_YEAR', IS_IN_PAST: '', IS_IN_FUTURE: '', IS_TODAY: '', IS_BEFORE: '2024-05-01', IS_AFTER: '2024-05-01', IS_BETWEEN: '{"start":"2024-01-01","end":"2024-12-31"}' };
  const values = { fText: { ...words('el'), ...lists('hello') }, fNumber: TWO, fRating: { ...TWO, IS: '3', IS_NOT: '3', GREATER_THAN_OR_EQUAL: '3', LESS_THAN_OR_EQUAL: '3' }, fBoolean: { IS: 'true' }, fSelect: lists('["TWO"]'), fMultiSelect: words('["ONE"]'), fArray: words('a'), fUuid: lists(`["${uuid()}"]`), fRawJson: words('a'), fFiles: words('a'), fCurrency: { GREATER_THAN_OR_EQUAL: '1', LESS_THAN_OR_EQUAL: '1' }, 'fCurrency.currencyCode': lists('["EUR","USD"]'), fEmails: words('a'), fPhones: words('1'), fLinks: words('a'), fAddress: words('a'), 'fAddress.addressCity': words('a'), fFullName: words('a'), 'fFullName.lastName': words('a'), fActor: words('a'), 'fActor.source': lists('["API"]'), fRelation: lists(ids), fDate: DAY_VALUES, fDateTime: { ...DAY_VALUES, IS_BEFORE: '2026-12-22T00:00:00Z', IS_AFTER: '2024-05-01T00:00:00Z' } };
  for (const [name, by] of Object.entries(values)) await kase(`filters/operands-${name}`, `Every operand of the page for ${name}; the filter of the group-by request is what the shared function makes of it`, Object.entries({ ...by, ...(name === 'fBoolean' ? {} : { IS_EMPTY: '', IS_NOT_EMPTY: '' }) }).map(([operand, value]) => [operand, 'pie', P, { x: 'fSelect', filter: chartFilter(P, [[name, operand, value]]) }]));
  await kase('filters/zones', 'Relative days, by the zone of the chart and its first day', ['UTC', 'Pacific/Kiritimati', 'America/Los_Angeles'].flatMap((timezone) => [['IS_RELATIVE', 'THIS_1_WEEK'], ['IS_RELATIVE', 'THIS_1_WEEK;;Asia/Tokyo;;SUNDAY'], ['IS_RELATIVE', 'NEXT_10_DAY'], ['IS_RELATIVE', 'PAST_1_MONTH'], ['IS_TODAY', ''], ['IS_BETWEEN', '{"start":"2026-12-01","end":"2026-12-22"}']].map(([operand, value]) => [`${operand} ${value} in ${timezone}`, 'bar', O, { x: 'closeDate', by: 'DAY', timezone, firstDayOfTheWeek: 0, filter: chartFilter(O, [['closeDate', operand, value]]) }])));
  await kase('filters/me', 'A filter on "me", by who asks', ['admin', 'member', 'demo', 'key'].map((caller) => [caller, 'bar', 'task', { x: 'status', filter: chartFilter('task', [['assignee', 'IS', '{"isCurrentWorkspaceMemberSelected":true,"selectedRecordIds":[]}']]) }, { caller }]));
  const plain = (more) => ({ raw: configuration('bar', O, { x: 'stage', ...more }) });
  await kase('filters/odd', 'Filters that do not fit', [['an operand that does not exist', 'bar', O, null, plain({ filter: chartFilter(O, [['stage', 'LIKES', '["NEW"]']]) })], ['an option that does not exist', 'bar', O, null, plain({ filter: chartFilter(O, [['stage', 'IS', '["NOWHERE"]']]) })], ['a value that is no list', 'bar', O, null, plain({ filter: chartFilter(O, [['stage', 'IS', 'NEW']]) })], ['an empty value', 'bar', O, null, plain({ filter: chartFilter(O, [['stage', 'IS', '']]) })],
    ['a field that does not exist', 'bar', O, null, plain({ filter: { recordFilters: [{ id: uuid(), fieldMetadataId: uuid(), operand: 'IS', value: '["NEW"]' }] } })], ['a field of another object', 'bar', O, null, plain({ filter: chartFilter('pet', [['species', 'IS', '["CAT"]']]) })], ['an old operand', 'bar', O, null, plain({ filter: chartFilter(O, [['stage', 'is', '["NEW"]']]) })], ['a list for a filter', 'bar', O, null, plain({ filter: [] })], ['a text for a filter', 'bar', O, null, plain({ filter: 'stage' })], ['null', 'bar', O, null, plain({ filter: null })]]);
  await kase('filters/page', 'Values of the filters of a dashboard, with the flag off', [['a value without a widget', 'bar', O, { x: 'stage' }, { input: { pageFilterValues: [{ pageLayoutFilterId: uuid(), operand: 'IS', value: '["NEW"]' }] } }], ['a widget that does not exist', 'pie', O, { x: 'stage' }, { input: { widgetId: uuid(), pageFilterValues: [{ pageLayoutFilterId: uuid(), operand: 'IS', value: '["NEW"]' }] } }], ['a widget and no value', 'bar', O, { x: 'stage' }, { input: { widgetId: uuid() } }]]);
};

/** Configurations of a chart over `eckProbe` that do not fit, for the chart itself (`refusals`) and for "Save" (`saved`). The number widget has no axis. */
const unfit = (kind) => {
  const number = kind === 'aggregate'; const [axis, order, granularity] = kind === 'pie' ? ['groupByFieldMetadataId', 'orderBy', 'dateGranularity'] : ['primaryAxisGroupByFieldMetadataId', 'primaryAxisOrderBy', 'primaryAxisDateGranularity'];
  const good = (short = {}) => (number ? { configurationType: 'AGGREGATE_CHART', aggregateFieldMetadataId: field(P, short.of ?? 'id').id, aggregateOperation: short.op ?? 'COUNT', ...(short.filter ? { filter: short.filter } : {}) } : configuration(kind, P, { x: 'fSelect', ...short }));
  const nowhere = { recordFilters: [{ id: uuid(), fieldMetadataId: uuid(), operand: 'IS', value: '["ONE"]', type: 'SELECT', label: 'Gone' }], recordFilterGroups: [] };
  return [['nothing wrong', good()], ['an aggregate that does not exist', { ...good(), aggregateOperation: 'MEDIAN' }], ['the sum of a text', good({ of: 'fText', op: 'SUM' })], ['the sum of a relation', good({ of: 'fRelation', op: 'SUM' })], ['an aggregate field that does not exist', { ...good(), aggregateFieldMetadataId: uuid() }], ['no aggregate', { ...good(), aggregateOperation: null }],
    ...(number ? [] : [...['fRawJson', 'fFiles', 'attachments', 'fCurrency', 'fRelation', 'id', 'position', 'deletedAt'].map((x) => [`the axis ${x}`, good({ x })]), ['an axis that does not exist', { ...good(), [axis]: uuid() }], ['an axis of another object', { ...good(), [axis]: field('pet', 'species').id }], ['no axis', { ...good(), [axis]: null }], ['a part of a field that has none', good({ x: 'fText.nothing' })], ['a part that does not exist', good({ x: 'fCurrency.nothing' })],
      ['an order that does not exist', { ...good(), [order]: 'SIDEWAYS' }], ['a granularity that does not exist', { ...good({ x: 'fDate' }), [granularity]: 'HOUR' }], ['a day of a text', { ...good({ x: 'fText' }), [granularity]: 'DAY' }]]),
    ['a zone that does not exist', { ...good(number ? {} : { x: 'fDate' }), timezone: 'Mars/Phobos' }], ['a filter over a field that does not exist', { ...good(), filter: nowhere }], ['a filter over a field of another object', good({ filter: chartFilter('pet', [['species', 'IS', '["CAT"]']]) })], ['a filter with an operand that does not exist', good({ filter: chartFilter(P, [['fSelect', 'LIKES', '["ONE"]']]) })],
    ['a filter with a value that is no list', good({ filter: chartFilter(P, [['fSelect', 'IS', 'ONE']]) })], ['a filter that is a text', { ...good(), filter: 'fSelect' }]];
};

PARTS.refusals = async () => {
  const good = (kind = 'bar', more = {}) => configuration(kind, O, { x: 'stage', ...more }); const without = (k, kind = 'bar') => { const c = good(kind); delete c[k]; return c; };
  await kase('refusals/configuration', 'Configurations that do not fit', [['of a pie for the bars', 'bar', O, null, { raw: good('pie') }], ['of bars for the pie', 'pie', O, null, { raw: good('bar') }], ['of bars for the lines', 'line', O, null, { raw: good('bar') }], ['none', 'bar', O, null, { raw: {} }], ['null', 'bar', O, null, { raw: null }], ['a text', 'bar', O, null, { raw: 'bars' }], ['without a type', 'bar', O, null, { raw: without('configurationType') }],
    ['without an axis', 'bar', O, null, { raw: without('primaryAxisGroupByFieldMetadataId') }], ['without an aggregate field', 'bar', O, null, { raw: without('aggregateFieldMetadataId') }], ['without an aggregate', 'bar', O, null, { raw: without('aggregateOperation') }], ['without a layout', 'bar', O, null, { raw: without('layout') }], ['an unknown key and __typename', 'bar', O, null, { raw: { ...good(), nothing: 1, __typename: 'BarChartConfiguration' } }], ['null for every option', 'bar', O, null, { raw: { ...good(), primaryAxisOrderBy: null, secondaryAxisGroupByFieldMetadataId: null, omitNullValues: null, groupMode: null, isCumulative: null, timezone: null, firstDayOfTheWeek: null, filter: null, primaryAxisDateGranularity: null, splitMultiValueFields: null, primaryAxisManualSortOrder: null, rangeMin: null, numberFormat: null } }],
    ['an unknown aggregate', 'bar', O, null, { raw: { ...good(), aggregateOperation: 'MEDIAN' } }], ['an unknown order', 'bar', O, null, { raw: { ...good(), primaryAxisOrderBy: 'SIDEWAYS' } }], ['an unknown granularity', 'bar', O, null, { raw: { ...good(), primaryAxisDateGranularity: 'HOUR' } }], ['an unknown mode', 'bar', O, null, { raw: { ...good(), groupMode: 'PILED' } }], ['an unknown zone', 'bar', O, null, { raw: { ...good(), timezone: 'Mars/Phobos' } }], ['an old name of a zone', 'bar', O, null, { raw: { ...configuration('bar', O, { x: 'closeDate', by: 'DAY' }), timezone: 'Asia/Calcutta' } }], ['a first day of 9', 'bar', O, null, { raw: { ...good(), firstDayOfTheWeek: 9 } }], ['a first day of 3', 'bar', O, null, { raw: { ...configuration('bar', O, { x: 'closeDate', by: 'WEEK' }), firstDayOfTheWeek: 3 } }],
    ['a field that does not exist', 'bar', O, null, { raw: { ...good(), primaryAxisGroupByFieldMetadataId: uuid() } }], ['an aggregate field that does not exist', 'bar', O, null, { raw: { ...good(), aggregateFieldMetadataId: uuid() } }], ['a second field that does not exist', 'line', O, null, { raw: { ...good('line'), secondaryAxisGroupByFieldMetadataId: uuid() } }], ['the axis of another object', 'bar', O, null, { raw: { ...good(), primaryAxisGroupByFieldMetadataId: field('pet', 'species').id } }], ['the aggregate of another object', 'bar', O, null, { raw: { ...good(), aggregateFieldMetadataId: field('pet', 'age').id, aggregateOperation: 'SUM' } }], ['the id of another object, counted', 'bar', O, null, { raw: { ...good(), aggregateFieldMetadataId: field('pet', 'id').id } }],
    ['an object that does not exist', 'bar', uuid(), null, { raw: good() }], ['no uuid for the object', 'bar', 'opportunity', null, { raw: good(), input: { objectMetadataId: 'opportunity' } }], ['the same axis twice', 'bar', O, null, { raw: { ...good(), secondaryAxisGroupByFieldMetadataId: field(O, 'stage').id, groupMode: 'STACKED' } }], ['the same time twice', 'bar', O, null, { raw: configuration('bar', O, { x: 'closeDate', by: 'MONTH', y: 'closeDate', yBy: 'DAY_OF_THE_WEEK', groupMode: 'STACKED' }) }]]);
  for (const kind of ['bar', 'line', 'pie']) await kase(`refusals/${kind}`, `What does not fit, the same for each kind (${kind})`, unfit(kind).map(([what, c]) => [what, kind, P, null, { raw: c }]));
};

PARTS.callers = async () => {
  const all = ['admin', 'member', 'guest', 'demo', 'impersonate', 'key'];
  await kase('callers/readable', 'A chart everybody may see', [...all.map((caller) => [`the stages, ${caller}`, 'bar', O, { x: 'stage' }, { caller }]), ['the stages, nobody', 'bar', O, null, { caller: null, raw: configuration('bar', O, { x: 'stage' }) }]]);
  await kase('callers/object', 'An object the caller may not read (rocket for the demo user, workflowRun for a Member)', [...['demo', 'member', 'key'].flatMap((caller) => [['bar', 'name'], ['pie', 'createdBy.source'], ['line', 'createdAt']].map(([kind, x]) => [`rockets, ${kind}, ${caller}`, kind, 'rocket', null, { caller, raw: configuration(kind, 'rocket', { x }) }])),
    ...['member', 'admin'].map((caller) => [`runs of workflows, ${caller}`, 'bar', 'workflowRun', null, { caller, raw: configuration('bar', 'workflowRun', { x: 'status' }) }]), ['pets by the rocket that owns them, demo', 'bar', 'pet', null, { caller: 'demo', raw: configuration('bar', 'pet', { x: 'polymorphicOwnerRocket' }) }], ['pets by the rocket that owns them, admin', 'bar', 'pet', null, { caller: 'admin', raw: configuration('bar', 'pet', { x: 'polymorphicOwnerRocket' }) }],
    ['pets by the name of the rocket, demo', 'bar', 'pet', null, { caller: 'demo', raw: configuration('bar', 'pet', { x: 'polymorphicOwnerRocket.name' }) }]]);
  const link = { x: 'linkedinLink.primaryLinkUrl' };
  await kase('callers/field', 'A field the caller may not read (company.linkedinLink for the demo user)', [['the axis', { ...link }], ['the second axis', { x: 'workPolicy', y: 'linkedinLink.primaryLinkUrl', groupMode: 'STACKED' }], ['the aggregate', { x: 'workPolicy', of: 'linkedinLink', op: 'COUNT_NOT_EMPTY' }], ['a filter on it', { x: 'workPolicy', filter: chartFilter('company', [['linkedinLink', 'IS_NOT_EMPTY', '']]) }], ['none of it', { x: 'workPolicy' }]].flatMap(([what, short]) => ['demo', 'admin'].map((caller) => [`${what}, ${caller}`, 'bar', 'company', null, { caller, raw: configuration('bar', 'company', short) }])));
  await kase('callers/through', 'The unreadable field of a related record', [['deals by the page of their company, demo', 'bar', O, null, { caller: 'demo', raw: configuration('bar', O, { x: 'company.linkedinLink.primaryLinkUrl' }) }], ['deals by their company, demo', 'bar', O, null, { caller: 'demo', raw: configuration('bar', O, { x: 'company' }) }]]);
};

/** Changes the settings of a member's profile and says what they were. */
const settings = async (caller, update) => {
  const { currentUser } = await ask(await as(caller), `query Me { currentUser { workspaceMember { id ${Object.keys(update).join(' ')} } } }`, {}, META); const { id, ...was } = currentUser.workspaceMember; delete was.__typename;
  await ask(await as(caller), 'mutation UpdateWorkspaceMemberSettings($input: UpdateWorkspaceMemberSettingsInput!) { updateWorkspaceMemberSettings(input: $input) }', { input: { workspaceMemberId: id, update } }, META); return was;
};
PARTS.language = async () => {
  const list = (caller, tag, more = {}) => [['stages, the amount', 'bar', O, { x: 'stage', of: 'amount', op: 'SUM' }], ['months', 'line', O, { x: 'closeDate', by: 'MONTH' }], ['weekdays', 'bar', O, { x: 'closeDate', by: 'DAY_OF_THE_WEEK' }], ['an unset value and a yes or no', 'bar', P, { x: 'fBoolean' }], ['days', 'pie', O, { x: 'closeDate', by: 'DAY' }], ['lying, on average', 'bar', O, { x: 'stage', of: 'amount', op: 'AVG', layout: 'HORIZONTAL' }]].map(([what, kind, o, short]) => [`${what}, ${tag}`, kind, o, null, { caller, raw: configuration(kind, o, short), ...more }]);
  let was = await settings('member', { locale: 'de-DE' });
  try { await kase('language/member', 'A Member whose language is German, and one whose language is English', [...list('member', 'German'), ...list('admin', 'English')]); } finally { await settings('member', was); }
  await kase('language/key', 'The key with the header x-locale', [...list('key', 'de-DE', { locale: 'de-DE' }), ...list('key', 'no header')]);
  was = await settings('member', { timeZone: 'Pacific/Kiritimati', calendarStartDay: 6, dateFormat: 'DAY_FIRST', numberFormat: 'DOTS_AND_COMMA' }); const change = `the profile was ${JSON.stringify(was)}`;
  try { await kase('language/settings', 'A Member whose profile has another time zone, first day of the week, date and number format; the chart names no zone', [['days', 'bar', O, { x: 'closeDate', by: 'DAY' }], ['weeks', 'line', O, { x: 'closeDate', by: 'WEEK' }], ['amounts', 'bar', O, { x: 'amount.amountMicros' }], ['today', 'bar', O, { x: 'closeDate', by: 'DAY', filter: chartFilter(O, [['closeDate', 'IS_TODAY', '']]) }]].map(([what, kind, o, short]) => [what, kind, o, short, { caller: 'member' }]), { note: change }); } finally { await settings('member', was); }
};

PARTS.stored = async () => {
  const find = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'layout-writes', 'documents.json'), 'utf8')).FindOnePageLayout.query; const d = { getPageLayouts: [] };
  for (const { id } of (await ask(await as('admin'), 'query L { getPageLayouts(pageLayoutType: DASHBOARD) { id } }', {}, META)).getPageLayouts) d.getPageLayouts.push((await ask(await as('admin'), find, { id }, META)).getPageLayout);
  const charts = []; const names = Object.fromEntries(Object.entries(world.objects).map(([n, o]) => [o.id, n]));
  for (const l of d.getPageLayouts) for (const t of l.tabs) for (const w of t.widgets) {
    const kind = KIND[w.configuration?.configurationType]; if (!kind) continue;
    const c = Object.fromEntries(Object.entries(w.configuration).filter(([k]) => !STYLE[kind].includes(k))); charts.push([`${l.name}: ${w.title}`, kind, names[w.objectMetadataId], null, { stored: c, input: { widgetId: w.id } }]);
  }
  const steps = []; for (const [what, kind, o, , { stored, input }] of charts) steps.push([what, kind, o, { stored }, { input }]);
  await kase('stored/seed', 'The charts of the three dashboards of the seed, asked as the page asks them', steps);
};

PARTS.numbers = async () => {
  const steps = []; const read = async (what, caller, objectName, fields, filter) => { const document = `query Aggregate${cap(plural[objectName])}($filter: ${cap(objectName)}FilterInput) { ${plural[objectName]}(filter: $filter) { ${fields} } }`; const r = await send(caller, document, { filter }); steps.push({ step: what, as: caller, request: { route: '/graphql', document, variables: { filter } }, status: r.status, response: r.json }); };
  const all = (objectName, name, ops) => ops.map((op) => aggregateKey(op, field(objectName, name))).join(' ');
  await read('the amount of the deals', 'admin', O, all(O, 'amount', [...AGGREGATES, 'MIN', 'MAX', 'AVG', 'SUM'])); await read('a number', 'admin', P, all(P, 'fNumber', [...AGGREGATES, 'MIN', 'MAX', 'AVG', 'SUM'])); await read('a yes or no', 'admin', P, all(P, 'fBoolean', [...AGGREGATES, 'COUNT_TRUE', 'COUNT_FALSE']));
  await read('a time', 'admin', O, all(O, 'closeDate', ['MIN', 'MAX'])); await read('with a filter', 'admin', O, 'totalCount sumAmountAmountMicros', { stage: { in: ['NEW'] } }); await read('none that fits', 'admin', O, 'totalCount sumAmountAmountMicros avgAmountAmountMicros minCloseDate percentageEmptyAmount', { name: { eq: 'zzzz' } });
  await read('a ratio, the part', 'admin', O, 'totalCount', { and: [{}, { stage: { eq: 'NEW' } }] }); await read('a ratio, the whole', 'admin', O, 'totalCount', {}); await read('a ratio of a list', 'admin', 'pet', 'totalCount', { and: [{}, { traits: { containsAny: ['CURIOUS'] } }] }); await read('an object that may not be read', 'demo', 'rocket', 'totalCount');
  writeJson('widget', { case: 'numbers/widget', title: 'What the widget with one number asks: the list of the records, for its aggregates alone', at: new Date().toISOString(), steps }); console.log(`  numbers/widget: ${steps.map((s) => (s.response.errors ? `!${s.response.errors[0].extensions?.code}` : 'read')).join(' ')}`);
};

/** What the seed does not hold: names that are equal or missing, numbers that read alike, an empty object, periods far apart. */
PARTS.own = async () => {
  const [THING, OWNER] = ['eckCdThing', 'eckCdOwner'];
  const gone = async () => { for (const n of [THING, OWNER]) { const o = world.objects[n]; if (o) await metadata('mutation D($id: UUID!) { deleteOneObject(input: { id: $id }) { id } }', { id: o.id }); delete world.objects[n]; } };
  await gone();
  try {
    const make = async (n, label) => (await metadata('mutation C($input: CreateOneObjectInput!) { createOneObject(input: $input) { id } }', { input: { object: { nameSingular: n, namePlural: `${n}s`, labelSingular: label, labelPlural: `${label}s`, icon: 'IconListNumbers', color: 'gray', isLabelSyncedWithName: false } } })).createOneObject.id;
    const owner = await make(OWNER, 'Eck cd owner'); const thing = await make(THING, 'Eck cd thing');
    const add = async (name, label, type, more = {}) => metadata('mutation F($input: CreateOneFieldMetadataInput!) { createOneField(input: $input) { id } }', { input: { field: { objectMetadataId: thing, name, label, type, icon: 'IconAbc', isLabelSyncedWithName: false, ...more } } });
    const options = (list) => list.map(([value, label, position]) => ({ value, label, position, color: 'green' }));
    await add('kind', 'Kind', 'SELECT', { options: options([['ZEBRA', 'Zebra', 0], ['APPLE', 'Pear', 1], ['MANGO', 'Mango', 2], ['UNUSED', 'Never used', 3]]) }); await add('tags', 'Tags', 'MULTI_SELECT', { options: options([['ONE', 'First', 0], ['TWO', 'Second', 1], ['THREE', 'Third', 2]]) });
    await add('size', 'Size', 'NUMBER'); await add('price', 'Price', 'CURRENCY'); await add('onDay', 'On day', 'DATE'); await add('atTime', 'At time', 'DATE_TIME'); await add('words', 'Words', 'TEXT'); await add('yes', 'Yes or no', 'BOOLEAN');
    await add('owner', 'Owner', 'RELATION', { relationCreationPayload: { type: 'MANY_TO_ONE', targetObjectMetadataId: owner, targetFieldLabel: 'Things', targetFieldIcon: 'IconAbc' } });
    await load();
    await kase('own/nothing', 'An object without a record', [['a choice', 'bar', THING, { x: 'kind' }], ['a day', 'line', THING, { x: 'onDay', by: 'DAY' }], ['a pie', 'pie', THING, { x: 'kind' }], ['two axes', 'bar', THING, { x: 'kind', y: 'yes', groupMode: 'STACKED' }], ['a sum', 'bar', THING, { x: 'kind', of: 'size', op: 'SUM' }]]);
    const id = (n) => `00000000-0000-4000-8000-0000000000${String(n).padStart(2, '0')}`;
    const owners = ['Same', 'Same', 'Same (1)', 'Unknown', 'Not Set', '', '   ', 'Gone', 'Ada'].map((name, i) => ({ id: id(i + 1), name }));
    await records('mutation O($data: [EckCdOwnerCreateInput!]!) { createEckCdOwners(data: $data) { id } }', { data: owners });
    const price = (n, currencyCode = 'EUR') => ({ amountMicros: String(Math.round(n * 1e6)), currencyCode });
    const things = [
      { name: 'a', kind: 'ZEBRA', tags: ['ONE', 'TWO'], size: 1000, price: price(1234.56), onDay: '2024-12-30', atTime: '2026-03-29T00:30:00Z', words: 'Not Set', yes: true, ownerId: id(1) },
      { name: 'b', kind: 'ZEBRA', tags: ['TWO'], size: 1001, price: price(0.004), onDay: '2025-01-02', atTime: '2026-03-29T01:30:00Z', words: 'apple', yes: false, ownerId: id(2) },
      { name: 'c', kind: 'APPLE', tags: [], size: 999.96, price: price(-5), onDay: '2025-01-06', atTime: '2026-10-25T00:30:00Z', words: 'Apple', yes: null, ownerId: id(3) },
      { name: 'd', kind: 'APPLE', tags: ['THREE', 'ONE'], size: -1500, price: price(2500000, 'USD'), onDay: '2025-03-01', atTime: '2026-10-25T01:30:00Z', words: '\u00c4pfel', yes: true, ownerId: id(4) },
      { name: 'e', kind: null, tags: null, size: 1500000, price: null, onDay: null, atTime: null, words: '', yes: null, ownerId: id(5) },
      { name: 'f', kind: 'MANGO', tags: ['ONE'], size: 0, price: price(0), onDay: '2025-12-31', atTime: '2026-12-31T23:30:00Z', words: 'zebra', yes: false, ownerId: id(6) },
      { name: 'g', kind: 'MANGO', tags: ['ONE'], size: 2.55, price: price(1000000000), onDay: '2025-12-31', atTime: '2027-01-01T00:30:00Z', words: '10', yes: false, ownerId: id(7) },
      { name: 'h', kind: 'ZEBRA', tags: ['TWO'], size: 999999, price: price(12), onDay: '2025-06-15', atTime: '2026-06-15T12:00:00Z', words: '9', yes: true, ownerId: id(8) },
      { name: 'i', kind: 'ZEBRA', tags: ['TWO'], size: 1.05, price: price(12.5), onDay: '2025-06-16', atTime: '2026-06-15T22:30:00Z', words: '1e3', yes: true, ownerId: id(9) },
      { name: 'j', kind: 'APPLE', tags: ['THREE'], size: 77, price: price(1), onDay: '2025-06-17', atTime: '2026-06-16T12:00:00Z', words: 'deleted', yes: true, ownerId: null },
      { name: 'k', kind: 'MANGO', tags: null, size: null, price: null, onDay: null, atTime: null, words: null, yes: null, ownerId: null }];
    await records('mutation T($data: [EckCdThingCreateInput!]!) { createEckCdThings(data: $data) { id } }', { data: things });
    await records('mutation G($id: UUID!) { deleteEckCdOwner(id: $id) { id } }', { id: id(8) }); const { eckCdThings } = await records('{ eckCdThings(filter: { name: { eq: "j" } }) { edges { node { id } } } }', {}); await records('mutation G($id: UUID!) { deleteEckCdThing(id: $id) { id } }', { id: eckCdThings.edges[0].node.id });
    const orphan = (await records('{ eckCdThings(filter: { name: { eq: "h" } }) { edges { node { ownerId owner { id } } } } }', {})).eckCdThings.edges[0].node;
    const T = THING; const st = { groupMode: 'STACKED' };
    await kase('own/names', 'A relation whose records are called the same, or have no name, or are gone', [['by owner', 'bar', T, { x: 'owner' }], ['a pie', 'pie', T, { x: 'owner' }], ['lines', 'line', T, { x: 'owner' }], ['with a choice', 'bar', T, { x: 'owner', y: 'kind', ...st }], ['a choice by owner', 'line', T, { x: 'kind', y: 'owner' }], ['the last first', 'bar', T, { x: 'owner', order: 'FIELD_DESC' }], ['the greatest first', 'bar', T, { x: 'owner', of: 'size', op: 'SUM', order: 'VALUE_DESC' }], ['by its name', 'bar', T, { x: 'owner.name' }], ['by its name, with a choice', 'bar', T, { x: 'owner.name', y: 'kind', ...st }], ['without the empty ones', 'bar', T, { x: 'owner', omitNullValues: true }]], { note: `Owners: Same, Same, "Same (1)", Unknown, "Not Set", an empty name, blanks, Gone (deleted), Ada; one thing has none. A deleted thing counts nowhere. The thing whose owner was deleted reads as ${JSON.stringify(orphan)}.` });
    await kase('own/numbers', 'Numbers and amounts as an axis: what reads alike', [['a number', 'bar', T, { x: 'size' }], ['a pie of it', 'pie', T, { x: 'size' }], ['with a choice', 'bar', T, { x: 'size', y: 'kind', ...st }], ['with a choice, summed up', 'line', T, { x: 'size', y: 'kind', of: 'size', op: 'SUM' }], ['an amount', 'bar', T, { x: 'price.amountMicros' }], ['its currency', 'bar', T, { x: 'price.currencyCode' }], ['an amount with its currency', 'bar', T, { x: 'price.amountMicros', y: 'price.currencyCode', ...st }], ['the number by itself', 'bar', T, { x: 'size', of: 'size', op: 'AVG' }], ['downwards', 'bar', T, { x: 'size', order: 'FIELD_DESC' }]]);
    await kase('own/words', 'Texts as an axis: order and collisions', [['upwards', 'bar', T, { x: 'words' }], ['downwards', 'bar', T, { x: 'words', order: 'FIELD_DESC' }], ['two axes', 'bar', T, { x: 'words', y: 'kind', ...st }], ['the other way round', 'bar', T, { x: 'kind', y: 'words', yOrder: 'FIELD_ASC', ...st }], ['lines', 'line', T, { x: 'kind', y: 'words', yOrder: 'FIELD_DESC' }], ['a pie', 'pie', T, { x: 'words' }]]);
    await kase('own/choices', 'Choices: options nobody uses, the order of the options, many at once', [['a choice', 'bar', T, { x: 'kind' }], ['by the order of the options', 'bar', T, { x: 'kind', order: 'FIELD_POSITION_ASC' }], ['and back', 'bar', T, { x: 'kind', order: 'FIELD_POSITION_DESC' }], ['without the empty ones', 'bar', T, { x: 'kind', omitNullValues: true }], ['a pie', 'pie', T, { x: 'kind' }], ['tags', 'bar', T, { x: 'tags' }], ['tags together', 'bar', T, { x: 'tags', splitMultiValueFields: false }], ['tags by kind', 'bar', T, { x: 'tags', y: 'kind', ...st }], ['kind by tags', 'line', T, { x: 'kind', y: 'tags' }], ['kind by yes or no', 'bar', T, { x: 'kind', y: 'yes', ...st }], ['the sum of the tags', 'pie', T, { x: 'tags', of: 'size', op: 'SUM' }], ['an average with none', 'bar', T, { x: 'kind', of: 'price', op: 'AVG' }], ['the least amount', 'bar', T, { x: 'kind', of: 'price', op: 'MIN' }], ['a sum that is nothing, left out', 'bar', T, { x: 'kind', of: 'yes', op: 'COUNT_TRUE', omitNullValues: true }]]);
    await kase('own/days', 'Days far apart, weeks over the new year, the hour that comes twice', [...['DAY', 'WEEK', 'MONTH', 'QUARTER', 'YEAR'].map((by) => [`a year, ${by}`, 'bar', T, { x: 'onDay', by }]), ['weeks from Sunday', 'bar', T, { x: 'onDay', by: 'WEEK', firstDayOfTheWeek: 0 }], ['weeks from Saturday', 'bar', T, { x: 'onDay', by: 'WEEK', firstDayOfTheWeek: 6 }], ['weeks as the system has them', 'bar', T, { x: 'onDay', by: 'WEEK', firstDayOfTheWeek: 7 }], ['days, the last first', 'bar', T, { x: 'onDay', by: 'DAY', order: 'FIELD_DESC' }], ...['FIELD_ASC', 'FIELD_DESC'].flatMap((order) => [['DAY', 'onDay'], ['MONTH', 'atTime'], ['MONTH', 'onDay'], ['QUARTER', 'atTime'], ['WEEK', 'atTime']].map(([by, x]) => [`an empty one among them, ${by} of ${x}, ${order}`, 'bar', T, { x, by, order }])), ['days, the greatest first', 'bar', T, { x: 'onDay', by: 'DAY', order: 'VALUE_DESC' }], ['days and kinds', 'bar', T, { x: 'onDay', by: 'DAY', y: 'kind', ...st }], ['months and kinds, side by side', 'bar', T, { x: 'onDay', by: 'MONTH', y: 'kind', groupMode: 'GROUPED' }], ['days in Berlin', 'bar', T, { x: 'atTime', by: 'DAY', timezone: 'Europe/Berlin' }], ['days in UTC', 'bar', T, { x: 'atTime', by: 'DAY' }], ['the time itself', 'bar', T, { x: 'atTime', by: 'NONE' }], ['weekdays in Berlin', 'bar', T, { x: 'atTime', by: 'DAY_OF_THE_WEEK', timezone: 'Europe/Berlin' }], ['kinds by month', 'line', T, { x: 'kind', y: 'onDay', yBy: 'MONTH' }]]);
  } finally { await load(); await gone(); }
};

// ---- a dashboard of its own ------------------------------------------------------------------------------------------------------------------------------------

const PAGE = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'layout-writes', 'documents.json'), 'utf8'));
const STYLE = { bar: ['displayDataLabel', 'displayLegend', 'axisNameDisplay', 'description', 'color'], pie: ['displayDataLabel', 'displayLegend', 'displayCategoryLabel', 'showCenterMetric', 'description', 'color'] }; STYLE.line = STYLE.bar;
const KIND = { BAR_CHART: 'bar', LINE_CHART: 'line', PIE_CHART: 'pie' };
const sweepDashboards = async () => { for (const { node } of (await records('{ dashboards(filter: { title: { like: "eck-cd%" } }) { edges { node { id } } } }')).dashboards.edges) await records('mutation D($id: UUID!) { destroyDashboard(id: $id) { id } }', { id: node.id }); };
const dashboard = async (title) => {
  const { createDashboard: d } = await records('mutation D($d: DashboardCreateInput!) { createDashboard(data: $d) { id pageLayoutId } }', { d: { title: `eck-cd ${title}` } });
  const read = async () => { const r = await send('admin', PAGE.FindOnePageLayout.query, { id: d.pageLayoutId }, META); if (r.json.errors) throw new Error(`the page cannot be read: ${r.json.errors[0].message}`); return r.json.data.getPageLayout; };
  const l = await read(); const tab = l.tabs[0];
  const widget = (kind, configuration_, objectId, i = 0, name = 'New') => ({ id: uuid(), pageLayoutTabId: tab.id, title: name, type: 'GRAPH', objectMetadataId: objectId, position: { layoutMode: 'GRID', row: 5 * i, column: 0, rowSpan: 5, columnSpan: 6 }, configuration: configuration_ });
  const save = async (widgets) => send('admin', PAGE.UpdatePageLayoutWithTabsAndWidgets.query, { id: l.id, input: { name: l.name, type: l.type, objectMetadataId: null, tabs: [{ id: tab.id, title: tab.title, position: tab.position, icon: tab.icon, layoutMode: tab.layoutMode, widgets }] } }, META);
  /** As the page sends it back: the keys of the input, with what was read. */
  const asRead = (widgets) => widgets.map(({ id, pageLayoutTabId, title: name, type, objectMetadataId, position, configuration: c }) => ({ id, pageLayoutTabId, title: name, type, objectMetadataId, position, configuration: c }));
  return { id: d.id, read, save, widget, asRead, widgets: async () => (await read()).tabs[0].widgets };
};
/** The chart of a stored widget, asked as the page asks it. */
const chartOf = async (w, caller = 'admin') => {
  const kind = KIND[w.configuration?.configurationType]; if (!kind) return 'no chart query: the page asks the list of the records';
  const c = Object.fromEntries(Object.entries(w.configuration).filter(([k]) => !STYLE[kind].includes(k))); const r = await send(caller, DOCS[kind], { input: { objectMetadataId: w.objectMetadataId, configuration: c, widgetId: w.id } }, META); return r.json.errors ? { errors: r.json.errors } : r.json.data[`${kind}ChartData`];
};
const written = (id, title, steps) => { writeJson(path.basename(id), { case: id, title, at: new Date().toISOString(), steps: shorten(steps) }); };

PARTS.saved = async () => {
  await sweepDashboards();
  try {
    for (const kind of ['bar', 'line', 'pie', 'aggregate']) {
      const d = await dashboard(`saved ${kind}`); const steps = [];
      for (const [what, c] of unfit(kind)) {
        await d.save([]); const w = d.widget(kind, c, world.objects[P].id); const r = await d.save([w]); let stored; let page; try { [stored] = await d.widgets(); } catch (e) { page = e.message; }
        steps.push({ step: what, sent: w, status: r.status, answer: r.json.errors ? { errors: r.json.errors } : 'saved', stored: page ?? (stored ? stored.configuration : 'nothing'), ...(stored ? { itsChart: await chartOf(stored) } : {}) });
        if (page) { const empty = await d.save([]); steps.at(-1).thenSavedWithoutIt = empty.json.errors ? { errors: empty.json.errors } : 'saved'; }
      }
      written(`saved/${kind}`, `The configurations of refusals/${kind === 'aggregate' ? 'bar without an axis, for the number widget' : kind}, saved in a dashboard: what is refused, what is stored, and what its chart says then`, steps);
      console.log(`  saved/${kind}: ${steps.map((s) => `${s.step}: ${s.answer === 'saved' ? 'saved' : `!${s.answer.errors[0].extensions?.code}`}${s.stored === 'nothing' ? '' : ' STORED'}${s.itsChart?.errors ? ' chart refused' : ''}`).join('; ')}`);
    }
  } finally { await sweepDashboards(); }
};

/** What becomes of a chart whose field, option or object goes. */
PARTS.gone = async () => {
  const N = 'eckCdGone'; const away = async () => { await sweepDashboards(); const o = world.objects[N]; if (o) await metadata('mutation D($id: UUID!) { deleteOneObject(input: { id: $id }) { id } }', { id: o.id }); delete world.objects[N]; };
  await away(); let alive = true;
  try {
    const id = (await metadata('mutation C($input: CreateOneObjectInput!) { createOneObject(input: $input) { id } }', { input: { object: { nameSingular: N, namePlural: `${N}s`, labelSingular: 'Eck cd gone', labelPlural: 'Eck cd gones', icon: 'IconListNumbers', color: 'gray', isLabelSyncedWithName: false } } })).createOneObject.id;
    const add = async (name, label, type, more = {}) => metadata('mutation F($input: CreateOneFieldMetadataInput!) { createOneField(input: $input) { id } }', { input: { field: { objectMetadataId: id, name, label, type, icon: 'IconAbc', isLabelSyncedWithName: false, ...more } } });
    await add('kind', 'Kind', 'SELECT', { options: [['ONE', 'First'], ['TWO', 'Second'], ['THREE', 'Third']].map(([value, label], position) => ({ value, label, position, color: 'green' })) }); await add('words', 'Words', 'TEXT'); await add('size', 'Size', 'NUMBER'); await add('day', 'Day', 'DATE'); await load();
    await records('mutation T($data: [EckCdGoneCreateInput!]!) { createEckCdGones(data: $data) { id } }', { data: [['ONE', 'a', 1, '2026-01-01'], ['TWO', 'b', 10, '2026-02-01'], ['THREE', 'a', 100, '2026-03-01']].map(([kind, words, size, day]) => ({ name: `${kind} ${words}`, kind, words, size, day })) });
    const d = await dashboard('gone'); const own = [
      ['kinds, filtered by words', 'bar', { x: 'kind', filter: chartFilter(N, [['words', 'CONTAINS', 'a']]) }], ['words', 'pie', { x: 'words' }], ['days, the sizes', 'line', { x: 'day', by: 'MONTH', of: 'size', op: 'SUM' }], ['kinds and words', 'bar', { x: 'kind', y: 'words', groupMode: 'STACKED' }],
      ['kinds by hand, two of them', 'bar', { x: 'kind', order: 'MANUAL', manual: ['THREE', 'TWO', 'ONE'], filter: chartFilter(N, [['kind', 'IS', '["ONE","TWO"]']]) }]].map(([name, kind, short], i) => d.widget(kind, configuration(kind, N, short), id, i, name));
    own.push(d.widget('aggregate', { configurationType: 'AGGREGATE_CHART', aggregateFieldMetadataId: field(N, 'size').id, aggregateOperation: 'SUM', filter: chartFilter(N, [['words', 'CONTAINS', 'a']]) }, id, own.length, 'all sizes'));
    const saved = await d.save(own); if (saved.json.errors) throw new Error(JSON.stringify(saved.json.errors)); const steps = [];
    const look = async (step, change, { again = false } = {}) => {
      const answer = change ? await change() : undefined; const s = { step, ...(answer ? { answer } : {}) }; let widgets; try { widgets = await d.widgets(); } catch (e) { s.page = e.message; }
      if (widgets) { s.widgets = []; for (const w of widgets.sort((a, b) => a.position.row - b.position.row)) s.widgets.push({ title: w.title, objectMetadataId: w.objectMetadataId, isActive: w.isActive, configuration: w.configuration, chart: await chartOf(w) }); }
      if (again && widgets) { const r = await d.save(d.asRead(widgets)); s.savedAsRead = r.json.errors ? { errors: r.json.errors } : 'saved'; }
      steps.push(s); console.log(`  gone: ${step}: ${s.page ?? s.widgets.map((w) => `${w.title}${w.chart?.errors ? `!${w.chart.errors[0].message.slice(0, 60)}` : ''}`).join(' | ')}${s.savedAsRead ? ` saved as read: ${s.savedAsRead.errors ? s.savedAsRead.errors[0].message : 'yes'}` : ''}`);
    };
    const change = (name, update) => () => metadata('mutation U($input: UpdateOneFieldMetadataInput!) { updateOneField(input: $input) { id name isActive options } }', { input: { id: field(N, name).id, update } });
    const drop = (name) => async () => { await change(name, { isActive: false })(); return metadata('mutation D($id: UUID!) { deleteOneField(input: { id: $id }) { id } }', { id: field(N, name).id }); };
    try {
      await look('at first', undefined, { again: true }); await look('an option taken away', change('kind', { options: (await metadata('query K($id: UUID!) { field(id: $id) { options } }', { id: field(N, 'kind').id })).field.options.filter((o) => o.value !== 'ONE').map((o, position) => ({ ...o, position })) }), { again: true });
      await look('the words switched off', change('words', { isActive: false }), { again: true }); await look('and on', change('words', { isActive: true })); await look('the words deleted', drop('words'), { again: true }); await look('the sizes deleted', drop('size'), { again: true });
      await look('the object switched off', () => metadata('mutation O($input: UpdateOneObjectInput!) { updateOneObject(input: $input) { id isActive } }', { input: { id, update: { isActive: false } } }), { again: true });
      await look('the object deleted', async () => { const r = await metadata('mutation D($id: UUID!) { deleteOneObject(input: { id: $id }) { id } }', { id }); alive = false; return r; }, { again: true });
    } finally { written('gone/chart', 'Six widgets over an object of their own, while its option, its fields and the object itself go', steps); }
  } finally { if (!alive) delete world.objects[N]; else await load(); await away(); }
};

// ---- the runner ------------------------------------------------------------------------------------------------------------------------------------------------

const args = process.argv.slice(2); const flag = (n) => args[args.indexOf(n) + 1];
const out = path.resolve(flag('--out')); setOut(out); setKey(flag('--key-file')); await load();
const order = Object.keys(PARTS); const WRITES = ['language', 'own', 'saved', 'gone']; const chosen = flag('--part') === 'all' ? order : flag('--part').split(',');
if (!/:3740$/.test(ORIGIN) && chosen.some((p) => WRITES.includes(p))) throw new Error('these parts write: only on 3740');
let failed = 0; fs.mkdirSync(path.join(out, '.done'), { recursive: true });
for (const p of chosen) {
  const mark = path.join(out, '.done', p); if (flag('--part') === 'all' && fs.existsSync(mark)) { console.log(`${p}: done before`); continue; }
  fs.rmSync(mark, { force: true }); console.log(`${p} (${new Date().toISOString()})`); setPart(p);
  try { await PARTS[p](); fs.writeFileSync(mark, new Date().toISOString()); } catch (e) { failed += 1; console.log(`  FAILED ${p}: ${e.stack}`); } finally { await closeSessions(); }
}
console.log(`${agreed} charts computed from their group-by request and equal; ${disagreed.length} not:`); for (const d of disagreed) console.log(`  ${d}`);
process.exit(failed ? 1 : 0);
