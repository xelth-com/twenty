// WP-075, part 2: derives `compat/navigation-rules.json` - what the reference answers when a navigation menu item is written - from the
// recordings of `contract/v2.74.0/navigation-writes/` (`docs/upstream/23-navigation-writes-observed.md`), the way `derive-view-rules.mjs`
// does for views. `crm-views` reads the file and holds no message, fill-in or hash of the reference in code.
//
//   node eck/corpus/tools/derive-navigation-rules.mjs [--write] [--check]
//
// Offline: committed files only. Two recordings that disagree stop the script: a rule is never guessed.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_DIR } from './lib.mjs';
import { documentHead } from './view-rules-lib.mjs';
import { DOCS, FIELD } from './navigation-writes-lib.mjs';

const REC = path.join(CONTRACT_DIR, 'navigation-writes');
const OUT = path.join(ECK, 'compat', 'navigation-rules.json');
const read = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));
const fail = (message) => { throw new Error(message); };
const cases = fs.readdirSync(path.join(REC, 'cases')).sort().map((f) => read(path.join(REC, 'cases', f)));
const by = new Map(cases.map((c) => [c.case, c]));
const need = (id) => by.get(id) ?? fail(`recording ${id} is missing`);
const errorOf = (id) => need(id).response.body?.errors?.[0] ?? fail(`${id} was not refused`);
const MUTATIONS = Object.values(FIELD);

// ---- the schema ------------------------------------------------------------------------------------------------------------------------
const schema = read(path.join(CONTRACT_DIR, 'schema', 'metadata.json')).data.__schema;
const typeText = (t) => (t.kind === 'NON_NULL' ? `${typeText(t.ofType)}!` : t.kind === 'LIST' ? `[${typeText(t.ofType)}]` : t.name);
const typeOf = (name) => schema.types.find((t) => t.name === name) ?? fail(`no type ${name}`);
const types = {};
const enums = {};
const mutations = {};
const visit = (name) => {
  const t = typeOf(name);
  if (t.kind === 'ENUM') enums[name] = t.enumValues.map((v) => v.name);
  if (t.kind !== 'INPUT_OBJECT' || types[name]) return;
  types[name] = t.inputFields.map((f) => ({ name: f.name, type: typeText(f.type), default: f.defaultValue }));
  for (const f of t.inputFields) visit(typeText(f.type).replace(/[[\]!]/g, ''));
};
for (const field of typeOf(schema.mutationType.name).fields.filter((f) => MUTATIONS.includes(f.name))) {
  mutations[field.name] = { args: field.args.map((a) => ({ name: a.name, type: typeText(a.type) })), returns: typeText(field.type) };
  for (const a of field.args) visit(typeText(a.type).replace(/[[\]!]/g, ''));
}
if (Object.keys(mutations).length !== 4) fail('the schema does not hold the four mutations');
for (const [operation, query] of Object.entries(DOCS)) {
  const [op] = documentHead(query).operations;
  const [root] = op.roots;
  if (root.field !== FIELD[operation] || root.arguments.some((a) => a.value.variable !== a.name)) fail(`${operation}: an unexpected document`);
  mutations[root.field].document = { variables: op.variables.map((v) => ({ name: v.name, type: v.type })), arguments: root.arguments.map((a) => a.name) };
}

// ---- refusals --------------------------------------------------------------------------------------------------------------------------
const template = (text, params) => {
  let s = String(text);
  for (const [name, value] of Object.entries(params).sort((a, b) => b[1].length - a[1].length)) s = s.split(value).join(`{${name}}`);
  return s;
};
const refusals = {};
const plain = (key, id, params = {}, ...same) => {
  const e = errorOf(id);
  const x = e.extensions;
  const status = need(id).response.status;
  refusals[key] = { status, case: id, message: template(e.message, params), keys: Object.keys(x), code: x.code, ...(x.subCode ? { subCode: x.subCode } : {}),
    userFriendlyMessage: template(x.userFriendlyMessage, params), ...('value' in x ? { carriesValue: true } : {}) };
  for (const name of Object.keys(params)) if (!refusals[key].message.includes(`{${name}}`)) fail(`${key}: ${name} is not in the message`);
  for (const other of same) if (errorOf(other).message !== e.message) fail(`${key}: ${id} and ${other} say different words`);
};
plain('coerce.required', 'P.create.no-type', { type: 'NavigationMenuItemType!' });
refusals['coerce.required'].message = refusals['coerce.required'].message.replace('"type"', '"{name}"');
plain('coerce.string', 'P.create.name-number', { value: '5' });
plain('coerce.float', 'P.create.position-string', { value: '"first"' });
plain('coerce.int', 'P.create.limit-float', { value: '2.5' });
plain('coerce.uuid', 'P.create.id-not-uuid', { value: 'not-a-uuid' }, 'P.update.not-uuid', 'P.delete.not-uuid');
plain('coerce.enum', 'P.create.bad-type', { value: 'BOX', enum: 'NavigationMenuItemType' });
plain('coerce.unknown-field', 'P.create.unknown-key', { name: 'foo', type: 'CreateNavigationMenuItemInput' });
plain('forbidden', 'W.member.workspace.create', {}, 'W.guest.workspace.update', 'W.guest.workspace.delete', 'S.reset.guest', 'W.member.reset');
for (const verb of ['create', 'update', 'delete']) plain(`key.${verb}`, verb === 'create' ? 'W.key.own.create' : `W.key.of-admin.${verb}`);
for (const verb of ['update', 'delete']) plain(`not-own.${verb}`, `P.${verb}.of-another-user`);
plain('not-found', 'P.update.unknown', {}, 'P.delete.unknown');
plain('not-hidable', 'P.update.hide-own', {}, 'P.update.show-own');
plain('parent-mismatch', 'P.create.folder-id-mismatch', {}, 'P.update.parent-mismatch');
plain('channel-mismatch', 'P.create.channel-mismatch');
plain('relation', 'P.create.view-unknown', { entity: 'view' });
if (refusals.relation.message !== 'Could not find {entity} for given {entity}Id') fail('relation: another message');
refusals.relation.message = 'Could not find {entity} for given {arg}';
const relations = { targetObjectMetadataId: 'objectMetadata', viewId: 'view', parentId: 'navigationMenuItem', pageLayoutId: 'pageLayout', workflowId: 'workflow', agentId: 'agent' };
const relationCase = { targetObjectMetadataId: 'P.create.object-unknown', viewId: 'P.create.view-unknown', parentId: 'P.create.unknown-parent', pageLayoutId: 'P.create.page-unknown', workflowId: 'P.create.workflow-unknown', agentId: 'P.create.agent-unknown' };
for (const [arg, entity] of Object.entries(relations)) if (errorOf(relationCase[arg]).message !== `Could not find ${entity} for given ${arg}`) fail(`${arg}: another message`);
{
  const e = errorOf('P.create.duplicate-id');
  plain('taken', 'P.create.duplicate-id', { id: e.message.match(/[0-9a-f-]{36}/)[0] });
  const twice = errorOf('P.update.twice-the-same-item');
  plain('twice', 'P.update.twice-the-same-item', { id: twice.message.match(/[0-9a-f-]{36}/)[0] });
}

// ---- the validation --------------------------------------------------------------------------------------------------------------------
const inner = {};
const entriesOf = (id) => errorOf(id).extensions.errors?.navigationMenuItem ?? fail(`${id} has no validation entry`);
const invalid = (key, id, params = {}, index = 0) => {
  const found = entriesOf(id).flatMap((entry) => entry.errors)[index] ?? fail(`${id}: no error ${index}`);
  inner[key] = { case: id, code: found.code, message: template(found.message, params), userFriendlyMessage: template(found.userFriendlyMessage, params) };
  for (const name of Object.keys(params)) if (!inner[key].message.includes(`{${name}}`)) fail(`${key}: ${name} is not in the message`);
};
invalid('name', 'P.create.folder-no-name', { type: 'FOLDER' });
invalid('built-in-key.place', 'P.create.built-in-key-on-folder');
invalid('built-in-key', 'P.create.built-in-key-bad');
invalid('limit.place', 'P.create.limit-on-folder');
invalid('limit', 'P.create.limit-101');
invalid('object', 'P.create.object-no-object', { type: 'OBJECT' });
invalid('record', 'P.create.record-no-record');
invalid('view', 'P.create.view-no-view');
invalid('link', 'P.create.link-no-link');
invalid('page', 'P.create.page-no-page');
invalid('channel', 'P.create.channel-none');
invalid('native', 'P.create.native-no-key');
invalid('workflow', 'P.create.workflow-none');
invalid('agent', 'P.create.agent-none');
invalid('condition.name', 'N.condition.unknown-function', { name: 'nope' });
invalid('condition.node', 'N.condition.literal-null', { path: 'value' });
inner['condition.node'].message = inner['condition.node'].message.replace(/: Invalid input$/, ': {fault}');
invalid('parent.self', 'P.update.parent-self');
invalid('parent.circle', 'P.update.parent-circular');
invalid('parent.depth', 'P.create.parent-is-a-view');
invalid('parent.unknown', 'N.mixed.member', {}, 1);
invalid('place', 'P.create.section-in-folder', { type: 'SECTION', parent: 'FOLDER' });
invalid('place.home', 'P.create.in-home-tab', { type: 'VIEW' });
invalid('place.built-in', 'P.create.in-built-in-section', { type: 'VIEW' });
invalid('page.standalone', 'P.create.page-not-standalone');
invalid('not-updatable', 'P.update.page-on-a-view', { property: 'pageLayoutUniversalIdentifier' });

// what is wrong with a node of a condition: the words after `Invalid rule at "<path>": `
const fault = (id) => entriesOf(id)[0].errors[0].value.errorMessage.replace(/^Invalid rule at "[^"]*": /, '');
const condition = {
  // the names, functions and the number of nodes are constants of the reference's code (`twenty-shared/src/conditional-evaluation`)
  variables: ['device', 'featureFlags', 'permissionFlags', 'currentRole', 'currentWorkspaceMember'],
  functions: ['isDefined', 'isNonEmptyString', 'includes', 'arrayLength', 'every', 'everyDefined', 'some', 'someDefined', 'someNonEmptyString', 'none', 'noneDefined', 'everyEquals', 'someEquals', 'noneEquals', 'includesEvery', 'includesSome', 'includesNone'],
  operators: fault('N.condition.unknown-operator').match(/"([A-Z_]+)"/g).map((x) => x.slice(1, -1)),
  max_nodes: 10000,
  faults: {
    array: fault('N.condition.list'), number: fault('N.condition.number'), string: fault('P.create.condition-string'), type: fault('P.create.condition-not-a-tree'),
    key: fault('N.condition.extra-key').replace('note', '{key}'), children: fault('N.condition.empty-group'), operator: fault('N.condition.unknown-operator'),
    path: fault('N.condition.bad-path'), value: fault('N.condition.literal-null'),
  },
};

const headlines = {};
// the order the reference lists the collections in: one is listed from its first token on
const collections = read(path.join(CONTRACT_DIR, 'non-record-state', 'minimalMetadata.key.json')).data.minimalMetadata.collectionHashes.map((h) => h.collectionName);
const hashMoves = {};
for (const c of cases.filter((x) => x.request?.operationName)) {
  const field = FIELD[c.request.operationName];
  const e = c.response.body?.errors?.[0];
  if (!field) continue;
  if (e?.extensions?.code === 'METADATA_VALIDATION_FAILED') {
    if ((headlines[field] ??= e.message) !== e.message) fail(`${field}: two headlines`);
    const entries = e.extensions.errors.navigationMenuItem;
    const first = entries[0].errors[0].userFriendlyMessage ?? 'Metadata validation failed';
    if (e.extensions.userFriendlyMessage !== (entries.length > 1 ? 'Many validation errors' : first)) fail(`${c.case}: another userFriendlyMessage`);
    const words = `Validation failed for ${entries.length} navigationMenuItem${entries.length > 1 ? 's' : ''}`;
    if (e.extensions.message !== words || e.extensions.summary.totalErrors !== entries.length) fail(`${c.case}: another summary`);
  }
  // the write that failed in the database still made its cache anew: the rule refuses it by name
  if (e) { if (c.hashes.length && e.extensions.code !== 'APPLICATION_INSTALLATION_FAILED') fail(`${c.case}: refused and a hash moved`); continue; }
  // a collection that never had a token is not in the reads before it has one
  const made = new Set(Object.values(c.frames).flat(2).map((x) => x.type));
  const key = made.has('CREATED') ? 'create' : made.has('DELETED') ? 'delete' : made.size ? 'update' : 'nothing';
  const moved = [...c.hashes].sort();
  const seen = hashMoves[key];
  if (!seen || seen.length < moved.length) hashMoves[key] = moved;
  else if (moved.some((x) => !seen.includes(x)) || seen.filter((x) => !moved.includes(x)).some((x) => x !== 'agentChatChannel')) fail(`${c.case}: other hashes for ${key}: ${moved}`);
}

// ---- the reset: what the standard items of Home go back to -----------------------------------------------------------------------------
const world = read(path.join(REC, 'state', 'world.json'));
const standardApplication = world.applications.find((a) => a.name === 'Standard');
const plainReset = need('S.reset.plain');
const rows = new Map(read(path.join(REC, 'state', 'baseline.json')).rows.map((r) => [r.id, r]));
for (const part of [plainReset.before, plainReset.change]) { for (const r of part.rows) rows.set(r.id, r); for (const id of part.gone) rows.delete(id); }
const HOME_TAB = '20202020-b01b-4b1b-8b1b-c0aba11c001b';
const standard = {};
for (const r of [...rows.values()].filter((x) => x.applicationId === standardApplication.id && x.universalIdentifier !== x.id)) {
  const parent = r.parentId ? rows.get(r.parentId).universalIdentifier : null;
  let top = r; while (top.parentId) top = rows.get(top.parentId);
  standard[r.universalIdentifier] = { home: r.universalIdentifier === HOME_TAB || top.type !== 'TAB', parent, position: r.position, name: r.name, icon: r.icon, color: r.color, visibleItemLimit: r.visibleItemLimit };
}
if (Object.keys(standard).length !== 21) fail(`${Object.keys(standard).length} standard items`);

const lists = {
  // constants of the reference's code (`NativePageKey.ts`, `BuiltInSectionKey.ts`)
  native_pages: ['workflows', 'agents'], built_in_sections: ['favorites', 'aiChatInbox', 'aiChatChannels', 'aiChatDirectMessages', 'aiChatRecents', 'aiAgents'],
};
const rules = {
  reference: 'Twenty v2.74.0',
  derived_by: 'eck/corpus/tools/derive-navigation-rules.mjs (WP-075): do not edit, run it again',
  evidence: 'eck/contract/v2.74.0/navigation-writes/, docs/upstream/23-navigation-writes-observed.md',
  mutations, types, enums, flag: 'LAYOUTS', limit: { min: 1, max: 100 }, depth: 4, home_tab: HOME_TAB,
  standard_application: standardApplication.universalIdentifier, ...lists,
  relations, condition, hash_moves: hashMoves, collections, refusals, inner_errors: inner,
  validation: { headlines, manyMessage: 'Many validation errors' }, standard,
};
const text = `${JSON.stringify(rules, null, 1)}\n`;
if (process.argv.includes('--write')) fs.writeFileSync(OUT, text);
else if (process.argv.includes('--check')) { if (fs.readFileSync(OUT, 'utf8').replace(/\r\n/g, '\n') !== text) fail('compat/navigation-rules.json is not what the recordings give'); }
console.log(`${cases.length} cases, ${Object.keys(refusals).length} refusals, ${Object.keys(inner).length} inner errors, ${Object.keys(standard).length} standard items, hashes ${JSON.stringify(hashMoves)}`);
