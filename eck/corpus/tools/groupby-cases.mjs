// WP-070a: the cases of `groupby-observe.mjs`, as data. Every case is a QUERY (a GraphQL document with variables, or a REST GET path).
// A case: { id, caller?, title, doc | rest, vars?, tags, note? }. The ids are stable: a re-run overwrites the recording of the same id.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_DIR, CORPUS_DIR } from './lib.mjs';
import { Enum as E, gbDoc, gqlLit, parseSdl, groupByRoots } from './groupby-lib.mjs';

const ASC = new E('AscNullsFirst');
const SEL = 'totalCount groupByDimensionValues';
const D = (g, tz = 'UTC', extra = {}) => ({ granularity: new E(g), ...(tz ? { timeZone: tz } : {}), ...extra });
const q = (id, title, doc, tags = {}, more = {}) => ({ id, title, doc, tags, ...more });
const roots = groupByRoots();
export const rootOf = (plural) => roots.find((r) => r.plural === plural);

const viewOf = (v) => ({ id: v.id, name: v.name, objectMetadataId: v.objectMetadataId, type: v.type, filters: v.viewFilters?.length ?? 0, group: v.mainGroupByFieldMetadataId });

// the viewId of the Opportunities board of the seed, from the corpus (FindAllViews); a view with filters, if the seed has one.
// The frontend of v2.74.0 has no such operation: the views are then those of the recorded state.
const viewIds = () => {
  const lines = fs.readFileSync(path.join(CORPUS_DIR, '01-navigation.jsonl'), 'utf8').split('\n').filter(Boolean);
  for (const l of lines) {
    const j = JSON.parse(l);
    if (j.request.body?.operationName !== 'FindAllViews') continue;
    const views = j.response.body.data.getViews;
    return views.map(viewOf);
  }
  const state = path.join(CONTRACT_DIR, 'non-record-state', 'getViews.key.json');
  return fs.existsSync(state) ? JSON.parse(fs.readFileSync(state, 'utf8')).data.getViews.map(viewOf) : [];
};

// ---- dates ---------------------------------------------------------------------------------------------------------------------
export const datesCases = () => {
  const c = [];
  const GR = ['NONE', 'DAY', 'WEEK', 'MONTH', 'QUARTER', 'YEAR', 'DAY_OF_THE_WEEK', 'MONTH_OF_THE_YEAR', 'QUARTER_OF_THE_YEAR'];
  // every granularity, on a DATE_TIME with spread values (opportunity.closeDate), time zone UTC, then on a DATE (eckProbe.fDate), then with no time zone
  for (const g of GR) {
    c.push(q(`dates.closeDate.${g}.utc`, `opportunity.closeDate by ${g}, UTC`, gbDoc('opportunities', { groupBy: [{ closeDate: D(g) }], limit: 120 }), { object: 'opportunity', field: 'closeDate', kind: 'date-granularity', granularity: g }));
    c.push(q(`dates.closeDate.${g}.notz`, `opportunity.closeDate by ${g}, no time zone`, gbDoc('opportunities', { groupBy: [{ closeDate: D(g, null) }], limit: 120 }), { object: 'opportunity', field: 'closeDate', kind: 'date-granularity-notz', granularity: g }));
    c.push(q(`dates.fDate.${g}.utc`, `eckProbe.fDate (DATE) by ${g}, UTC`, gbDoc('eckProbes', { groupBy: [{ fDate: D(g) }], limit: 120 }), { object: 'eckProbe', field: 'fDate', kind: 'date-granularity-DATE', granularity: g }));
    c.push(q(`dates.fDate.${g}.notz`, `eckProbe.fDate (DATE) by ${g}, no time zone`, gbDoc('eckProbes', { groupBy: [{ fDate: D(g, null) }], limit: 120 }), { object: 'eckProbe', field: 'fDate', kind: 'date-granularity-DATE-notz', granularity: g }));
  }
  // the time zone decides the day: createdAt of the probe rows is 17:06..23:06 UTC on 2026-11-18, closeDate is 17:05 UTC
  const TZ = ['UTC', 'Europe/Berlin', 'America/Los_Angeles', 'Asia/Kolkata', 'Pacific/Kiritimati', 'Etc/GMT+12', 'Asia/Calcutta', 'europe/berlin', 'Mars/Phobos', '', 'UTC+1', 'CET', 'Z'];
  TZ.forEach((tz, i) => {
    c.push(q(`dates.tz.${String(i).padStart(2, '0')}.createdAt.DAY`, `eckProbe.createdAt by DAY, time zone "${tz}"`, gbDoc('eckProbes', { groupBy: [{ createdAt: D('DAY', tz) }], limit: 20 }), { object: 'eckProbe', field: 'createdAt', kind: 'time-zone', tz }));
    c.push(q(`dates.tz.${String(i).padStart(2, '0')}.closeDate.MONTH`, `opportunity.closeDate by MONTH, time zone "${tz}"`, gbDoc('opportunities', { groupBy: [{ closeDate: D('MONTH', tz) }], limit: 20 }), { object: 'opportunity', field: 'closeDate', kind: 'time-zone', tz }));
  });
  for (const tz of ['Pacific/Kiritimati', 'Etc/GMT+12', 'Asia/Kolkata']) c.push(q(`dates.tz.closeDate.DAY.${tz.replace('/', '_')}`, `opportunity.closeDate by DAY, ${tz}`, gbDoc('opportunities', { groupBy: [{ closeDate: D('DAY', tz) }], limit: 120 }), { object: 'opportunity', field: 'closeDate', kind: 'time-zone', tz }));
  // the first day of the week
  for (const w of [null, 'MONDAY', 'SUNDAY', 'SATURDAY']) for (const tz of ['UTC', 'Pacific/Kiritimati']) c.push(q(`dates.week.${w ?? 'default'}.${tz.replace('/', '_')}`, `opportunity.closeDate by WEEK, weekStartDay ${w ?? '(none)'}, ${tz}`, gbDoc('opportunities', { groupBy: [{ closeDate: D('WEEK', tz, w ? { weekStartDay: new E(w) } : {}) }], limit: 120 }), { object: 'opportunity', field: 'closeDate', kind: 'week-start', weekStartDay: w, tz }));
  for (const w of ['MONDAY', 'SUNDAY']) c.push(q(`dates.week.fDate.${w}`, `eckProbe.fDate (DATE) by WEEK, weekStartDay ${w}`, gbDoc('eckProbes', { groupBy: [{ fDate: D('WEEK', 'UTC', { weekStartDay: new E(w) }) }], limit: 20 }), { object: 'eckProbe', field: 'fDate', kind: 'week-start', weekStartDay: w }));
  // a granularity argument left out, an empty one, a weekStartDay on another granularity; fractional seconds; an epoch edge
  c.push(q('dates.args.empty', 'eckProbe.createdAt: {} (no granularity, no time zone)', gbDoc('eckProbes', { groupBy: [{ createdAt: {} }], limit: 5 }), { kind: 'date-args' }));
  c.push(q('dates.args.tzonly', 'eckProbe.createdAt: {timeZone only}', gbDoc('eckProbes', { groupBy: [{ createdAt: { timeZone: 'UTC' } }], limit: 5 }), { kind: 'date-args' }));
  c.push(q('dates.args.weekstart-on-day', 'closeDate DAY with weekStartDay SUNDAY', gbDoc('opportunities', { groupBy: [{ closeDate: D('DAY', 'UTC', { weekStartDay: new E('SUNDAY') }) }], limit: 5 }), { kind: 'date-args' }));
  c.push(q('dates.fDateTime.NONE', 'eckProbe.fDateTime by NONE (raw instants, fractional seconds)', gbDoc('eckProbes', { groupBy: [{ fDateTime: D('NONE') }], limit: 20 }), { kind: 'date-none' }));
  c.push(q('dates.fDateTime.DAY.kiritimati', 'eckProbe.fDateTime by DAY, Pacific/Kiritimati', gbDoc('eckProbes', { groupBy: [{ fDateTime: D('DAY', 'Pacific/Kiritimati') }], limit: 20 }), { kind: 'time-zone' }));
  c.push(q('dates.fDateTime.DAY.gmt12', 'eckProbe.fDateTime by DAY, Etc/GMT+12', gbDoc('eckProbes', { groupBy: [{ fDateTime: D('DAY', 'Etc/GMT+12') }], limit: 20 }), { kind: 'time-zone' }));
  c.push(q('dates.dueAt.DAY.utc', 'task.dueAt by DAY', gbDoc('tasks', { groupBy: [{ dueAt: D('DAY') }], limit: 60 }), { object: 'task', kind: 'date-granularity' }));
  c.push(q('dates.dueAt.WEEK.utc', 'task.dueAt by WEEK', gbDoc('tasks', { groupBy: [{ dueAt: D('WEEK') }], limit: 60 }), { object: 'task', kind: 'date-granularity' }));
  c.push(q('dates.boolean-on-date', 'createdAt: true (a boolean where a date input is declared)', gbDoc('eckProbes', { groupBy: [{ createdAt: true }], limit: 5 }), { kind: 'date-args' }));
  return c;
};

// ---- relations -----------------------------------------------------------------------------------------------------------------
export const relationsCases = () => {
  const c = [];
  const r = (id, title, plural, gb, more = {}) => c.push(q(`rel.${id}`, title, gbDoc(plural, { groupBy: gb, limit: 30, ...more }, more.sel ?? SEL), { kind: 'relation' }));
  r('opp.ownerId', 'opportunity grouped by {ownerId:true} (what the frontend sends)', 'opportunities', [{ ownerId: true }]);
  r('opp.companyId', 'opportunity grouped by {companyId:true}', 'opportunities', [{ companyId: true }]);
  r('opp.pointOfContactId', 'opportunity grouped by {pointOfContactId:true}', 'opportunities', [{ pointOfContactId: true }]);
  r('opp.owner.bool', 'opportunity grouped by {owner:true} (a relation as a boolean)', 'opportunities', [{ owner: true }]);
  r('opp.owner.empty', 'opportunity grouped by {owner:{}}', 'opportunities', [{ owner: {} }]);
  r('opp.owner.firstName', 'opportunity grouped by owner.name.firstName', 'opportunities', [{ owner: { name: { firstName: true } } }]);
  r('opp.owner.lastName', 'opportunity grouped by owner.name.lastName', 'opportunities', [{ owner: { name: { lastName: true } } }]);
  r('opp.owner.createdAt', 'opportunity grouped by owner.createdAt DAY', 'opportunities', [{ owner: { createdAt: D('DAY') } }]);
  r('opp.owner.createdBy.source', 'opportunity grouped by owner.createdBy.source', 'opportunities', [{ owner: { createdBy: { source: true } } }]);
  r('opp.company.name', 'opportunity grouped by company.name', 'opportunities', [{ company: { name: true } }]);
  r('opp.company.city', 'opportunity grouped by company.address.addressCity', 'opportunities', [{ company: { address: { addressCity: true } } }]);
  r('opp.company.employees', 'opportunity grouped by company.employees', 'opportunities', [{ company: { employees: true } }]);
  r('opp.company.workPolicy', 'opportunity grouped by company.workPolicy (a MULTI_SELECT)', 'opportunities', [{ company: { workPolicy: true } }]);
  r('opp.company.accountOwner', 'opportunity grouped by company.accountOwner.name.firstName (a relation of a relation)', 'opportunities', [{ company: { accountOwner: { name: { firstName: true } } } }]);
  r('opp.poc.firstName', 'opportunity grouped by pointOfContact.name.firstName', 'opportunities', [{ pointOfContact: { name: { firstName: true } } }]);
  r('opp.poc.company.name', 'opportunity grouped by pointOfContact.company.name', 'opportunities', [{ pointOfContact: { company: { name: true } } }]);
  r('opp.poc.jobTitle.stage', 'opportunity grouped by pointOfContact.jobTitle and stage (two)', 'opportunities', [{ pointOfContact: { jobTitle: true } }, { stage: true }]);
  r('opp.nested.unknown', 'opportunity grouped by company.nope', 'opportunities', [{ company: { nope: true } }]);
  r('task.assigneeId', 'task grouped by {assigneeId:true}', 'tasks', [{ assigneeId: true }]);
  r('task.assignee.firstName', 'task grouped by assignee.name.firstName', 'tasks', [{ assignee: { name: { firstName: true } } }]);
  r('person.companyId', 'person grouped by {companyId:true}', 'people', [{ companyId: true }]);
  r('person.company.name', 'person grouped by company.name', 'people', [{ company: { name: true } }]);
  r('probe.fRelationId', 'eckProbe grouped by {fRelationId:true}', 'eckProbes', [{ fRelationId: true }]);
  r('probe.fRelation.name', 'eckProbe grouped by fRelation.name', 'eckProbes', [{ fRelation: { name: true } }]);
  r('probe.fMorph', 'eckProbe grouped by {fMorphRelation:true}', 'eckProbes', [{ fMorphRelation: true }]);
  // the same as the frontend sends it: the grouping as an OBJECT (not a list) in a variable
  c.push({ id: 'rel.var.opp.ownerId', title: 'ownerId as the frontend sends it (a variable holding an object)', tags: { kind: 'relation' }, doc: 'query OpportunitiesGroupByAggregates($groupBy: [OpportunityGroupByInput!]!, $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy, limit: $limit) { groupByDimensionValues totalCount } }', vars: { groupBy: { ownerId: true }, limit: 1 }, operationName: 'OpportunitiesGroupByAggregates' });
  c.push({ id: 'rel.var.opp.unknownkey', title: 'an unknown key as a variable', tags: { kind: 'relation' }, doc: 'query X($groupBy: [OpportunityGroupByInput!]!) { opportunitiesGroupBy(groupBy: $groupBy) { groupByDimensionValues totalCount } }', vars: { groupBy: { nopeNotAField: true } }, operationName: 'X' });
  c.push({ id: 'rel.records.opp.ownerId', title: 'the records of the ownerId group (nodes with their owner)', tags: { kind: 'relation' }, doc: '{ opportunitiesGroupBy(groupBy:[{ownerId:true}], limit:2) { totalCount groupByDimensionValues edges { node { id ownerId owner { id name { firstName lastName } } } } pageInfo { hasNextPage endCursor } } }' });
  return c;
};

// ---- two dimensions, empty and NULL --------------------------------------------------------------------------------------------
export const twoCases = () => {
  const c = [];
  const t = (id, title, plural, gb, more = {}) => c.push(q(`two.${id}`, title, gbDoc(plural, { groupBy: gb, limit: 60, ...more }), { kind: 'two-dimensions' }));
  t('opp.stage.currency', 'opportunity by stage and amount.currencyCode', 'opportunities', [{ stage: true }, { amount: { currencyCode: true } }]);
  t('opp.stage.createdBy', 'opportunity by stage and createdBy.name', 'opportunities', [{ stage: true }, { createdBy: { name: true } }]);
  t('opp.createdBy.stage', 'opportunity by createdBy.name and stage (the other order)', 'opportunities', [{ createdBy: { name: true } }, { stage: true }]);
  t('opp.stage.closeMonth', 'opportunity by stage and closeDate MONTH', 'opportunities', [{ stage: true }, { closeDate: D('MONTH') }]);
  t('opp.stage.stage', 'opportunity by stage twice', 'opportunities', [{ stage: true }, { stage: true }]);
  t('opp.onekey2', 'opportunity by one object with two keys', 'opportunities', [{ stage: true, name: true }]);
  t('opp.three', 'opportunity by stage, createdBy.name, amount.currencyCode (three)', 'opportunities', [{ stage: true }, { createdBy: { name: true } }, { amount: { currencyCode: true } }]);
  t('opp.stage.owner', 'opportunity by stage and ownerId', 'opportunities', [{ stage: true }, { ownerId: true }]);
  t('probe.select.bool', 'eckProbe by fSelect and fBoolean (NULL in both)', 'eckProbes', [{ fSelect: true }, { fBoolean: true }]);
  t('probe.select.bool.rating', 'eckProbe by fSelect, fBoolean, fRating', 'eckProbes', [{ fSelect: true }, { fBoolean: true }, { fRating: true }]);
  t('probe.fullname', 'eckProbe by fFullName.firstName and lastName (empty and NULL)', 'eckProbes', [{ fFullName: { firstName: true } }, { fFullName: { lastName: true } }]);
  t('probe.fullname.samekey', 'eckProbe by fFullName {firstName, lastName} in one object', 'eckProbes', [{ fFullName: { firstName: true, lastName: true } }]);
  t('probe.multi.array', 'eckProbe by fMultiSelect and fArray', 'eckProbes', [{ fMultiSelect: true }, { fArray: true }]);
  t('probe.text.num', 'eckProbe by fText and fNumber', 'eckProbes', [{ fText: true }, { fNumber: true }]);
  t('person.source.cc', 'person by createdBy.source and phones.primaryPhoneCountryCode', 'people', [{ createdBy: { source: true } }, { phones: { primaryPhoneCountryCode: true } }]);
  t('task.status.due', 'task by status and dueAt DAY', 'tasks', [{ status: true }, { dueAt: D('DAY') }]);
  // empty and NULL, one dimension (more than the dims part: the same value asked as a pair)
  t('probe.fText.fDefText', 'eckProbe by fText and fDefText', 'eckProbes', [{ fText: true }, { fDefText: true }]);
  t('probe.fEmails.fLinks', 'eckProbe by fEmails.primaryEmail and fLinks.primaryLinkUrl', 'eckProbes', [{ fEmails: { primaryEmail: true } }, { fLinks: { primaryLinkUrl: true } }]);
  // a group that is an option but has no record: the options of fSelect are ONE, TWO, THREE; the options of pet.species are six
  t('probe.fSelect.options', 'eckProbe by fSelect (options ONE, TWO, THREE; which groups come back)', 'eckProbes', [{ fSelect: true }], { limit: 10 });
  t('probe.fOrdSelect.options', 'eckProbe by fOrdSelect (options ZETA, ALPHA, MID)', 'eckProbes', [{ fOrdSelect: true }], { limit: 10 });
  return c;
};

// ---- the order of the groups ---------------------------------------------------------------------------------------------------
export const orderCases = () => {
  const c = [];
  const o = (id, title, plural, gb, orderBy, more = {}) => c.push(q(`order.${id}`, title, gbDoc(plural, { groupBy: gb, ...(orderBy ? { orderBy } : {}), limit: more.limit ?? 100 }), { kind: 'group-order', ...(more.tags ?? {}) }));
  // no orderBy: twice, to see whether the order is stable
  o('opp.stage.none.1', 'stage, no orderBy (1st)', 'opportunities', [{ stage: true }], null);
  o('opp.stage.none.2', 'stage, no orderBy (2nd)', 'opportunities', [{ stage: true }], null);
  for (const d of ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast']) {
    o(`opp.stage.${d}`, `stage ordered ${d}`, 'opportunities', [{ stage: true }], [{ stage: new E(d) }]);
    o(`probe.fSelect.${d}`, `eckProbe fSelect (a NULL group) ordered ${d}`, 'eckProbes', [{ fSelect: true }], [{ fSelect: new E(d) }]);
    o(`probe.fOrdSelect.${d}`, `eckProbe fOrdSelect (options ZETA ALPHA MID) ordered ${d}`, 'eckProbes', [{ fOrdSelect: true }], [{ fOrdSelect: new E(d) }]);
    o(`probe.fNumber.${d}`, `eckProbe fNumber ordered ${d}`, 'eckProbes', [{ fNumber: true }], [{ fNumber: new E(d) }]);
    o(`opp.agg.totalCount.${d}`, `stage ordered by aggregate totalCount ${d}`, 'opportunities', [{ stage: true }], [{ aggregate: { totalCount: new E(d) } }]);
  }
  o('opp.agg.sum.asc', 'stage ordered by aggregate sumAmountAmountMicros AscNullsFirst', 'opportunities', [{ stage: true }], [{ aggregate: { sumAmountAmountMicros: ASC } }]);
  o('opp.agg.avg.desc', 'stage ordered by aggregate avgAmountAmountMicros DescNullsLast', 'opportunities', [{ stage: true }], [{ aggregate: { avgAmountAmountMicros: new E('DescNullsLast') } }]);
  o('opp.both.agg-then-dim', 'stage ordered by [aggregate totalCount Asc, stage Asc]', 'opportunities', [{ stage: true }], [{ aggregate: { totalCount: ASC } }, { stage: ASC }]);
  o('opp.both.dim-then-agg', 'stage ordered by [stage Desc, aggregate totalCount Asc]', 'opportunities', [{ stage: true }], [{ stage: new E('DescNullsLast') }, { aggregate: { totalCount: ASC } }]);
  o('opp.both.one-object', 'stage ordered by one object holding both aggregate and stage', 'opportunities', [{ stage: true }], [{ aggregate: { totalCount: ASC }, stage: ASC }]);
  // ties: four createdBy names with 38/38/37/37 records; four sources with 300 each
  o('opp.ties.count.asc', 'createdBy.name ordered by totalCount Asc (37,37,38,38: ties)', 'opportunities', [{ createdBy: { name: true } }], [{ aggregate: { totalCount: ASC } }]);
  o('opp.ties.count.asc.2', 'the same again (stable?)', 'opportunities', [{ createdBy: { name: true } }], [{ aggregate: { totalCount: ASC } }]);
  o('opp.ties.count.desc', 'createdBy.name ordered by totalCount Desc', 'opportunities', [{ createdBy: { name: true } }], [{ aggregate: { totalCount: new E('DescNullsLast') } }]);
  o('person.ties.count', 'person createdBy.name ordered by totalCount (300,300,300,300: all ties)', 'people', [{ createdBy: { name: true } }], [{ aggregate: { totalCount: ASC } }]);
  o('person.ties.count.2', 'the same again', 'people', [{ createdBy: { name: true } }], [{ aggregate: { totalCount: ASC } }]);
  o('person.ties.none', 'person createdBy.name with no order', 'people', [{ createdBy: { name: true } }], null);
  // the order of a date: by the value, by a granularity of its own
  o('opp.closeDate.MONTH.asc', 'closeDate by MONTH ordered by closeDate {orderBy Asc, granularity MONTH}', 'opportunities', [{ closeDate: D('MONTH') }], [{ closeDate: { orderBy: ASC, granularity: new E('MONTH') } }]);
  o('opp.closeDate.MONTH.desc', 'closeDate by MONTH ordered Desc', 'opportunities', [{ closeDate: D('MONTH') }], [{ closeDate: { orderBy: new E('DescNullsLast'), granularity: new E('MONTH') } }]);
  o('opp.closeDate.MONTH.nogran', 'closeDate by MONTH ordered with no granularity in the order', 'opportunities', [{ closeDate: D('MONTH') }], [{ closeDate: { orderBy: ASC } }]);
  o('opp.closeDate.DOW.asc', 'closeDate by DAY_OF_THE_WEEK ordered Asc (names or weekday numbers)', 'opportunities', [{ closeDate: D('DAY_OF_THE_WEEK') }], [{ closeDate: { orderBy: ASC, granularity: new E('DAY_OF_THE_WEEK') } }]);
  o('opp.closeDate.MOY.asc', 'closeDate by MONTH_OF_THE_YEAR ordered Asc', 'opportunities', [{ closeDate: D('MONTH_OF_THE_YEAR') }], [{ closeDate: { orderBy: ASC, granularity: new E('MONTH_OF_THE_YEAR') } }]);
  o('opp.closeDate.QOY.asc', 'closeDate by QUARTER_OF_THE_YEAR ordered Asc', 'opportunities', [{ closeDate: D('QUARTER_OF_THE_YEAR') }], [{ closeDate: { orderBy: ASC, granularity: new E('QUARTER_OF_THE_YEAR') } }]);
  o('opp.closeDate.DOW.none', 'closeDate by DAY_OF_THE_WEEK, no order', 'opportunities', [{ closeDate: D('DAY_OF_THE_WEEK') }], null);
  // a sub-field and a relation sub-field
  o('opp.currency.asc', 'amount.currencyCode ordered by amount.currencyCode', 'opportunities', [{ amount: { amountMicros: true } }], [{ amount: { amountMicros: ASC } }]);
  o('opp.amount.desc', 'amount.amountMicros ordered Desc (a bigint as a string)', 'opportunities', [{ amount: { amountMicros: true } }], [{ amount: { amountMicros: new E('DescNullsLast') } }]);
  o('opp.owner.first.asc', 'owner.name.firstName ordered via owner.name.firstName', 'opportunities', [{ owner: { name: { firstName: true } } }], [{ owner: { name: { firstName: ASC } } }]);
  o('opp.ownerId.order', 'ownerId ordered by ownerId', 'opportunities', [{ ownerId: true }], [{ ownerId: ASC }]);
  // text order (the reference's collation): many distinct texts, ordered Asc and Desc, the whole set
  o('probe.name.asc', 'eckProbe.name ordered AscNullsFirst (the collation)', 'eckProbes', [{ name: true }], [{ name: ASC }], { limit: 400 });
  o('probe.name.desc', 'eckProbe.name ordered DescNullsLast', 'eckProbes', [{ name: true }], [{ name: new E('DescNullsLast') }], { limit: 400 });
  o('company.name.asc', 'company.name ordered AscNullsFirst', 'companies', [{ name: true }], [{ name: ASC }], { limit: 700 });
  o('person.jobTitle.asc', 'person.jobTitle ordered AscNullsFirst', 'people', [{ jobTitle: true }], [{ jobTitle: ASC }], { limit: 700 });
  o('probe.fText.asc', 'eckProbe.fText ordered AscNullsLast', 'eckProbes', [{ fText: true }], [{ fText: new E('AscNullsLast') }], { limit: 50 });
  return c;
};

// ---- the records inside a group ------------------------------------------------------------------------------------------------
const NODE_OPP = 'id name stage position amount { amountMicros currencyCode } closeDate';
export const recordsCases = () => {
  const c = [];
  const rec = (id, title, plural, args, sel, more = {}) => c.push(q(`records.${id}`, title, gbDoc(plural, args, sel), { kind: 'records', ...(more.tags ?? {}) }));
  const SELR = `groupByDimensionValues totalCount edges { cursor node { ${NODE_OPP} } } pageInfo { hasNextPage hasPreviousPage startCursor endCursor }`;
  const base = { groupBy: [{ stage: true }], orderByForRecords: [{ position: ASC }], limit: 10 };
  rec('default', 'every group: the records, per-group counts and page info (limit 10 groups)', 'opportunities', base, SELR);
  for (const off of [0, 5, 10, 20, 30, 35, 36, 40, 100]) rec(`offset.${off}`, `offsetForRecords ${off}`, 'opportunities', { ...base, offsetForRecords: off }, SELR);
  rec('offset.neg', 'offsetForRecords -1', 'opportunities', { ...base, offsetForRecords: -1 }, SELR);
  rec('limit.2', 'limit 2 groups (records per group stay)', 'opportunities', { ...base, limit: 2 }, SELR);
  rec('limit.2.offset.10', 'limit 2 groups, offsetForRecords 10', 'opportunities', { ...base, limit: 2, offsetForRecords: 10 }, SELR);
  rec('noorder.1', 'no orderByForRecords (1st)', 'opportunities', { groupBy: [{ stage: true }], limit: 10 }, 'groupByDimensionValues edges { node { id position } }');
  rec('noorder.2', 'no orderByForRecords (2nd)', 'opportunities', { groupBy: [{ stage: true }], limit: 10 }, 'groupByDimensionValues edges { node { id position } }');
  rec('order.desc', 'orderByForRecords amount.amountMicros DescNullsLast', 'opportunities', { ...base, orderByForRecords: [{ amount: { amountMicros: new E('DescNullsLast') } }] }, 'groupByDimensionValues edges { node { id name amount { amountMicros } } }');
  rec('order.two', 'orderByForRecords [createdBy.name Asc, position Desc]', 'opportunities', { ...base, orderByForRecords: [{ createdBy: { name: ASC } }, { position: new E('DescNullsLast') }] }, 'groupByDimensionValues edges { node { id createdBy { name } position } }');
  // since v2.74.0 a select field sorts by the place of its option (docs/upstream/20, E6)
  for (const d of ['AscNullsFirst', 'DescNullsLast']) {
    rec(`order.stage.${d}`, `orderByForRecords stage ${d}, grouped by createdBy.source`, 'opportunities', { groupBy: [{ createdBy: { source: true } }], orderByForRecords: [{ stage: new E(d) }, { position: ASC }], limit: 5 }, 'groupByDimensionValues edges { node { id stage position } }');
    for (const field of ['fSelect', 'fMultiSelect', 'fRating']) {
      rec(`order.${field}.${d}`, `eckProbe: orderByForRecords ${field} ${d}, grouped by fBoolean`, 'eckProbes', { groupBy: [{ fBoolean: true }], orderByForRecords: [{ [field]: new E(d) }, { position: ASC }], limit: 5 }, `groupByDimensionValues edges { node { id ${field} position } }`);
    }
  }
  rec('order.empty', 'orderByForRecords []', 'opportunities', { ...base, orderByForRecords: [] }, 'groupByDimensionValues edges { node { id position } }');
  rec('order.name.ties', 'orderByForRecords name Asc (ties on name)', 'opportunities', { ...base, orderByForRecords: [{ name: ASC }] }, 'groupByDimensionValues edges { node { id name } }');
  rec('sel.edges.only', 'only edges{node{id}}', 'opportunities', { ...base, limit: 2 }, 'edges { node { id } }');
  rec('sel.pageinfo.only', 'only pageInfo', 'opportunities', { ...base, limit: 2 }, 'pageInfo { hasNextPage hasPreviousPage startCursor endCursor }');
  rec('sel.total.only', 'only totalCount', 'opportunities', { ...base, limit: 2 }, 'totalCount');
  rec('sel.nodim', 'no groupByDimensionValues in the selection', 'opportunities', { ...base, limit: 2 }, 'totalCount edges { node { id } }');
  rec('sel.relations', 'nodes with company, pointOfContact, owner (the board\'s selection)', 'opportunities', { ...base, limit: 1 }, 'groupByDimensionValues edges { node { id company { id name domainName { primaryLinkUrl } } pointOfContact { id name { firstName } } owner { id name { firstName } } } }');
  rec('sel.manyrel', 'nodes with a to-many relation (noteTargets, taskTargets)', 'opportunities', { ...base, limit: 1 }, 'groupByDimensionValues edges { node { id noteTargets { edges { node { id } } } taskTargets { edges { node { id } } } } }');
  rec('sel.cursor', 'edge cursors and the pageInfo of a one-record page (limit 1 group)', 'opportunities', { ...base, limit: 1 }, 'groupByDimensionValues edges { cursor node { id position } } pageInfo { startCursor endCursor hasNextPage hasPreviousPage }');
  // the group's records when the group is by a date, by a relation, with a NULL group
  rec('probe.fSelect.null', 'eckProbe by fSelect (NULL group first?): records of both groups', 'eckProbes', { groupBy: [{ fSelect: true }], orderByForRecords: [{ position: ASC }], limit: 5 }, 'groupByDimensionValues totalCount edges { node { id fSelect fText } } pageInfo { hasNextPage endCursor }');
  rec('probe.fSelect.null.off', 'the same with offsetForRecords 205 (the NULL group has 216)', 'eckProbes', { groupBy: [{ fSelect: true }], orderByForRecords: [{ position: ASC }], limit: 5, offsetForRecords: 205 }, 'groupByDimensionValues totalCount edges { node { id position } } pageInfo { hasNextPage endCursor }');
  rec('task.status.records', 'task by status: counts and the first records (tasks are 1800)', 'tasks', { groupBy: [{ status: true }], orderByForRecords: [{ position: ASC }], limit: 3 }, 'groupByDimensionValues totalCount edges { node { id title status position } } pageInfo { hasNextPage hasPreviousPage endCursor }');
  rec('dates.records', 'opportunity by closeDate DAY: records per day group', 'opportunities', { groupBy: [{ closeDate: D('DAY') }], orderByForRecords: [{ position: ASC }], limit: 3 }, 'groupByDimensionValues totalCount edges { node { id closeDate } }');
  // viewId: a real view of the object, a view of another object, a random id
  const vs = viewIds();
  const oppViews = vs.filter((v) => v.type === 'KANBAN' && /Stage/.test(v.name));
  if (oppViews[0]) {
    rec('view.opp.board', 'viewId of the Opportunities board', 'opportunities', { groupBy: [{ stage: true }], viewId: oppViews[0].id, limit: 5 }, SEL);
    rec('view.random', 'viewId a UUID no view has', 'opportunities', { groupBy: [{ stage: true }], viewId: '00000000-0000-4000-8000-000000000001', limit: 5 }, SEL);
  }
  const withFilters = vs.filter((v) => v.filters > 0);
  withFilters.slice(0, 3).forEach((v, i) => rec(`view.filtered.${i}`, `viewId of a view with ${v.filters} filter(s): ${v.name} (${v.type})`, 'opportunities', { groupBy: [{ stage: true }], viewId: v.id, limit: 5 }, SEL));
  return c;
};

// ---- limits and shapes of the arguments ----------------------------------------------------------------------------------------
export const limitsCases = () => {
  const c = [];
  const l = (id, title, plural, args, sel = SEL) => c.push(q(`limits.${id}`, title, gbDoc(plural, args, sel), { kind: 'limit' }));
  const COUNT = 'totalCount';
  l('none', 'company.name, no limit (599 groups: the default cut)', 'companies', { groupBy: [{ name: true }] }, 'groupByDimensionValues');
  for (const n of [0, -1, 1, 49, 50, 51, 100, 599, 600, 1000, 5000, 100000, 2147483647]) l(`n.${n}`, `company.name limit ${n}`, 'companies', { groupBy: [{ name: true }], limit: n }, 'groupByDimensionValues');
  l('big', 'limit 2147483648 (beyond Int)', 'companies', { groupBy: [{ name: true }], limit: 2147483648 }, 'groupByDimensionValues');
  l('float', 'limit 1.5', 'companies', { groupBy: [{ name: true }], limit: 1.5 }, 'groupByDimensionValues');
  l('null', 'limit null', 'companies', { groupBy: [{ name: true }], limit: null }, 'groupByDimensionValues');
  c.push(q('limits.string', 'limit "3" (a string)', '{ companiesGroupBy(groupBy:[{name:true}], limit:"3") { groupByDimensionValues } }', { kind: 'limit' }));
  l('records.0', 'limit 0 with records', 'opportunities', { groupBy: [{ stage: true }], limit: 0 }, 'groupByDimensionValues edges { node { id } }');
  l('records.default', 'no limit with records (stage has 5 groups, probes?)', 'opportunities', { groupBy: [{ stage: true }] }, 'groupByDimensionValues edges { node { id } }');
  l('people.email.default', 'person.emails.primaryEmail, no limit, with records: size of the answer', 'people', { groupBy: [{ emails: { primaryEmail: true } }], orderByForRecords: [{ position: ASC }] }, 'groupByDimensionValues totalCount edges { node { id } }');
  l('people.email.max', 'person.emails.primaryEmail, limit 100000: every group (1200 persons)', 'people', { groupBy: [{ emails: { primaryEmail: true } }], limit: 100000 }, 'groupByDimensionValues');
  l('offset.huge', 'offsetForRecords 2147483647', 'opportunities', { groupBy: [{ stage: true }], limit: 5, offsetForRecords: 2147483647 }, 'groupByDimensionValues edges { node { id } }');
  l('offset.big', 'offsetForRecords 2147483648', 'opportunities', { groupBy: [{ stage: true }], limit: 5, offsetForRecords: 2147483648 }, 'groupByDimensionValues edges { node { id } }');
  l('offset.float', 'offsetForRecords 1.5', 'opportunities', { groupBy: [{ stage: true }], limit: 5, offsetForRecords: 1.5 }, 'groupByDimensionValues edges { node { id } }');
  l('offset.null', 'offsetForRecords null', 'opportunities', { groupBy: [{ stage: true }], limit: 5, offsetForRecords: null }, 'groupByDimensionValues edges { node { id } }');
  l('offset.no-records', 'offsetForRecords given and no edges selected', 'opportunities', { groupBy: [{ stage: true }], limit: 5, offsetForRecords: 10 }, COUNT);
  return c;
};

// ---- filters ---------------------------------------------------------------------------------------------------------------------
export const filterCases = () => {
  const c = [];
  const f = (id, title, plural, filter, groupBy, sel = SEL, more = {}) => c.push(q(`filter.${id}`, title, gbDoc(plural, { groupBy, filter, limit: 30, ...more }, sel), { kind: 'filter' }));
  const S = [{ stage: true }];
  f('stage.in', 'filter stage in [NEW, MEETING] (the grouped field itself)', 'opportunities', { stage: { in: [new E('NEW'), new E('MEETING')] } }, S);
  f('stage.eq', 'filter stage eq NEW', 'opportunities', { stage: { eq: new E('NEW') } }, S);
  f('stage.neq', 'filter stage neq NEW', 'opportunities', { stage: { neq: new E('NEW') } }, S);
  f('stage.in.empty', 'filter stage in []', 'opportunities', { stage: { in: [] } }, S);
  f('amount.gt', 'filter amount.amountMicros gt 500e9 (another field: it empties some groups)', 'opportunities', { amount: { amountMicros: { gt: 500000000000 } } }, S);
  f('amount.gt.big', 'filter amount.amountMicros gt 10e12 (empties every group)', 'opportunities', { amount: { amountMicros: { gt: 10000000000000 } } }, S);
  f('name.like', 'filter name like %Pro%', 'opportunities', { name: { like: '%Pro%' } }, S);
  f('name.ilike', 'filter name ilike %pro%', 'opportunities', { name: { ilike: '%pro%' } }, S);
  f('and.or.not', 'filter and/or/not nest', 'opportunities', { and: [{ stage: { in: [new E('NEW'), new E('MEETING'), new E('PROPOSAL')] } }, { not: { name: { like: '%Mac%' } } }, { or: [{ amount: { currencyCode: { eq: 'USD' } } }, { name: { is: new E('NULL') } }] }] }, S);
  f('empty.object', 'filter {}', 'opportunities', {}, S);
  f('null', 'filter null', 'opportunities', null, S);
  f('deletedAt.notnull', 'filter deletedAt is NOT_NULL (soft-deleted records: are there any, are they grouped)', 'opportunities', { deletedAt: { is: new E('NOT_NULL') } }, S);
  f('deletedAt.null', 'filter deletedAt is NULL', 'opportunities', { deletedAt: { is: new E('NULL') } }, S);
  f('probe.deleted.notnull', 'eckProbe: filter deletedAt is NOT_NULL', 'eckProbes', { deletedAt: { is: new E('NOT_NULL') } }, [{ fSelect: true }]);
  f('person.deleted.notnull', 'person: filter deletedAt is NOT_NULL', 'people', { deletedAt: { is: new E('NOT_NULL') } }, [{ createdBy: { source: true } }]);
  f('company.deleted.notnull', 'company: filter deletedAt is NOT_NULL', 'companies', { deletedAt: { is: new E('NOT_NULL') } }, [{ createdBy: { source: true } }]);
  f('task.deleted.notnull', 'task: filter deletedAt is NOT_NULL', 'tasks', { deletedAt: { is: new E('NOT_NULL') } }, [{ status: true }]);
  f('probe.fSelect.null', 'eckProbe filter fSelect is NULL, grouped by fSelect', 'eckProbes', { fSelect: { is: new E('NULL') } }, [{ fSelect: true }]);
  f('probe.fSelect.notnull', 'eckProbe filter fSelect is NOT_NULL, grouped by fSelect', 'eckProbes', { fSelect: { is: new E('NOT_NULL') } }, [{ fSelect: true }]);
  f('probe.fText.empty', 'eckProbe filter fText eq "" grouped by fText', 'eckProbes', { fText: { eq: '' } }, [{ fText: true }]);
  f('probe.fText.null', 'eckProbe filter fText is NULL grouped by fText', 'eckProbes', { fText: { is: new E('NULL') } }, [{ fText: true }]);
  f('owner.in.stages', 'THE COMPAT CASE: ownerId in the stage names (what the frontend sends as it switches the grouping)', 'opportunities', { and: [{}, { ownerId: { in: ['NEW', 'SCREENING', 'MEETING', 'PROPOSAL', 'CUSTOMER'] } }] }, [{ ownerId: true }], SEL, { limit: 1 });
  f('owner.null', 'filter ownerId is NULL grouped by ownerId (what the frontend sends for the owner board)', 'opportunities', { or: [{ ownerId: { is: new E('NULL') } }] }, [{ ownerId: true }]);
  f('unknown.field', 'filter on a field the object does not have', 'opportunities', { nope: { eq: 'x' } }, S);
  f('wrong.type', 'filter stage eq with a number', 'opportunities', { stage: { eq: 5 } }, S);
  f('wrong.enum', 'filter stage eq NOPE (a value that is not an option)', 'opportunities', { stage: { eq: new E('NOPE') } }, S);
  f('date.range', 'filter closeDate gte/lt as the calendar sends it', 'opportunities', { and: [{ closeDate: { gte: '2026-12-01T00:00:00.000Z' } }, { closeDate: { lt: '2027-01-01T00:00:00.000Z' } }] }, [{ closeDate: D('DAY', 'Europe/Berlin') }]);
  f('relation.filter', 'filter by a related record (company.name like)', 'opportunities', { company: { name: { like: 'A%' } } }, S);
  return c;
};

// ---- aggregates ----------------------------------------------------------------------------------------------------------------
export const aggsCases = () => {
  const c = [];
  const sdl = parseSdl();
  const full = (plural, groupBy, extraArgs = {}) => {
    const r = rootOf(plural);
    const names = sdl.get(r.connection).fields.map((x) => x.name).filter((n) => !['edges', 'pageInfo', 'groupByDimensionValues'].includes(n));
    return gbDoc(plural, { groupBy, limit: 20, ...extraArgs }, `groupByDimensionValues ${names.join(' ')}`);
  };
  c.push(q('aggs.opp.stage.all', 'opportunity by stage: every aggregate field the schema offers', full('opportunities', [{ stage: true }]), { kind: 'aggregate', object: 'opportunity' }));
  c.push(q('aggs.opp.none.all', 'opportunity grouped by createdAt DAY (one group): every aggregate', full('opportunities', [{ createdAt: D('DAY') }]), { kind: 'aggregate', object: 'opportunity' }));
  c.push(q('aggs.probe.fSelect.all', 'eckProbe by fSelect (a NULL group, a TWO group): every aggregate (every field type)', full('eckProbes', [{ fSelect: true }]), { kind: 'aggregate', object: 'eckProbe' }));
  c.push(q('aggs.probe.fBoolean.all', 'eckProbe by fBoolean: every aggregate', full('eckProbes', [{ fBoolean: true }]), { kind: 'aggregate', object: 'eckProbe' }));
  c.push(q('aggs.company.createdBy.all', 'company by createdBy.source: every aggregate', full('companies', [{ createdBy: { source: true } }]), { kind: 'aggregate', object: 'company' }));
  c.push(q('aggs.person.source.all', 'person by createdBy.source: every aggregate', full('people', [{ createdBy: { source: true } }]), { kind: 'aggregate', object: 'person' }));
  c.push(q('aggs.task.status.all', 'task by status: every aggregate', full('tasks', [{ status: true }]), { kind: 'aggregate', object: 'task' }));
  c.push(q('aggs.pet.species.all', 'pet by species: every aggregate', full('pets', [{ species: true }]), { kind: 'aggregate', object: 'pet' }));
  c.push(q('aggs.opp.stage.sum.only', 'what the board asks: groupByDimensionValues sumAmountAmountMicros', gbDoc('opportunities', { groupBy: [{ stage: true }], limit: 5 }, 'groupByDimensionValues sumAmountAmountMicros'), { kind: 'aggregate', object: 'opportunity' }));
  c.push(q('aggs.opp.stage.count.only', 'what the tabs ask: groupByDimensionValues totalCount', gbDoc('opportunities', { groupBy: [{ stage: true }], limit: 5 }, 'groupByDimensionValues totalCount'), { kind: 'aggregate', object: 'opportunity' }));
  c.push(q('aggs.opp.stage.nonexistent', 'an aggregate the object does not have', gbDoc('opportunities', { groupBy: [{ stage: true }] }, 'groupByDimensionValues sumNope'), { kind: 'aggregate' }));
  c.push(q('aggs.opp.stage.sum.on-text', 'an aggregate that does not exist for a text field (sumName)', gbDoc('opportunities', { groupBy: [{ stage: true }] }, 'groupByDimensionValues sumName'), { kind: 'aggregate' }));
  c.push(q('aggs.opp.noagg', 'no aggregate and no dimension selected', gbDoc('opportunities', { groupBy: [{ stage: true }], limit: 5 }, '__typename'), { kind: 'aggregate' }));
  // which aggregates make the full selection of eckProbe and pet fail ("Data validation error."): one request per field, all its aggregates
  for (const [plural, gb] of [['eckProbes', [{ fSelect: true }]], ['pets', [{ species: true }]]]) {
    const names = sdl.get(rootOf(plural).connection).fields.map((x) => x.name).filter((n) => !['edges', 'pageInfo', 'groupByDimensionValues', 'totalCount'].includes(n));
    const bySuffix = new Map();
    for (const n of names) { const m = /^(countUniqueValues|countEmpty|countNotEmpty|percentageEmpty|percentageNotEmpty|min|max|avg|sum)(.+)$/.exec(n); if (m) bySuffix.set(m[2], [...(bySuffix.get(m[2]) ?? []), n]); }
    for (const [suffix, list] of bySuffix) c.push(q(`aggs.field.${plural}.${suffix}`, `${plural} by ${Object.keys(gb[0])[0]}: every aggregate of the field "${suffix}" (${list.length})`, gbDoc(plural, { groupBy: gb, limit: 5 }, `groupByDimensionValues ${list.join(' ')}`), { kind: 'aggregate-by-field', object: plural, field: suffix }));
  }
  c.push(q('aggs.company.employees.minmax', 'company by createdBy.source: min/max/avg/sum of employees (NUMERIC? null column)', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], limit: 20 }, 'groupByDimensionValues minEmployees maxEmployees avgEmployees sumEmployees countEmptyEmployees percentageEmptyEmployees'), { kind: 'aggregate', object: 'company' }));
  c.push(q('aggs.probe.round', 'eckProbe by fSelect: avg/sum of fNumber (floats), min/max of fNumber', gbDoc('eckProbes', { groupBy: [{ fSelect: true }], limit: 20 }, 'groupByDimensionValues avgFNumber sumFNumber minFNumber maxFNumber countUniqueValuesFNumber percentageEmptyFNumber'), { kind: 'aggregate', object: 'eckProbe' }));
  return c;
};

// ---- validation, word for word ------------------------------------------------------------------------------------------------
export const validateCases = () => {
  const c = [];
  const v = (id, title, doc, vars) => c.push({ id: `validate.${id}`, title, doc, ...(vars ? { vars } : {}), tags: { kind: 'validation' } });
  const O = (args, sel = SEL) => gbDoc('opportunities', args, sel);
  const P = (args, sel = SEL) => gbDoc('eckProbes', args, sel);
  v('unknown.field', 'groupBy an unknown field', O({ groupBy: [{ nope: true }] }));
  v('unknown.field.var', 'groupBy an unknown field, as a variable', 'query V($g: [OpportunityGroupByInput!]!) { opportunitiesGroupBy(groupBy: $g) { totalCount groupByDimensionValues } }', { g: [{ nope: true }] });
  v('searchVector', 'groupBy searchVector (a TS_VECTOR)', O({ groupBy: [{ searchVector: true }] }));
  v('fRawJson', 'groupBy fRawJson (RAW_JSON)', P({ groupBy: [{ fRawJson: true }] }));
  v('fRichText', 'groupBy fRichText (RICH_TEXT)', P({ groupBy: [{ fRichText: { markdown: true } }] }));
  v('fFiles', 'groupBy fFiles (FILES)', P({ groupBy: [{ fFiles: true }] }));
  v('fUuid', 'groupBy fUuid (UUID)', P({ groupBy: [{ fUuid: true }] }));
  v('id', 'groupBy id', O({ groupBy: [{ id: true }] }));
  v('position', 'groupBy position (POSITION)', O({ groupBy: [{ position: true }] }));
  v('deletedAt', 'groupBy deletedAt', O({ groupBy: [{ deletedAt: D('DAY') }] }));
  v('empty.list', 'groupBy []', O({ groupBy: [] }));
  v('empty.obj', 'groupBy [{}]', O({ groupBy: [{}] }));
  v('empty.objnotlist', 'groupBy {} (an object, not a list)', O({ groupBy: {} }));
  v('null', 'groupBy null', O({ groupBy: null }));
  v('missing', 'no groupBy argument', '{ opportunitiesGroupBy(limit: 1) { totalCount } }');
  v('two.keys', 'two keys in one grouping object', O({ groupBy: [{ stage: true, name: true }] }));
  v('false', 'groupBy {stage:false}', O({ groupBy: [{ stage: false }] }));
  v('null.val', 'groupBy {stage:null}', O({ groupBy: [{ stage: null }] }));
  v('notbool', 'groupBy {stage:"yes"}', O({ groupBy: [{ stage: 'yes' }] }));
  v('sub.of.scalar', 'a sub-field of a scalar: {stage:{x:true}}', O({ groupBy: [{ stage: { x: true } }] }));
  v('composite.noSub', 'a composite with no sub-field: {amount:{}}', O({ groupBy: [{ amount: {} }] }));
  v('composite.bool', 'a composite as a boolean: {amount:true}', O({ groupBy: [{ amount: true }] }));
  v('composite.unknown.sub', 'a composite with an unknown sub-field', O({ groupBy: [{ amount: { nope: true } }] }));
  v('composite.sub.false', 'a composite sub-field false', O({ groupBy: [{ amount: { currencyCode: false } }] }));
  v('gran.bad', 'granularity HOUR (not in the enum)', O({ groupBy: [{ closeDate: { granularity: new E('HOUR'), timeZone: 'UTC' } }] }));
  v('gran.string', 'granularity "DAY" as a string literal', O({ groupBy: [{ closeDate: { granularity: 'DAY', timeZone: 'UTC' } }] }));
  v('gran.lower', 'granularity day (lower case)', O({ groupBy: [{ closeDate: { granularity: new E('day'), timeZone: 'UTC' } }] }));
  v('gran.var.bad', 'granularity HOUR as a variable', 'query V($g: [OpportunityGroupByInput!]!) { opportunitiesGroupBy(groupBy: $g) { totalCount groupByDimensionValues } }', { g: [{ closeDate: { granularity: 'HOUR', timeZone: 'UTC' } }] });
  v('weekStart.bad', 'weekStartDay WEDNESDAY', O({ groupBy: [{ closeDate: { granularity: new E('WEEK'), timeZone: 'UTC', weekStartDay: new E('WEDNESDAY') } }] }));
  v('tz.number', 'timeZone as a number', O({ groupBy: [{ closeDate: { granularity: new E('DAY'), timeZone: 5 } }] }));
  v('date.on.nondate', 'a granularity on a text field', O({ groupBy: [{ name: { granularity: new E('DAY'), timeZone: 'UTC' } }] }));
  v('order.notgrouped', 'orderBy names a field that is not grouped', O({ groupBy: [{ stage: true }], orderBy: [{ name: ASC }] }));
  v('order.notgrouped.agg', 'orderBy an aggregate that does not exist', O({ groupBy: [{ stage: true }], orderBy: [{ aggregate: { nope: ASC } }] }));
  v('order.unknown', 'orderBy an unknown field', O({ groupBy: [{ stage: true }], orderBy: [{ nope: ASC }] }));
  v('order.badDir', 'orderBy a direction that does not exist', O({ groupBy: [{ stage: true }], orderBy: [{ stage: new E('Sideways') }] }));
  v('order.empty', 'orderBy []', O({ groupBy: [{ stage: true }], orderBy: [] }));
  v('order.date.nogran', 'a date orderBy while the group is by a different granularity', O({ groupBy: [{ closeDate: D('MONTH') }], orderBy: [{ closeDate: { orderBy: ASC, granularity: new E('YEAR') } }] }));
  v('order.date.plain', 'a date orderBy as a plain direction', O({ groupBy: [{ closeDate: D('MONTH') }], orderBy: [{ closeDate: ASC }] }));
  v('order.other.dim', 'orderBy a grouped field of a different dimension (grouped by stage, ordered by createdBy.name)', O({ groupBy: [{ stage: true }], orderBy: [{ createdBy: { name: ASC } }] }));
  v('rel.object', 'a relation asked as an object instead of its id: {owner:{id:true}}', O({ groupBy: [{ owner: { id: true } }] }));
  v('rel.bool', 'a relation as a boolean: {company:true}', O({ groupBy: [{ company: true }] }));
  v('rel.ofrel', 'a relation of a relation: company.accountOwner', O({ groupBy: [{ company: { accountOwner: { name: { firstName: true } } } }] }));
  v('rel.morph', 'a morph relation: fMorphRelation', P({ groupBy: [{ fMorphRelation: true }] }));
  v('ofr.unknown', 'orderByForRecords on an unknown field', O({ groupBy: [{ stage: true }], orderByForRecords: [{ nope: ASC }], limit: 2 }, 'groupByDimensionValues edges { node { id } }'));
  v('ofr.badDir', 'orderByForRecords with a direction that does not exist', O({ groupBy: [{ stage: true }], orderByForRecords: [{ position: new E('Sideways') }], limit: 2 }, 'groupByDimensionValues edges { node { id } }'));
  v('ofr.relation', 'orderByForRecords on a relation sub-field (company.name)', O({ groupBy: [{ stage: true }], orderByForRecords: [{ company: { name: ASC } }], limit: 2 }, 'groupByDimensionValues edges { node { id company { name } } }'));
  v('ofr.noedges', 'orderByForRecords given, no edges selected (is the order still validated?)', O({ groupBy: [{ stage: true }], orderByForRecords: [{ nope: ASC }], limit: 2 }));
  v('view.notuuid', 'viewId not a UUID', O({ groupBy: [{ stage: true }], viewId: 'not-a-uuid' }));
  v('view.null', 'viewId null', O({ groupBy: [{ stage: true }], viewId: null }));
  v('plural.unknown', 'a group-by root field of an object that does not exist', '{ foosGroupBy(groupBy:[{a:true}]) { totalCount } }');
  v('arg.unknown', 'an argument the field does not declare', O({ groupBy: [{ stage: true }], first: 2 }));
  v('arg.dup', 'groupBy given twice', '{ opportunitiesGroupBy(groupBy:[{stage:true}], groupBy:[{name:true}]) { totalCount } }');
  v('sel.unknown', 'a field the answer type does not have', O({ groupBy: [{ stage: true }] }, 'totalCount nope'));
  v('sel.empty', 'groupBy selected with no sub-selection', '{ opportunitiesGroupBy(groupBy:[{stage:true}]) }');
  v('sel.node.unknown', 'a field the record does not have, inside edges{node{...}}', O({ groupBy: [{ stage: true }], limit: 1 }, 'edges { node { id nope } }'));
  v('sel.node.rel.unknown', 'a field the related record does not have', O({ groupBy: [{ stage: true }], limit: 1 }, 'edges { node { id company { nope } } }'));
  v('sel.edges.unknown', 'a field an edge does not have', O({ groupBy: [{ stage: true }], limit: 1 }, 'edges { nope }'));
  v('sel.pageInfo.unknown', 'a field pageInfo does not have', O({ groupBy: [{ stage: true }], limit: 1 }, 'pageInfo { nope }'));
  v('syntax', 'a document that does not parse', '{ opportunitiesGroupBy(groupBy:[{stage:true}] { totalCount } }');
  v('multi.unnest', 'two groupings that each unnest (fMultiSelect and fArray) - repeats two.probe.multi.array', P({ groupBy: [{ fMultiSelect: true }, { fArray: true }] }));
  v('dup.root', 'the same root field twice with different arguments (aliases)', '{ a: opportunitiesGroupBy(groupBy:[{stage:true}], limit:1) { totalCount } b: opportunitiesGroupBy(groupBy:[{name:true}], limit:1) { totalCount } }');
  return c;
};

// ---- the record list against the group's records ------------------------------------------------------------------------------
// every readable scalar and composite of the two objects with every field type (a relation as its foreign key), as the metadata API listed them on 2026-11-22
const ALL_FIELDS = {
  eckProbes: "fNumber deletedAt position updatedAt updatedBy { name source workspaceMemberId context { provider applicationId } } fText fBoolean fRating fEmails { primaryEmail additionalEmails } fPhones { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones } fLinks { primaryLinkLabel primaryLinkUrl secondaryLinks { label url } } fArray fUuid fActor { name source workspaceMemberId context { provider applicationId } } fDate fSelect name id createdAt createdBy { name source workspaceMemberId context { provider applicationId } } fMultiSelect fCurrency { amountMicros currencyCode } fAddress { addressStreet1 addressStreet2 addressCity addressState addressCountry addressPostcode addressLat addressLng } fRichText { blocknote markdown } fRelationId fDateTime fFullName { firstName lastName } fRawJson fOrdSelect fDefText fDefNumber fDefSelect fReqDefText fReqDefNumber",
  pets: "name id createdAt createdBy { name source workspaceMemberId context { provider applicationId } } deletedAt position updatedAt updatedBy { name source workspaceMemberId context { provider applicationId } } species traits comments age location { addressStreet1 addressStreet2 addressCity addressState addressCountry addressPostcode addressLat addressLng } vetPhone { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones } vetEmail { primaryEmail additionalEmails } birthday isGoodWithKids pictures { primaryLinkLabel primaryLinkUrl secondaryLinks { label url } } averageCostOfKibblePerMonth { amountMicros currencyCode } makesOwnerThinkOf { firstName lastName } soundSwag bio interestingFacts extraData",
};
export const relateCases = () => {
  const c = [];
  const sels = {
    // the exact selection of the board (from the corpus document), then every field of the object
    opportunities: 'id name stage position closeDate companyId pointOfContactId ownerId createdAt updatedAt deletedAt amount { amountMicros currencyCode } createdBy { source workspaceMemberId name context { provider applicationId } } company { id name domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url } } } pointOfContact { id name { firstName lastName } avatarFile { fileId label extension url } } owner { id name { firstName lastName } avatarUrl }',
    tasks: 'id title status position dueAt createdAt updatedAt deletedAt assigneeId createdBy { source workspaceMemberId name } assignee { id name { firstName lastName } avatarUrl }',
  };
  Object.assign(sels, ALL_FIELDS);
  const pairs = [
    ['opportunities', [{ stage: true }], { stage: { eq: new E('MEETING') } }, 'MEETING', [{ position: ASC }], 12],
    ['tasks', [{ status: true }], { status: { eq: new E('DONE') } }, 'DONE', [{ position: ASC }], 12],
    ['eckProbes', [{ fSelect: true }], { fSelect: { eq: new E('TWO') } }, 'TWO', [{ position: ASC }], 12],
    ['eckProbes', [{ fSelect: true }], { fSelect: { is: new E('NULL') } }, null, [{ position: ASC }], 12],
    ['pets', [{ species: true }], { species: { eq: new E('DOG') } }, 'DOG', [{ position: ASC }], 12],
  ];
  pairs.forEach(([plural, gb, filter, val, order, n], i) => {
    if (!sels[plural]) return;
    const tag = `${plural}${val === null ? '.null' : ''}`;
    c.push(q(`relate.${tag}.list`, `${plural}: the list read of the group's first records (the same filter and order, first:10)`, `{ ${plural}(filter: ${gqlLit(filter)}, orderBy: [{position: AscNullsFirst}], first: 10) { totalCount edges { cursor node { ${sels[plural]} } } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } } }`, { kind: 'list-vs-group', object: plural }));
    c.push(q(`relate.${tag}.group`, `${plural}: the same selection inside the group`, gbDoc(plural, { groupBy: gb, filter, orderByForRecords: order, limit: 5 }, `groupByDimensionValues totalCount edges { cursor node { ${sels[plural]} } } pageInfo { hasNextPage hasPreviousPage startCursor endCursor }`), { kind: 'list-vs-group', object: plural }));
  });
  return c;
};

// ---- who may ---------------------------------------------------------------------------------------------------------------------
export const whoCases = () => {
  const c = [];
  const w = (id, title, doc, tags = {}) => c.push({ id: `who.${id}`, title, doc, tags: { kind: 'who', ...tags } });
  // the object a caller may read, with the board's two shapes
  w('opp.records', 'opportunities: the board query (records) - an object every caller may read', gbDoc('opportunities', { groupBy: [{ stage: true }], orderByForRecords: [{ position: ASC }], limit: 5 }, 'groupByDimensionValues edges { node { id name stage } } pageInfo { hasNextPage }'));
  w('opp.aggs', 'opportunities: the figure on top of a column', gbDoc('opportunities', { groupBy: [{ stage: true }], limit: 5 }, 'groupByDimensionValues sumAmountAmountMicros totalCount'));
  w('opp.owner', 'opportunities grouped through owner (a workspaceMember: gated for some roles)', gbDoc('opportunities', { groupBy: [{ owner: { name: { firstName: true } } }], limit: 5 }));
  w('opp.ownerId', 'opportunities grouped by ownerId', gbDoc('opportunities', { groupBy: [{ ownerId: true }], limit: 5 }));
  w('opp.owner.node', 'opportunities: records with the owner selected', gbDoc('opportunities', { groupBy: [{ stage: true }], limit: 2 }, 'groupByDimensionValues edges { node { id owner { id name { firstName } } } }'));
  w('wm.groupby', 'workspaceMembers grouped by createdBy.source (a gated object)', gbDoc('workspaceMembers', { groupBy: [{ createdBy: { source: true } }], limit: 5 }));
  w('task.records', 'tasks: board query', gbDoc('tasks', { groupBy: [{ status: true }], orderByForRecords: [{ position: ASC }], limit: 3 }, 'groupByDimensionValues edges { node { id title status assignee { id } } }'));
  w('rocket.groupby', 'rockets (nothing for the demo user)', gbDoc('rockets', { groupBy: [{ name: true }], limit: 3 }));
  w('pet.groupby', 'pets (read-only for the demo user)', gbDoc('pets', { groupBy: [{ species: true }], limit: 3 }));
  w('wf.groupby', 'workflowRuns grouped by status (a gated object)', gbDoc('workflowRuns', { groupBy: [{ status: true }], limit: 3 }));
  w('agentTurn.groupby', 'agentTurns (denied to every caller)', gbDoc('agentTurns', { groupBy: [{ createdAt: D('DAY') }], limit: 3 }));
  // the restricted fields: company.linkedinLink (the demo user cannot read), person.jobTitle (can read, cannot update)
  const L1 = { linkedinLink: { primaryLinkUrl: true } };
  w('company.linkedin.group', 'company grouped by linkedinLink.primaryLinkUrl', gbDoc('companies', { groupBy: [L1], limit: 2 }));
  w('company.linkedin.agg', 'company grouped by createdBy.source: an aggregate ON the unreadable field (countNotEmptyLinkedinLink)', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], limit: 2 }, 'groupByDimensionValues countNotEmptyLinkedinLink'));
  w('company.linkedin.agg2', 'company: more aggregates ON the unreadable field', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], limit: 2 }, 'groupByDimensionValues countUniqueValuesLinkedinLink percentageEmptyLinkedinLink'));
  w('company.linkedin.node', 'company grouped by createdBy.source: the unreadable field selected in the records', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], limit: 2 }, 'groupByDimensionValues edges { node { id name linkedinLink { primaryLinkUrl } } }'));
  w('company.linkedin.node.ok', 'the same records without the unreadable field (control)', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], limit: 2 }, 'groupByDimensionValues edges { node { id name } }'));
  w('company.linkedin.filter', 'company grouped by createdBy.source with a filter on the unreadable field', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], filter: { linkedinLink: { primaryLinkUrl: { like: '%a%' } } }, limit: 2 }));
  w('company.linkedin.order', 'company grouped by createdBy.source ordered by the unreadable field', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], orderBy: [{ linkedinLink: { primaryLinkUrl: ASC } }], limit: 2 }));
  w('company.linkedin.ofr', 'company: orderByForRecords on the unreadable field', gbDoc('companies', { groupBy: [{ createdBy: { source: true } }], orderByForRecords: [{ linkedinLink: { primaryLinkUrl: ASC } }], limit: 2 }, 'groupByDimensionValues edges { node { id } }'));
  w('company.linkedin.notgrouped', 'company: the unreadable field named only in an order that groups by it nowhere', gbDoc('companies', { groupBy: [{ name: true }], orderBy: [{ linkedinLink: { primaryLinkUrl: ASC } }], limit: 2 }));
  w('person.company.linkedin', 'person grouped by company.linkedinLink.primaryLinkUrl (through a relation to the object with the unreadable field)', gbDoc('people', { groupBy: [{ company: { linkedinLink: { primaryLinkUrl: true } } }], limit: 2 }));
  w('opp.company.linkedin', 'opportunity grouped by company.linkedinLink.primaryLinkUrl', gbDoc('opportunities', { groupBy: [{ company: { linkedinLink: { primaryLinkUrl: true } } }], limit: 2 }));
  w('opp.company.node.linkedin', 'opportunity records selecting company { linkedinLink }', gbDoc('opportunities', { groupBy: [{ stage: true }], limit: 1 }, 'groupByDimensionValues edges { node { id company { id linkedinLink { primaryLinkUrl } } } }'));
  w('opp.company.name', 'opportunity grouped by company.name (the allowed field of the same related object)', gbDoc('opportunities', { groupBy: [{ company: { name: true } }], limit: 2 }));
  w('person.jobTitle.group', 'person grouped by jobTitle (can read, cannot update)', gbDoc('people', { groupBy: [{ jobTitle: true }], limit: 2 }));
  w('person.jobTitle.node', 'person records selecting jobTitle', gbDoc('people', { groupBy: [{ createdBy: { source: true } }], limit: 1 }, 'groupByDimensionValues edges { node { id jobTitle } }'));
  // the callers' own view of a view-scoped grouping: viewId
  const av = viewIds().find((v) => v.name === 'Assigned to Me');
  if (av) {
    w('view.tasks.assigned', 'tasks grouped by status with the viewId of "Assigned to Me" (a view filtered by "the current workspace member")', gbDoc('tasks', { groupBy: [{ status: true }], viewId: av.id, limit: 5 }));
    w('view.tasks.control', 'the same without a viewId (the control)', gbDoc('tasks', { groupBy: [{ status: true }], limit: 5 }));
    w('view.tasks.assigned.records', 'tasks with the viewId: the records of the groups', gbDoc('tasks', { groupBy: [{ status: true }], viewId: av.id, orderByForRecords: [{ position: ASC }], limit: 5 }, 'groupByDimensionValues totalCount edges { node { id assigneeId } }'));
    w('view.tasks.assigned.filter', 'tasks with the viewId and an explicit filter (are they combined?)', gbDoc('tasks', { groupBy: [{ status: true }], viewId: av.id, filter: { status: { eq: new E('TODO') } }, limit: 5 }));
  }
  w('dow', 'opportunities by closeDate DAY_OF_THE_WEEK: does the caller (workspace member settings) change the day?', gbDoc('opportunities', { groupBy: [{ closeDate: D('DAY_OF_THE_WEEK') }], limit: 10 }));
  w('day.berlin', 'opportunities by closeDate DAY, Europe/Berlin: the same for every caller?', gbDoc('opportunities', { groupBy: [{ closeDate: D('DAY', 'Europe/Berlin') }], limit: 5 }));
  // the same through REST for one object of each class
  c.push({ id: 'who.rest.opp.groupby', title: 'REST group-by of opportunities', rest: `/opportunities/groupBy?group_by=${encodeURIComponent(JSON.stringify([{ stage: true }]))}&limit=3`, tags: { kind: 'who' } });
  c.push({ id: 'who.rest.rocket.groupby', title: 'REST group-by of rockets', rest: `/rockets/groupBy?group_by=${encodeURIComponent(JSON.stringify([{ name: true }]))}&limit=3`, tags: { kind: 'who' } });
  return c;
};

// ---- REST ---------------------------------------------------------------------------------------------------------------------
export const restCases = () => {
  const c = [];
  const enc = encodeURIComponent;
  const r = (id, title, qs) => c.push({ id: `rest.${id}`, title, rest: `/opportunities/groupBy${qs}`, tags: { kind: 'rest' } });
  const G = enc(JSON.stringify([{ stage: true }]));
  r('plain', 'REST group-by: group_by only', `?group_by=${G}`);
  r('limit', 'REST: limit 2', `?group_by=${G}&limit=2`);
  r('limit.bad', 'REST: limit abc', `?group_by=${G}&limit=abc`);
  r('limit.neg', 'REST: limit -1', `?group_by=${G}&limit=-1`);
  r('limit.zero', 'REST: limit 0', `?group_by=${G}&limit=0`);
  r('records', 'REST: include_records_sample=true', `?group_by=${G}&include_records_sample=true&limit=2`);
  r('records.order', 'REST: include_records_sample with order_by_for_records', `?group_by=${G}&include_records_sample=true&limit=2&order_by_for_records=${enc(JSON.stringify([{ position: 'AscNullsFirst' }]))}`);
  r('aggregate', 'REST: aggregate=...', `?group_by=${G}&aggregate=${enc(JSON.stringify(['sumAmountAmountMicros', 'totalCount']))}`);
  r('aggregate.obj', 'REST: aggregate as an object', `?group_by=${G}&aggregate=${enc(JSON.stringify({ sumAmountAmountMicros: true }))}`);
  r('order', 'REST: order_by an aggregate', `?group_by=${G}&order_by=${enc(JSON.stringify([{ aggregate: { totalCount: 'DescNullsLast' } }]))}`);
  r('filter', 'REST: filter in the REST syntax', `?group_by=${G}&filter=stage[in]:[NEW,MEETING]`);
  r('nogroup', 'REST: no group_by', '');
  r('badjson', 'REST: group_by not JSON', '?group_by=stage');
  r('unknown', 'REST: group_by an unknown field', `?group_by=${enc(JSON.stringify([{ nope: true }]))}`);
  r('date', 'REST: a date granularity with no time zone', `?group_by=${enc(JSON.stringify([{ closeDate: { granularity: 'DAY' } }]))}`);
  r('date.tz', 'REST: a date granularity with a time zone', `?group_by=${enc(JSON.stringify([{ closeDate: { granularity: 'MONTH', timeZone: 'UTC' } }]))}&limit=3`);
  return c;
};
