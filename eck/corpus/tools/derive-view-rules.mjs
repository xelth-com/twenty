// WP-064 stage 1: derives `compat/view-rules.json` - what the reference ANSWERS when a view is written - from the recordings of
// `contract/v2.59.3/view-writes/` (WP-064a, `docs/upstream/14-view-writes-observed.md`), the way `derive-enforcement.mjs` derives the
// enforcement table of `crm-perm`. The crate `crm-views` reads the file and holds no message, operand, fill-in or hash in code.
//
//   node eck/corpus/tools/derive-view-rules.mjs [--write] [--check] [--print]
//
// --write  writes the file; --check  exits 1 if the committed file differs from what the recordings give; without either it prints a summary.
//
// Offline: committed files only. Where a recording does not settle something the script writes nothing for it (the rule then says
// `unsupported`); where two recordings disagree it stops with a message: a rule is never guessed.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CORPUS_DIR } from './lib.mjs';
import { REC, readJson, replay, corpusCases, indexCases, jsonbOrder, documents, documentHead } from './view-rules-lib.mjs';

const WRITE = process.argv.includes('--write');
const CHECK = process.argv.includes('--check');
const OUT = path.join(ECK, 'compat', 'view-rules.json');

const { cases } = replay();
const by = new Map(cases.map((c) => [c.case, c]));
const need = (id) => { const c = by.get(id); if (!c) throw new Error(`recording ${id} is missing`); return c; };
const errorOf = (id) => { const c = need(id); const e = c.body?.errors?.[0]; if (!e) throw new Error(`${id} was not refused`); return { c, e }; };
const fail = (m) => { throw new Error(m); };

// ---- the schema: input types, enums, the mutations -------------------------------------------------------------------------------
const schema = readJson(path.join(REC, 'schema', 'view-schema.json'));
const lower = (s) => s[0].toLowerCase() + s.slice(1);
const FRONTEND = schema.frontendMutations.map(lower);
const OTHER = schema.otherMutations.map(lower);
if (FRONTEND.length !== 17 || OTHER.length !== 16) fail('the schema does not list 17 + 16 mutations');
const types = {};
const enums = {};
for (const [name, t] of Object.entries(schema.types)) {
  if (t.kind === 'INPUT_OBJECT') types[name] = t.inputFields.map((f) => ({ name: f.name, type: f.type, default: f.default }));
  if (t.kind === 'ENUM') enums[name] = t.values;
}
const mutations = {};
for (const m of schema.mutations) {
  if (!FRONTEND.includes(m.name)) continue;
  mutations[m.name] = { args: m.args.map((a) => { const [n, t] = a.split(': '); return { name: n, type: t }; }), returns: m.returns };
}

// what each mutation is: the kind of row, create / update / destroy, plural
const KIND = { View: 'view', ViewField: 'viewField', ViewFilter: 'viewFilter', ViewFilterGroup: 'viewFilterGroup', ViewSort: 'viewSort', ViewGroup: 'viewGroup' };
for (const name of FRONTEND) {
  const m = name.match(/^(create|update|destroy)(Many)?(View(?:Field|Filter|FilterGroup|Sort|Group)?)s?$/);
  if (!m) fail(`unexpected mutation ${name}`);
  const kindName = m[3] === 'ViewFields' ? 'ViewField' : m[3];
  mutations[name].verb = m[1];
  mutations[name].plural = Boolean(m[2]);
  mutations[name].kind = KIND[kindName] ?? KIND[kindName.replace(/s$/, '')] ?? fail(`no kind for ${name}`);
}

// ---- the documents the recordings show (WP-064 stage 3, part B) ----------------------------------------------------------------------------
// The native route serves a view mutation only in the shape its recorded documents have: the operation's variable definitions (names
// and types, in order) and the root field's arguments, each bound to the variable of its name. Every recorded document of one mutation
// must have the same shape, or the derivation stops; a document that is not one mutation operation with one plain root field of the
// seventeen is not a shape of any of them. A mutation with no recorded document gets none, and the route refuses it by name.
{
  const shapes = {};
  for (const d of documents()) {
    let head;
    try { head = documentHead(d.query); } catch (e) { fail(`${d.file}: the recorded document cannot be read: ${e.message}`); }
    const ops = head.operations.filter((o) => o.kind === 'mutation');
    const roots = ops.flatMap((o) => o.roots.filter((r) => r.field && FRONTEND.includes(r.field)));
    if (!roots.length) continue;
    if (head.operations.length !== 1 || ops.length !== 1) fail(`${d.file}: a view mutation in a document of ${head.operations.length} operations`);
    const [op] = ops;
    if (op.roots.length !== 1) fail(`${d.file}: a view mutation beside other root selections`);
    const [root] = op.roots;
    if (root.alias || root.directives || op.directives) fail(`${d.file}: a view mutation with an alias or a directive`);
    if (op.variables.some((v) => v.default || v.directives)) fail(`${d.file}: a variable with a default or a directive`);
    for (const a of root.arguments) if (a.value.variable !== a.name) fail(`${d.file}: ${root.field}(${a.name}:) is not bound to $${a.name}`);
    const shape = { variables: op.variables.map((v) => ({ name: v.name, type: v.type })), arguments: root.arguments.map((a) => a.name) };
    if (shape.variables.map((v) => v.name).join() !== shape.arguments.join()) fail(`${d.file}: the variables of ${root.field} are not its arguments`);
    const seen = shapes[root.field];
    if (!seen) shapes[root.field] = { shape, n: 1 };
    else if (JSON.stringify(seen.shape) !== JSON.stringify(shape)) fail(`${d.file}: ${root.field} is recorded in two shapes`);
    else seen.n++;
  }
  for (const name of FRONTEND) if (shapes[name]) mutations[name].document = shapes[name].shape;
}

// ---- the fill-ins: what the server puts in for a value left out (the `*-minimal` / `-no-ids` lives) -----------------------------------
const rootOf = (c) => Object.values(c.body.data)[0];
const SERVER = { id: '$id', universalIdentifier: '$id', applicationId: '$application', createdAt: '$now', updatedAt: '$now', createdByUserWorkspaceId: '$caller' };
const fillinFrom = (caseId, pick) => {
  const c = need(caseId);
  const input = c.variables.input ?? c.variables.inputs[0];
  const answer = pick(c);
  const out = {};
  for (const [k, v] of Object.entries(answer)) {
    if (k === '__typename' || k in input || Array.isArray(v) || k === 'viewId' || k === 'viewFieldGroupId') continue;
    out[k] = k in SERVER ? SERVER[k] : v;
  }
  return out;
};
const fillins = {
  view: fillinFrom('M.life.createView-minimal', (c) => rootOf(c)),
  viewField: fillinFrom('M.life.createViewField-minimal', (c) => rootOf(c)),
  viewSort: fillinFrom('M.life.createViewSort-minimal', (c) => rootOf(c)),
  viewFilter: fillinFrom('M.life.createViewFilter-minimal', (c) => rootOf(c)),
  viewFilterGroup: fillinFrom('M.life.createViewFilterGroup-minimal', (c) => rootOf(c)),
  viewGroup: fillinFrom('M.life.createViewGroup', (c) => rootOf(c)),
};
// the viewField of a many-create without ids must give the same fill-ins as the single one
{
  const many = fillinFrom('M.life.createManyViewFields-no-ids', (c) => rootOf(c)[0]);
  for (const [k, v] of Object.entries(many)) if (k in fillins.viewField && JSON.stringify(fillins.viewField[k]) !== JSON.stringify(v)) fail(`fill-in ${k} of a view field differs between createViewField and createManyViewFields`);
}
// the operand of a filter depends on the field type: the key is set by the rule, not here
fillins.viewFilter.operand = '$operand-default';
// the flat row of an event carries keys the GraphQL answer has not: constant ones are fill-ins as well
const eventRows = [];
for (const f of ['V.stream.member.json', 'V.stream.demo.json', 'V.stream.admin.json']) {
  const j = readJson(path.join(REC, 'events', f));
  for (const fr of j.frames) for (const e of fr.data?.data?.onEventSubscription?.metadataEvents ?? []) eventRows.push(e);
}
const flatKeys = {};
const flatConst = {};
for (const e of eventRows) {
  const row = e.properties.after ?? e.properties.before;
  if (!row) continue;
  const k = e.metadataName;
  flatKeys[k] = flatKeys[k] ?? new Set();
  for (const key of Object.keys(row)) flatKeys[k].add(key);
  if (e.type === 'CREATED') {
    flatConst[k] = flatConst[k] ?? {};
    for (const [key, v] of Object.entries(row)) {
      const seen = flatConst[k][key];
      if (seen === undefined) flatConst[k][key] = { v, same: true };
      else if (JSON.stringify(seen.v) !== JSON.stringify(v)) seen.same = false;
    }
  }
}
const flatKeysOut = {};
for (const k of Object.keys(flatKeys)) flatKeysOut[k] = [...flatKeys[k]].sort();
// the keys of the flat row that the GraphQL answer of the frontend does not select: what the present import does not have
const graphqlKeys = {
  view: Object.keys(rootOf(need('M.life.createView-minimal'))),
  viewField: Object.keys(rootOf(need('M.life.createViewField-minimal'))),
  viewSort: Object.keys(rootOf(need('M.life.createViewSort-minimal'))),
  viewFilter: Object.keys(rootOf(need('M.life.createViewFilter-minimal'))),
  viewFilterGroup: Object.keys(rootOf(need('M.life.createViewFilterGroup-minimal'))),
  viewGroup: Object.keys(rootOf(need('M.life.createViewGroup'))),
};
const notInImport = {};
for (const k of Object.keys(graphqlKeys)) notInImport[k] = flatKeysOut[k].filter((x) => !graphqlKeys[k].includes(x));
// of those, the ones that are the same in every CREATED event are fill-ins (the others are the server's ids and times, or come from the input)
const flatFillins = {};
for (const k of Object.keys(graphqlKeys)) {
  flatFillins[k] = {};
  for (const key of notInImport[k]) {
    const s = flatConst[k]?.[key];
    if (key === 'workspaceId') flatFillins[k][key] = '$workspace';
    else if (key === 'applicationId') flatFillins[k][key] = '$application';
    // a filter group's universalIdentifier is its own id (3 of 3 recorded CREATED events: V.tbl.group*, ...); every other kind's is made apart
    else if (key === 'universalIdentifier') flatFillins[k][key] = k === 'viewFilterGroup' ? '$row-id' : '$id';
    else if (['createdAt', 'updatedAt', 'deletedAt'].includes(key)) continue;
    else if (s?.same) flatFillins[k][key] = s.v;
  }
}

// ---- the numbers the reference checks ----------------------------------------------------------------------------------------------------
const limits = {};
{
  const g = errorOf('M.probe.updateView.groupLoadLimit-negative').e.message.match(/expected one of ([\d, ]+)$/);
  limits.groupLoadLimit = g[1].split(', ').map(Number);
  const w = errorOf('M.probe.updateView.kanbanColumnWidth-zero').e.message.match(/less than (\d+)$/);
  limits.kanbanColumnWidthMin = Number(w[1]);
}

// ---- refusals: verbatim from a named recording, with the variable parts as {placeholders} ---------------------------------------------
const tpl = (text, params, lenient = false) => {
  let s = String(text);
  for (const [name, value] of Object.entries(params).sort((a, b) => String(b[1]).length - String(a[1]).length)) {
    const v = String(value);
    if (!s.includes(v)) { if (lenient) continue; fail(`placeholder ${name}=${v} not in "${s}"`); }
    s = s.split(v).join(`{${name}}`);
  }
  return s;
};
const refusals = {};
// plain: one error, HTTP status as recorded
const plain = (key, caseId, params = {}) => {
  const { c, e } = errorOf(caseId);
  const x = e.extensions;
  refusals[key] = {
    form: c.status === 400 ? 'http400' : 'resolver',
    status: c.status,
    case: caseId,
    message: tpl(e.message, params),
    code: x.code,
    ...(x.subCode ? { subCode: x.subCode } : {}),
    userFriendlyMessage: tpl(x.userFriendlyMessage, params, true),
    ...(c.status === 400 && 'value' in x ? { carriesValue: true } : {}),
  };
};
// GraphQL coercion (HTTP 400, no data)
plain('coerce.required', 'M.probe.createView.missing-name', { name: 'name', type: 'String!' });
plain('coerce.string', 'M.probe.createView.name-number', { value: '5' });
plain('coerce.boolean', 'M.probe.updateView.isCompact-string', { value: '"yes"' });
plain('coerce.float', 'M.probe.updateView.position-string', { value: '"first"' });
plain('coerce.int', 'M.probe.updateView.groupLoadLimit-float', { value: '2.5' });
plain('coerce.uuid', 'M.probe.createView.object-not-uuid', { value: 'not-a-uuid' });
plain('coerce.enum', 'M.probe.createView.bad-type', { value: 'BOARD', enum: 'ViewType' });
plain('coerce.enum-suggest', 'M.probe.createViewFilterGroup.bad-operator', { value: 'XOR', enum: 'ViewFilterGroupLogicalOperator', list: '"OR" or "NOT"' });
plain('coerce.unknown-field', 'M.probe.createView.unknown-input-field', { name: 'foo', type: 'CreateViewInput' });
plain('coerce.null', 'M.probe.createViewFilter.is-empty-null-value', { type: 'JSON!' });
// the resolver (HTTP 200, data null)
plain('not-found.view.update', 'M.probe.updateView.unknown-id');
plain('not-found.view.destroy', 'M.probe.destroyView.unknown-id');
plain('not-found.view-field.update', 'M.probe.updateViewField.unknown-id');
plain('not-found.view-field.destroy', 'M.probe.destroyViewField.unknown-id');
plain('not-found.view-filter.update', 'M.probe.updateViewFilter.unknown-id');
plain('not-found.view-filter.destroy', 'M.probe.destroyViewFilter.unknown-id');
plain('not-found.view-filter-group', 'M.probe.updateViewFilterGroup.unknown-id');
plain('not-found.view-sort', 'M.probe.updateViewSort.unknown-id');
plain('not-found.view-group.update', 'M.probe.updateManyViewGroups.valid-and-unknown');
plain('not-found.relation', 'M.probe.createViewField.unknown-view', { arg: 'viewId', entity: 'view' });
plain('bad-input.name-empty', 'M.probe.updateView.name-empty');
plain('bad-input.column-width', 'M.probe.updateView.kanbanColumnWidth-zero', { min: '150' });
plain('bad-input.group-load-limit', 'M.probe.updateView.groupLoadLimit-negative', { value: '-1', allowed: '8, 25, 50, 100' });
plain('bad-input.not-grouped', 'M.probe.createViewGroup.on-table');
plain('forbidden.create-workspace-view', 'W.t.own.guest.workspace.createView');
plain('forbidden.modify-view', 'W.guest.admin-workspace.rename');
// the rest of the "not found" of a single entity (same words recorded for destroy and update of these)
for (const [a, b] of [['not-found.view-filter-group', 'M.probe.destroyViewFilterGroup.unknown-id'], ['not-found.view-sort', 'M.probe.destroyViewSort.unknown-id']]) {
  const { e } = errorOf(b);
  if (e.message !== refusals[a].message) fail(`${a}: update and destroy say different words`);
}

// METADATA_VALIDATION_FAILED: the inner errors, by name; the headline of each mutation; the keys that name the row
const inner = {};
const mvf = (key, caseId, metadataName, index, params = {}) => {
  const { e } = errorOf(caseId);
  const entry = e.extensions.errors[metadataName]?.[0];
  const q = entry?.errors?.[index];
  if (!q) fail(`${caseId}: no inner error ${metadataName}[${index}]`);
  inner[key] = { metadataName, case: caseId, code: q.code, message: tpl(q.message, params), userFriendlyMessage: q.userFriendlyMessage === undefined ? null : tpl(q.userFriendlyMessage, params, true), ...('value' in q ? { carriesValue: true } : {}) };
};
mvf('view.kanban-needs-group-by', 'M.probe.createView.kanban-no-groupby', 'view', 0);
mvf('view.kanban-group-by-type', 'M.probe.createView.kanban-groupby-text', 'view', 0);
mvf('view.group-by-other-object', 'M.probe.updateView.groupby-other-object', 'view', 0);
mvf('view-field.group-of-other-view', 'M2.updateViewField.group-of-other-view', 'viewField', 0);
mvf('view-filter.other-object-field', 'M.probe.createViewFilter.other-object-field', 'viewFilter', 0);
mvf('view-filter.group-of-other-view', 'M.probe.createViewFilter.group-of-other-view', 'viewFilter', 0);
mvf('view-filter-group.parent-of-other-view', 'M.probe.createViewFilterGroup.parent-in-other-view', 'viewFilterGroup', 0);
mvf('view-group.view-not-found', 'M.probe.createView.kanban-groupby-text', 'viewGroup', 0);
mvf('view.index-reserved', 'M.probe.createView.second-index', 'view', 0);
mvf('view.index-exists', 'M.probe.createView.second-index', 'view', 1);
mvf('view-field.exists', 'M.probe.createManyViewFields.same-field-twice', 'viewField', 0);
mvf('view-field.label-lowest', 'M2.label.update-move-up', 'viewField', 0);
mvf('view-field.label-visible', 'M2.label.update-hide', 'viewField', 0);
mvf('view-field.below-label', 'M2.createViewField.position-negative', 'viewField', 0);
mvf('view-field.label-extra-column', 'M.probe.createViewField.same-field-noncanonical', 'viewField', 0);
mvf('view-field.lookup-not-many-to-one', 'M.probe.createViewField.lookup-of-non-relation', 'viewField', 0);
mvf('view-field.label-too-long', 'N.field.label-long', 'viewField', 0, { max: '63' });
mvf('view-field.label-deleted', 'N.field.destroy-first', 'viewField', 0);
mvf('view-field.target-canonical', 'N.field.lookup-target-no-relation', 'viewField', 0);
mvf('view-field.target-other-object', 'N.field.lookup-target-other-object', 'viewField', 0);
mvf('view-sort.target-other-object', 'N.sort.target-other-object', 'viewSort', 0);
mvf('view-sort.target-not-many-to-one', 'N.sort.target-no-relation', 'viewSort', 0);
mvf('view-filter.target-other-object', 'N.flt.target-other-object', 'viewFilter', 0);
mvf('view-filter.target-no-relation', 'N.flt.target-no-relation', 'viewFilter', 0);
mvf('view-sort.exists', 'M.probe.createViewSort.same-field-twice', 'viewSort', 0);
mvf('view-sort.direction-required', 'M.probe.updateViewSort.direction-null', 'viewSort', 0);
mvf('view-filter.operand-unsupported', 'M.probe.createViewFilter.contains-on-boolean', 'viewFilter', 0, { operand: 'CONTAINS', type: 'BOOLEAN', supported: 'IS' });
mvf('view-filter.value-invalid', 'M.probe.createViewFilter.is-on-date-with-text', 'viewFilter', 0, { value: '"tomorrow-ish"', operand: 'IS', type: 'DATE_TIME', expected: 'Expected an ISO date or date time' });
mvf('view-filter-group.own-parent', 'M.probe.updateViewFilterGroup.parent-is-self', 'viewFilterGroup', 0);
// "Operand "X" is not supported on field type "Y". Supported operands: A, B." and the value messages: the pieces after the type
const headlines = {};
const PRIVATE_CODE = 'PRIVATABLE_ENTITY_NOT_FOUND';
const privateSeen = new Set();
{
  const { e } = errorOf('W.member.admin-unlisted.rename');
  mvf('private.not-found', 'W.member.admin-unlisted.rename', 'view', 0, { name: 'view', uid: e.extensions.errors.view[0].flatEntityMinimalInformation.universalIdentifier });
}
const fmiKeys = {};
const summaryOf = {};
for (const c of cases) {
  const e = c.body?.errors?.[0];
  if (e?.extensions?.code !== 'METADATA_VALIDATION_FAILED') continue;
  const h = e.message;
  if (headlines[c.op] !== undefined && headlines[c.op] !== h) fail(`${c.op}: two headlines`);
  headlines[c.op] = h;
  for (const [name, list] of Object.entries(e.extensions.errors)) {
    for (const r of list) {
      if (r.errors.some((x) => x.code === PRIVATE_CODE)) {
        // the private rows of someone else: an entry of its own shape (no status, the identifier alone)
        if (r.errors.length !== 1 || Object.keys(r).join() !== 'type,metadataName,errors,flatEntityMinimalInformation' || Object.keys(r.flatEntityMinimalInformation).join() !== 'universalIdentifier') fail(`${c.case}: a private entry of another shape`);
        privateSeen.add(c.op);
        continue;
      }
      const keys = Object.keys(r.flatEntityMinimalInformation);
      if (fmiKeys[name] && JSON.stringify(fmiKeys[name]) !== JSON.stringify(keys)) fail(`${name}: two shapes of flatEntityMinimalInformation`);
      fmiKeys[name] = keys;
      // a refused delete says no status (N.field.destroy-first): the rule writes none for `delete`
      if (r.type === 'delete' ? 'status' in r : r.status !== 'fail') fail(`${c.case}: unexpected status of an inner entry`);
    }
  }
  const total = Object.values(e.extensions.errors).reduce((n, l) => n + l.length, 0);
  if (e.extensions.summary.totalErrors !== total) fail(`${c.case}: summary.totalErrors is not the number of entries`);
  // userFriendlyMessage of the whole: the first inner message, or "Many validation errors" when entries of more than one row failed
  const names = Object.keys(e.extensions.errors);
  const first = e.extensions.errors[names[0]][0].errors[0].userFriendlyMessage;
  summaryOf[c.case] = total > 1 ? 'many' : 'first';
  if (total > 1 && e.extensions.userFriendlyMessage !== 'Many validation errors') fail(`${c.case}: expected "Many validation errors"`);
  if (total === 1 && e.extensions.userFriendlyMessage !== first) fail(`${c.case}: userFriendlyMessage is not the first inner message`);
  if (e.extensions.message !== `Validation failed for ${names.map((n) => `${e.extensions.errors[n].length} ${n}`).join(', ')}`) fail(`${c.case}: extensions.message does not follow the entries`);
}
const validation = { headlines, flatEntityMinimalInformationKeys: fmiKeys, manyMessage: 'Many validation errors' };

// ---- filters: which operands a field type takes, the default operand, the checks of the value ----------------------------------------------
const objectsOf = () => {
  const text = fs.readFileSync(path.join(CORPUS_DIR, '01-navigation.jsonl'), 'utf8');
  for (const line of text.split('\n')) {
    if (!line.includes('"ObjectMetadataItems"')) continue;
    const r = JSON.parse(line);
    if (r.request.body?.operationName === 'ObjectMetadataItems') return r.response.body.data.objects.edges.map((e) => e.node);
  }
  return fail('no ObjectMetadataItems in the corpus');
};
const FIELDS = new Map();
for (const o of objectsOf()) for (const f of o.fieldsList) FIELDS.set(f.id, f);
const operands = {};
const operandDefault = {};
const observed = {};
const kindOf = (v) => (v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v);
for (const c of cases) {
  if (!['CreateViewFilter', 'UpdateViewFilter'].includes(c.op) || c.caller !== 'admin') continue;
  const input = c.variables.input;
  const u = input.update ?? input;
  const stored = c.before?.rows[input.id];
  // a filter on a field of the related record compares that field
  const target = u.relationTargetFieldMetadataId === undefined ? stored?.relationTargetFieldMetadataId : u.relationTargetFieldMetadataId;
  const fid = target ?? input.fieldMetadataId ?? u.fieldMetadataId ?? stored?.fieldMetadataId;
  const f = FIELDS.get(fid);
  if (!f || c.status === 400) continue;
  const e = c.body?.errors?.[0];
  const m = e?.extensions?.code === 'METADATA_VALIDATION_FAILED' ? e.extensions.errors.viewFilter?.[0]?.errors?.[0]?.message : null;
  const sup = m?.match(/^Operand "(\w+)" is not supported on field type "(\w+)"\. Supported operands: ([\w, ]+)\.$/);
  if (sup) {
    if (sup[2] !== f.type) fail(`${c.case}: type in the message differs from the field's`);
    const list = sup[3].split(', ');
    if (operands[f.type] && JSON.stringify(operands[f.type]) !== JSON.stringify(list)) fail(`${f.type}: two lists of supported operands`);
    operands[f.type] = list;
    continue;
  }
  const row = e ? null : rootOf(c);
  const dflt = m?.match(/^Value .* is not valid for operand "(\w+)" on field type "(\w+)"/);
  if (!u.operand && (row || dflt)) {
    const op = row ? row.operand : dflt[1];
    if (operandDefault[f.type] && operandDefault[f.type] !== op) fail(`${f.type}: two default operands`);
    operandDefault[f.type] = op;
  }
  const operand = u.operand ?? row?.operand ?? dflt?.[1];
  if (!operand) continue;
  const key = `${f.type}/${operand}`;
  const rec = (observed[key] = observed[key] ?? { accepted: [], refused: [] });
  const vk = kindOf(u.value);
  if (u.value === undefined) continue;
  if (!e && !rec.accepted.includes(vk)) rec.accepted.push(vk);
  if (dflt && !rec.refused.includes(vk)) rec.refused.push(vk);
}
// the value messages ("Expected ...") by (type, operand), verbatim
const valueChecks = {};
for (const id of ['M.probe.createViewFilter.is-on-date-with-text', 'M2.createViewFilter.operand-default.performanceRating', 'M2.createViewFilter.operand-default.workPreference', 'M.probe.createViewFilter.relation-no-target']) {
  const { c, e } = errorOf(id);
  const q = e.extensions.errors.viewFilter[0].errors[0];
  const m = q.message.match(/^Value (".*") is not valid for operand "(\w+)" on field type "(\w+)"\. (.*)$/);
  if (!m) fail(`${id}: unexpected value message`);
  valueChecks[`${m[3]}/${m[2]}`] = { expected: m[4], case: id };
}
valueChecks['DATE_TIME/IS'].validator = 'iso-date';
valueChecks['RATING/IS'].validator = 'number';
valueChecks['MULTI_SELECT/CONTAINS'].validator = 'array-of-options';
valueChecks['RELATION/IS'].validator = 'uuid-or-variable';
refusals['view-filter.operand-unsupported.template'] = { message: inner['view-filter.operand-unsupported'].message };

// ---- the hash table: which collections move on which write ----------------------------------------------------------------------------
const afterOf = (caseId) => {
  for (const part of ['gestures', 'mutations', 'effects', 'hashes', 'events', 'who', 'settle', 'frontend']) {
    const f = path.join(REC, part, `${caseId}.after.json`);
    if (fs.existsSync(f)) return readJson(f).hashesChanged;
  }
  return fail(`${caseId}.after.json is missing`);
};
const moves = (...ids) => {
  const sets = ids.map((i) => JSON.stringify([...afterOf(i)].sort()));
  if (new Set(sets).size !== 1) fail(`the recordings ${ids.join(', ')} disagree on the hashes that move`);
  return JSON.parse(sets[0]);
};
const hashMoves = {
  'updateView': { when: 'no group-by change, no aggregate', moves: moves('G.view.rename', 'G.view.icon', 'G.view.compact-off', 'G.kan.opt-hide-empty', 'G.kan.opt-column-width', 'G.view.visibility-unlisted') },
  'updateView:aggregate': { when: 'kanbanAggregateOperation or its field in the input', moves: moves('G.kan.opt-aggregate', 'G.kan.opt-aggregate-clear') },
  'updateView:group-by': { when: 'mainGroupByFieldMetadataId in the input (the groups are made again)', moves: moves('G.kan.groupby-owner', 'G.kan.to-board') },
  'updateViewField': { when: 'always', moves: moves('G.field.hide', 'G.field.aggregate-clear', 'G.field.move-drag') },
  'updateViewField:relation-target': { when: 'the related field the column shows changes', moves: moves('N.field.lookup-target', 'N.field.lookup-target-null') },
  'destroyViewField': { when: 'always', moves: moves('N.field.destroy-lookup', 'N.field.destroy-plain') },
  'createManyViewFields': { when: 'always (observed live in stage 2b-3: a plain one, five fields and one field, on a view that exists, and the lookup move the same four)', moves: moves('S.cmvf.plain', 'S.cmvf.one', 'G.field.create-lookup') },
  'updateViewSort': { when: 'always', moves: moves('G.sort.update-direction') },
  'updateViewSort:relation-target': { when: 'the related field the sort goes by changes', moves: moves('N.sort.update-relation') },
  'createViewSort': { when: 'always', moves: moves('G.sort.create') },
  'destroyViewSort': { when: 'always', moves: moves('G.sort.destroy-two') },
  'updateViewFilter': { when: 'always', moves: moves('G.filter.update') },
  'updateViewFilter:relation-target': { when: 'the related field the filter compares changes', moves: moves('N.flt.update-target') },
  'createViewFilter': { when: 'always', moves: moves('G.filter.create-date', 'G.dup.createViewFilter') },
  'destroyViewFilter': { when: 'always', moves: moves('G.filter.destroy') },
  'createViewFilterGroup': { when: 'always', moves: moves('G.group.create-child', 'G.dup.createViewFilterGroup') },
  'destroyViewFilterGroup': { when: 'always', moves: moves('G.group.destroy-child-group') },
  'updateViewFilterGroup': { when: 'always', moves: moves('G.group.update-root') },
  'updateManyViewGroups': { when: 'always', moves: moves('G.kan.group-hide', 'G.kan.group-show') },
  'createManyViewGroups': { when: 'always', moves: moves('G.kan.group-add') },
  'createView': { when: 'always (a view and, with it, what points at it)', moves: moves('G.tbl.created', 'G.kan.created') },
  'destroyView': { when: 'always', moves: moves('G.cmp.destroy', 'E.destroy.view') },
};
// an update that changes nothing, a refusal, a read: none (H.refused, H.ab.rename-same)
{
  const j = readJson(path.join(REC, 'hashes', 'H.ab.summary.json'));
  if (j.noopChanged?.length) fail('H.ab.summary: a no-op update moved a hash');
  const hs = (n) => JSON.stringify(readJson(path.join(REC, 'hashes', n)).hashes);
  if (hs('H.3.noop.json') !== hs('H.3.renamed-back.json')) fail('an update that changes nothing moved a hash');
  if (hs('H.4.refused.json') !== hs('H.3.noop.json')) fail('a refused write moved a hash');
}

// ---- who may: the flag ------------------------------------------------------------------------------------------------------------------
const flags = readJson(path.join(REC, 'who', 'W.flags.json'));
const FLAG = 'VIEWS';
for (const who of ['admin', 'member', 'demo']) if (!flags.callers[who].permissionFlags.includes(FLAG)) fail(`${who} does not hold ${FLAG}`);
if (flags.callers.guest.permissionFlags.includes(FLAG)) fail(`the guest holds ${FLAG}`);



// ---- the group-by field: which field types were seen accepted (on a field of the view's own object) and which refused -----------------------------
const OBJECT_OF = new Map();
for (const o of objectsOf()) for (const f of o.fieldsList) OBJECT_OF.set(f.id, o.id);
const typeKey = (f) => (f.type === 'RELATION' ? `RELATION/${f.relation?.type}` : f.type);
const groupBy = { accepted: new Set(), refused: new Set() };
for (const c of cases) {
  const input = c.variables?.input;
  if (!input || !input.mainGroupByFieldMetadataId || !['CreateView', 'UpdateView'].includes(c.op) || c.caller !== 'admin') continue;
  const f = FIELDS.get(input.mainGroupByFieldMetadataId);
  if (!f) continue; // an id that exists nowhere: a lookup, not a type
  const e = c.body?.errors?.[0];
  const refused = e?.extensions?.code === 'METADATA_VALIDATION_FAILED' && JSON.stringify(e.extensions.errors).includes('group by field must be a SELECT');
  if (refused) groupBy.refused.add(typeKey(f));
  else if (!e) {
    const objectId = input.objectMetadataId ?? c.before?.views[c.variables.id]?.objectMetadataId;
    if (OBJECT_OF.get(f.id) === objectId) groupBy.accepted.add(typeKey(f));
  }
}

// ---- which lookups were seen to fail, which nulls were seen accepted -------------------------------------------------------------------------
const SAME = { CreateViewField: 'CreateManyViewFields', CreateViewGroup: 'CreateManyViewGroups', UpdateViewGroup: 'UpdateManyViewGroups' };
const relationLookups = new Set();
const relationEntity = {};
const nullAccepted = {};
for (const c of cases) {
  if (c.caller !== 'admin' && c.caller !== 'member' && c.caller !== 'key' && c.caller !== 'demo') continue;
  const e = c.body?.errors?.[0];
  const op = SAME[c.op] ?? c.op;
  if (e?.extensions?.subCode === 'RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND') {
    const m = e.message.match(/^Could not find (\w+) for given (\w+)$/);
    if (!m) fail(`${c.case}: unexpected relation message`);
    relationLookups.add(`${lower(op)}/${m[2]}`);
    if (relationEntity[m[2]] && relationEntity[m[2]] !== m[1]) fail(`${m[2]}: two entities`);
    relationEntity[m[2]] = m[1];
  }
  if (e || !mutations[lower(op)]) continue;
  const kind = mutations[lower(op)].kind;
  const rows = [c.variables.input?.update ?? c.variables.input, ...(c.variables.inputs ?? []).map((i) => i.update ?? i)].filter(Boolean);
  for (const r of rows) for (const [k, v] of Object.entries(r)) if (v === null) (nullAccepted[kind] = nullAccepted[kind] ?? new Set()).add(k);
}
// the keys of an input that no accepted write of the recordings gives a value: the rule writes none of them (`key` has its own recorded refusal)
const seenKeys = {};
for (const c of cases) {
  const op = SAME[c.op] ?? c.op;
  if (c.body?.errors || !mutations[lower(op)]) continue;
  const seen = (seenKeys[mutations[lower(op)].kind] ??= new Set());
  const rows = [c.variables.input?.update ?? c.variables.input, ...(c.variables.inputs ?? []).map((i) => i.update ?? i)].filter(Boolean);
  for (const r of rows) for (const [k, v] of Object.entries(r)) if (v !== null) seen.add(k);
}
const unseenKeys = {};
for (const kind of Object.values(KIND)) {
  const name = kind[0].toUpperCase() + kind.slice(1);
  const given = [`Create${name}Input`, `Update${name}Input`, `Update${name}InputUpdates`].flatMap((t) => types[t] ?? []).map((k) => k.name);
  unseenKeys[kind] = [...new Set(given)].filter((k) => !['id', 'update', 'key'].includes(k) && !seenKeys[kind]?.has(k)).sort();
}
const nullOut = Object.fromEntries(Object.entries(nullAccepted).map(([k, v]) => [k, [...v].sort()]));


// ---- the engine-owned default views (key INDEX): which mutations were ever seen answered on one --------------------------------------------------
// The observation tool wrote only views it made (key null). The corpus sessions are the stock frontend at work: every view mutation they
// recorded, with the key of the view it wrote. A mutation may be written to an INDEX view only if it is listed here.
const corpusMutations = corpusCases();
// WP-064 stage 2b-3: the sanctioned observation on one INDEX view (`index/`): each kind of updateView it answered, with the keys of its input
const indexRecorded = indexCases();
const indexKeys = new Set();
for (const c of indexRecorded) if (c.viewKey === 'INDEX' && !c.body?.errors && lower(c.op) === 'updateView') for (const k of Object.keys(c.variables.input ?? {})) indexKeys.add(k);
// WP-064 stage 2b-3b: the event and the hashes of a write to an INDEX view, from `index/I2.*` (the second observation: a second signed-in session
// listening, the collection hashes read after each write). Every fact below is CHECKED against all six writes (three kinds, each a probe and its
// write-back); where two recordings disagree the script stops. What the recordings do not show is not written (the rule then refuses by name).
const indexWrite = (() => {
  const dir = path.join(REC, 'index');
  const kinds = [['rename', 'name'], ['icon', 'icon'], ['compact', 'isCompact']];
  if (!fs.existsSync(path.join(dir, 'I2.before.json'))) return null;
  const before = readJson(path.join(dir, 'I2.before.json'));
  const app = before.view.applicationId;
  const startEntry = before.flatRow.overrides?.[app];
  if (!startEntry || typeof startEntry !== 'object') fail('index/I2.before.json: the view holds no override entry of the custom application');
  const startKeys = Object.keys(startEntry).sort();
  const eventsOf = (frames) => (frames ?? []).filter((f) => f.event === 'next').flatMap((f) => f.data?.data?.onEventSubscription?.metadataEvents ?? []);
  const updatedFields = new Set(); const diffKeys = new Set(); const hashMoves = new Set(); const rowsHaveOverrideKeys = new Set(); const resolved = new Set();
  const perKind = {};
  for (const [name, key] of kinds) {
    const ev = readJson(path.join(dir, `I2.${name}.events.json`));
    const hs = readJson(path.join(dir, `I2.${name}.hashes.json`));
    const probe = readJson(path.join(dir, `I2.${name}.json`)); const back = readJson(path.join(dir, `I2.${name}.back.json`));
    const pv = probe.request.variables.input[key]; const bv = back.request.variables.input[key];
    const one = (which) => { const es = eventsOf(ev[which].frames).filter((e) => e.metadataName === 'view'); if (es.length !== 1) fail(`I2.${name}.${which}: ${es.length} view events, expected 1`); return es[0]; };
    const [pe, be] = [one('probe'), one('back')];
    for (const e of [pe, be]) {
      if (e.type !== 'UPDATED' || e.recordId !== before.view.id) fail(`I2.${name}: not an UPDATED view event of the INDEX view`);
      updatedFields.add(JSON.stringify(e.properties.updatedFields));
      diffKeys.add(JSON.stringify(Object.keys(e.properties.diff)));
      for (const r of [e.properties.before, e.properties.after]) rowsHaveOverrideKeys.add('overrides' in r || 'universalOverrides' in r);
    }
    // the rows of the event carry the override applied to the key (the resolved view), the base row is in the flat row (REST)
    resolved.add(pe.properties.after[key] === pv && pe.properties.before[key] !== pv && be.properties.after[key] === bv && be.properties.before[key] === pv);
    const pa = pe.properties.diff.overrides.after?.[app]; const pb = pe.properties.diff.overrides.before?.[app];
    const ba = be.properties.diff.overrides.after?.[app]; const bb = be.properties.diff.overrides.before?.[app];
    if (JSON.stringify(Object.keys(pb ?? {}).sort()) !== JSON.stringify(startKeys)) fail(`I2.${name}: the entry before the probe is not the entry the view was found with`);
    if (pa?.[key] !== pv) fail(`I2.${name}: the entry after the probe does not hold the probed value`);
    for (const k of Object.keys(pb)) if (k !== key && pa[k] !== pb[k]) fail(`I2.${name}: the probe changed another key of the entry (${k})`);
    const canon = (x) => JSON.stringify(Object.fromEntries(Object.entries(x ?? {}).sort(([p], [q]) => (p < q ? -1 : 1))));
    if (canon(bb) !== canon(pa)) fail(`I2.${name}: the entry before the write-back is not the entry the probe left`);
    // the order of the keys of an entry: a stored entry is read back in jsonb order (length, then bytes: `bb`); the entry a probe has just
    // written is listed with the probed key first. In every served state that is also alphabetical order, so the recordings cannot tell the
    // two apart there (the rule serves nothing where they would differ)
    if (JSON.stringify(Object.keys(bb)) !== JSON.stringify(Object.keys(jsonbOrder(bb)))) fail(`I2.${name}: the entry read back is not in jsonb order`);
    if (Object.keys(pa)[0] !== key) fail(`I2.${name}: the probed key is not first in the entry the probe wrote`);
    for (const k of Object.keys(bb)) if (k !== key && ba?.[k] !== bb[k]) fail(`I2.${name}: the write-back changed another key of the entry (${k})`);
    const kept = key in (ba ?? {});
    if (kept && ba[key] !== bv) fail(`I2.${name}: the entry keeps the key with another value`);
    if (bv !== before.flatRow[key]) fail(`I2.${name}: the write-back value is not the base value of the flat row`);
    perKind[key] = { removed_when_equal_to_base: !kept };
    for (const m of [hs.movedByProbe, hs.movedByBack]) hashMoves.add(JSON.stringify(m));
  }
  const only = (set, what) => { if (set.size !== 1) fail(`index/I2.*: ${what} differ between the six writes: ${[...set].join(' | ')}`); return JSON.parse([...set][0]); };
  if (rowsHaveOverrideKeys.size !== 1 || [...rowsHaveOverrideKeys][0] !== false) fail('index/I2.*: a row of an event carries an overrides key');
  if (resolved.size !== 1 || [...resolved][0] !== true) fail('index/I2.*: the rows of an event are not the resolved view');
  return {
    note: 'derived from index/I2.* (stage 2b-3b): the event and the hash row of a write to an INDEX view; served only as observed',
    entry_start_keys: startKeys,
    kinds: Object.fromEntries(Object.entries(perKind).sort()),
    event: { updated_fields: only(updatedFields, 'updatedFields'), diff_keys: only(diffKeys, 'the keys of diff'), rows: 'resolved: the override applied to the key (name, icon, isCompact), no overrides / universalOverrides key' },
    hash_row: only(hashMoves, 'the hashes that moved'),
  };
})();
// the keys of an INDEX view that the reference writes into `overrides` (keyed by the custom application): in the second observation every kind
// of the three went there (the event says `updatedFields: ["overrides"]` and the diff names the entry), not the base column
const overrideKeys = new Set(Object.keys(indexWrite?.kinds ?? {}));
// the hash row of a write to an INDEX view, beside the ordinary updateView's
if (indexWrite) hashMoves['updateView:index'] = { when: 'a write to an INDEX view (observed in index/I2.*: the same collections every probe and write-back moved)', moves: indexWrite.hash_row };
const indexObserved = new Set();
const indexScan = {};
for (const c of [...corpusMutations, ...indexRecorded]) {
  const k = `${lower(c.op)} | ${c.viewKey === 'INDEX' ? 'INDEX view' : c.viewSeen ? 'view with key null' : 'view not seen'} | ${c.body?.errors ? c.body.errors[0].extensions?.code : 'ok'}`;
  indexScan[k] = (indexScan[k] ?? 0) + 1;
  if (c.viewKey === 'INDEX' && !c.body?.errors) indexObserved.add(lower(c.op));
}
const indexViews = { observed_mutations: [...indexObserved].sort(), observed_update_keys: [...indexKeys].sort(), override_keys: [...overrideKeys].sort(), ...(indexWrite ? { write: indexWrite } : {}), corpus_view_mutations: corpusMutations.length, index_view_mutations: indexRecorded.length, corpus_scan: Object.fromEntries(Object.entries(indexScan).sort()) };

// ---- the order of the keys of a flat row in an event (WP-064 stage 2b-3: the live twin compares frames key for key) ----------------------------------
const eventKeyOrder = {};
for (const f of fs.readdirSync(path.join(REC, 'events')).filter((x) => /^V\.stream\..*\.json$/.test(x))) {
  for (const fr of readJson(path.join(REC, 'events', f)).frames) {
    for (const e of fr.data?.data?.onEventSubscription?.metadataEvents ?? []) {
      const row = e.properties.after ?? e.properties.before;
      if (!row) continue;
      const keys = Object.keys(row);
      if (!eventKeyOrder[e.metadataName]) eventKeyOrder[e.metadataName] = keys;
      else if (eventKeyOrder[e.metadataName].join() !== keys.join()) fail(`${f}: the keys of a ${e.metadataName} event come in two orders`);
    }
  }
}

// a key the event rows still carry and no answer has (v2.74.0: deletedAt), null in every recorded row
const eventOnly = {};
for (const [kind, keys] of Object.entries(eventKeyOrder)) {
  if (!keys.includes('deletedAt') || (graphqlKeys[kind] ?? []).includes('deletedAt')) continue;
  const rows = eventRows.filter((e) => e.metadataName === kind).flatMap((e) => [e.properties.before, e.properties.after]).filter(Boolean);
  if (rows.some((r) => r.deletedAt !== null)) fail(`a ${kind} event with a deletedAt that is not null`);
  eventOnly[kind] = { deletedAt: null };
}

// ---- the file ------------------------------------------------------------------------------------------------------------------------------
const file = {
  reference: `Twenty ${CONTRACT_VERSION}`,
  derived_by: 'eck/corpus/tools/derive-view-rules.mjs (WP-064 stage 1): do not edit, run it again',
  evidence: `eck/contract/${CONTRACT_VERSION}/view-writes/ (WP-064a), docs/upstream/14-view-writes-observed.md`,
  frontend_mutations: FRONTEND,
  unsupported_mutations: Object.fromEntries(OTHER.map((n) => [n, n.startsWith('delete') ? 'a soft delete can never be finished through the API (doc 14 rule 7)' : n === 'upsertViewWidget' ? 'a widget view of a page layout (doc 14 open 8)' : n.includes('FieldGroup') ? 'view field groups are out of scope (WP-064 decision 1)' : 'not sent by the stock frontend (WP-064 decision 1)'])),
  mutations,
  types,
  enums,
  fillins,
  flat: { keys: flatKeysOut, event_key_order: eventKeyOrder, event_only: eventOnly, fillins: flatFillins, not_in_the_import: notInImport },
  limits,
  group_by: { accepted_on_own_object: [...groupBy.accepted].sort(), refused_on_any_object: [...groupBy.refused].sort() },
  relation_lookups_seen: [...relationLookups].sort(),
  relation_entity: relationEntity,
  null_accepted: nullOut,
  unseen_keys: unseenKeys,
  private_not_found_seen: [...privateSeen].map(lower).sort(),
  index_views: indexViews,
  view_types_served: ['TABLE', 'KANBAN'],
  visibility_served: ['WORKSPACE'],
  who: { flag: FLAG, evidence: 'doc 14 section 5: the Member (VIEWS, canUpdateAllSettings false) behaves as Admin; the Guest (none) is refused; the browser names the same flag' },
  operands: { supported: operands, default: operandDefault, observed, value_checks: valueChecks },
  hash_moves: hashMoves,
  refusals,
  inner_errors: inner,
  validation,
};
const text = `${JSON.stringify(file, null, 2)}\n`;
if (WRITE) { fs.writeFileSync(OUT, text); console.log(`wrote ${path.relative(ECK, OUT)} (${text.length} bytes)`); }
else if (CHECK) {
  const have = fs.existsSync(OUT) ? fs.readFileSync(OUT, 'utf8') : '';
  if (have !== text) { console.error('compat/view-rules.json differs from what the recordings give: run with --write'); process.exit(1); }
  console.log('compat/view-rules.json equals what the recordings give');
} else {
  console.log(JSON.stringify({ fillins, limits, operands, operandDefault, observed, notInImport, headlines, hashMoves: Object.fromEntries(Object.entries(hashMoves).map(([k, v]) => [k, v.moves.join(',')])) }, null, 1));
  console.log(`${Object.keys(refusals).length} refusals, ${Object.keys(inner).length} inner errors`);
}
