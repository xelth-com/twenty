// WP-082: which values of a new workspace are the release's own and which are given anew. Offline, over the recordings of `fresh-observe.mjs`.
//
//   node eck/corpus/tools/fresh-compare.mjs births <installation dir> <birth dir> <birth dir> <birth dir> --out <file>
//   node eck/corpus/tools/fresh-compare.mjs installation <installation dir> --out <file>
//   node eck/corpus/tools/fresh-compare.mjs demo <birth dir> <demo dir> --out <file>
//
// `births`: the rows of the births are matched (by `universalIdentifier`, else by content with the ids read as names), then every value of every
// row, also inside JSON, is compared. Each place gets a kind:
//   universal      the same id in every birth and not one of the installation
//   installation   the same id because every birth began on the same installation
//   own id         differs, and is the `id` of the row itself
//   reference      differs, and is the `id` of a row of this birth: `to` says of which table
//   derived        differs, and one of RULES computes it in every birth
//   new            differs and nothing explains it
// The version digit of an id (4 random, 5 computed from a name, 7 time) stands beside it.
// `installation`: its rows for git, the texts and manifests of the catalogue by their length.
// `demo`: the definitions of a birth against another workspace, matched by `universalIdentifier` or by what they are, ids read as names, instants left out.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { lines } from './fresh-lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : undefined; };
const read = (...p) => JSON.parse(fs.readFileSync(path.join(...p), 'utf8'));
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
const INSTANT = /^\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d/;
const uuidsOf = (text) => String(text).match(UUID) ?? [];
export const v5 = (name, namespace) => {
  const h = crypto.createHash('sha1').update(Buffer.from(namespace.replace(/-/g, ''), 'hex')).update(name).digest();
  h[6] = (h[6] & 0x0f) | 0x50; h[8] = (h[8] & 0x3f) | 0x80;
  const x = h.toString('hex');
  return `${x.slice(0, 8)}-${x.slice(8, 12)}-${x.slice(12, 16)}-${x.slice(16, 20)}-${x.slice(20, 32)}`;
};

/** All rows as { table, row }, ids of rows -> table. */
const load = (state) => {
  const rows = [];
  for (const part of ['core', 'records']) for (const [t, list] of Object.entries(state[part] ?? {})) if (Array.isArray(list)) for (const row of list) rows.push({ table: part === 'core' ? t : `records.${t}`, row });
  return rows;
};
const sha = (s) => crypto.createHash('sha1').update(s).digest('hex').slice(0, 16);

/** Gives every row a name that means the same row in every state: ids -> names, one map per state. */
const nameRows = (states) => {
  const names = states.map(() => new Map());
  const left = states.map((rows) => new Set(rows));
  const uids = states.map((rows) => { const m = new Map(); for (const r of rows) if (r.row.universalIdentifier) m.set(`${r.table}/${r.row.universalIdentifier}`, (m.get(`${r.table}/${r.row.universalIdentifier}`) ?? 0) + 1); return m; });
  states.forEach((rows, s) => { for (const r of rows) { const k = `${r.table}/${r.row.universalIdentifier}`; if (r.row.universalIdentifier && uids.every((u) => u.get(k) === 1)) { r.name = k; names[s].set(r.row.id, k); left[s].delete(r); } } });
  const signature = (r, s, loose) => {
    const { id, ...rest } = r.row;
    const text = JSON.stringify(rest, (k, v) => (typeof v === 'string' && INSTANT.test(v) ? '<instant>' : loose && typeof v === 'string' && !uuidsOf(v).length ? undefined : v));
    return `${r.table} ${text.replace(UUID, (x) => names[s].get(x) ?? '<?>')}`;
  };
  for (const loose of [false, true]) {
    for (let moved = true; moved;) {
      moved = false;
      const groups = states.map((_, s) => { const g = new Map(); for (const r of left[s]) { const k = signature(r, s, loose); if (!g.has(k)) g.set(k, []); g.get(k).push(r); } return g; });
      for (const [k, list] of groups[0]) {
        if (list.length !== 1 || !groups.every((g) => g.get(k)?.length === 1)) continue;
        groups.forEach((g, s) => { const r = g.get(k)[0]; r.name = `${r.table}/~${sha(k)}`; names[s].set(r.row.id, r.name); left[s].delete(r); });
        moved = true;
      }
    }
  }
  // Rows with a rule of their own: what they are is said by what they stand for, or by the row that names them.
  const NATURAL = {
    file: (r, n) => `${n(r.applicationId)} ${r.path}`,
    rowLevelPermissionPredicate: (r, n) => ['roleId', 'objectMetadataId', 'fieldMetadataId', 'relationFieldMetadataId'].map((c) => n(r[c])).join(' '),
    'records.accessGroup': (r, n) => `${r.type} ${n(r.objectMetadataId)} ${n(r.value)} ${JSON.stringify(r.unreadableFieldIds).replace(UUID, n)} ${JSON.stringify(r.memberFieldValues).replace(UUID, n)}`,
  };
  for (let pass = 0; pass < 2; pass++) {
    states.forEach((_, s) => { const n = (id) => names[s].get(id) ?? id; for (const r of [...left[s]]) if (NATURAL[r.table]) { r.name = `${r.table}/${NATURAL[r.table](r.row, n)}`; names[s].set(r.row.id, r.name); } });
    for (const [table, parent] of [['rowLevelPermissionPredicateGroup', 'rowLevelPermissionPredicateGroupId'], ['rowLevelPermissionRule', 'rowLevelPermissionRuleId']]) {
      states.forEach((rows, s) => { for (const p of rows) if (p.table === 'rowLevelPermissionPredicate' && p.name) { const r = [...left[s]].find((x) => x.table === table && x.row.id === p.row[parent]); if (r) { r.name = `${table}/of ${p.name}`; names[s].set(r.row.id, r.name); } } });
    }
  }
  states.forEach((_, s) => { const seen = new Set(); for (const r of [...left[s]]) if (r.name && !seen.has(r.name) && states.every((rows) => rows.some((x) => x.name === r.name))) { seen.add(r.name); left[s].delete(r); } else if (r.name) { names[s].delete(r.row.id); delete r.name; } });
  // one row of a table left in every state is the same row; of several equal rows the order says which is which
  const byTable = states.map((_, s) => { const g = new Map(); for (const r of left[s]) { if (!g.has(r.table)) g.set(r.table, []); g.get(r.table).push(r); } return g; });
  const unmatched = {};
  for (const t of new Set(byTable.flatMap((g) => [...g.keys()]))) {
    const lists = byTable.map((g) => g.get(t) ?? []);
    if (!lists.every((l) => l.length === lists[0].length)) { unmatched[t] = lists.map((l) => l.length); continue; }
    lists.forEach((l, s) => { l.sort((a, b) => signature(a, s).localeCompare(signature(b, s))).forEach((r, i) => { r.name = `${t}/#${i + 1}`; names[s].set(r.row.id, r.name); }); });
    if (lists[0].length > 1) unmatched[t] = `${lists[0].length} rows matched by their order`;
  }
  return { names, unmatched };
};

// Values that are no id and are computed from one.
const OTHER = { 'workspace.databaseSchema': { name: '"workspace_" and the id of the workspace as a number of base 36', of: (r) => `workspace_${BigInt(`0x${r.id.replace(/-/g, '')}`).toString(36)}` } };

/** Every leaf of a value: [path, value]; a key that is an id is a leaf of its own, `{id}` in the path. */
const leaves = (v, at = '', out = [], n = (id) => id) => {
  if (Array.isArray(v)) v.forEach((x, i) => leaves(x, `${at}[${i}]`, out, n));
  else if (v && typeof v === 'object') for (const [k, x] of Object.entries(v)) { const isId = uuidsOf(k).length > 0; if (isId) out.push([`${at}.{key ${k.replace(UUID, n)}}`, k]); leaves(x, `${at}.${isId ? `{id ${k.replace(UUID, n)}}` : k}`, out, n); }
  else out.push([at, v]);
  return out;
};
const place = (p) => p.replace(/\[\d+\]/g, '[]').replace(/\{(key|id) [^}]*\}/g, '{$1}').replace(/^\./, '');
const versionOf = (id) => ({ 4: 'v4', 5: 'v5', 7: 'v7' }[id[14]] ?? `digit ${id[14]}`);

const births = () => {
  const dirs = args.slice(1, 5);
  // The ids of the installation's own rows and settings; the manifests of the catalogue name ids of the release and do not count.
  const installation = new Set(load(read(dirs[0], 'installation.json')).flatMap(({ row }) => Object.entries(row).filter(([k, v]) => typeof v === 'string' && (/^id$|Id$/.test(k) || k === 'value')).flatMap(([, v]) => uuidsOf(v))).map((x) => x.toLowerCase()));
  const states = dirs.slice(1).map((d) => load(read(d, 'settled', 'state.json')));
  const { names, unmatched } = nameRows(states);
  const workspaces = states.map((rows) => rows.find((r) => r.table === 'workspace').row);
  const rules = RULES(states, workspaces);
  const places = new Map(); const other = new Map(); let compared = 0;
  const byName = states.map((rows) => new Map(rows.map((r) => [r.name, r])));
  const note = (map, key, example, recording, extra = {}) => {
    if (!map.has(key)) map.set(key, { count: 0, versions: new Set(), rules: new Set(), example, recording });
    const e = map.get(key); e.count += 1; if (extra.versions) extra.versions.forEach((v) => e.versions.add(v)); if (extra.rule) e.rules.add(extra.rule);
  };
  for (const [name, r] of byName[0]) {
    if (!name || !byName.every((m) => m.has(name))) continue;
    const three = byName.map((m) => m.get(name)); compared += 1;
    const maps = three.map((x, i) => new Map(leaves(x.row, '', [], (id) => names[i].get(id) ?? id)));
    const seen = new Set([...maps[0].keys()]);
    for (const p of seen) {
      const values = maps.map((m, i) => (i === 0 || m.has(p) ? m.get(p) : undefined));
      const at = `${r.table}.${place(p)}`; const where = `${path.basename(dirs[1])}/settled/state.json ${name}`;
      if (values.some((v, i) => v === undefined && i > 0)) { note(other, `${at} | only in some births`, values, where); continue; }
      const ids = values.map((v) => (typeof v === 'string' ? uuidsOf(v) : []));
      if (ids[0].length && ids.every((l) => l.length === ids[0].length)) {
        ids[0].forEach((_, i) => {
          const x = ids.map((l) => l[i].toLowerCase()); const versions = x.map(versionOf);
          const inside = values[0].length > 36 ? ' (inside a text)' : '';
          if (x.every((y) => y === x[0])) { note(places, `${at}${inside} | ${installation.has(x[0]) ? 'installation' : 'universal'}`, [x[0]], where, { versions }); return; }
          const own = p === '.id' && x.every((y, s) => y === three[s].row.id);
          const rule = rules.find((q) => x.every((y, s) => q.values[s].has(y)));
          const refs = x.map((y, s) => names[s].get(y));
          const to = refs[0] && refs.every((y) => y === refs[0]) ? refs[0].split('/')[0] : undefined;
          const kind = rule && (own || !to) ? 'derived' : own ? 'own id' : to ? `reference to ${to}` : refs.some(Boolean) ? 'reference to different rows' : 'new';
          note(places, `${at}${inside} | ${kind}`, x, where, { versions, rule: rule && (own || !to) ? rule.name : undefined });
        });
        if (new Set(values.map((v) => v.replace(UUID, '<id>'))).size === 1) continue;
      }
      if (values.every((v) => JSON.stringify(v) === JSON.stringify(values[0]))) continue;
      if (values.every((v) => typeof v === 'string' && INSTANT.test(v))) { note(other, `${at} | instant`, [values[0]], where); continue; }
      const computed = OTHER[at];
      note(other, `${at} | ${computed ? 'derived' : 'value'}`, values, where, computed && values.every((v, i) => v === computed.of(three[i].row)) ? { rule: computed.name } : {});
    }
  }
  const table = (map) => [...map].sort(([a], [b]) => a.localeCompare(b)).map(([k, e]) => { const [at, kind] = k.split(' | '); return { place: at, kind, count: e.count, ...(e.versions.size ? { versions: [...e.versions].sort().join(' ') } : {}), ...(e.rules.size ? { rule: [...e.rules] } : {}), example: e.example, recording: e.recording }; });
  const out = { about: 'every id of a new workspace, three births from one empty installation (WP-082)', births: dirs.slice(1).map((d) => path.basename(d)), rows: states.map((s) => s.length), 'rows compared': compared, 'rows not matched one to one': unmatched, ids: table(places), 'other values that differ': table(other) };
  // the same question to the structure of the schema and to what the API answers
  const structures = dirs.slice(1).filter((d) => fs.existsSync(path.join(d, 'settled', 'structure.json'))).map((d) => read(d, 'settled', 'structure.json'));
  const compact = names.slice(-structures.length).map((m) => new Map([...m].map(([id, n]) => [id.replace(/-/g, ''), n])));
  // In a name of the schema an id stands without its dashes
  const flat = structures.map((x, i) => leaves(x).map(([p, v]) => [p, typeof v === 'string' ? v.replace(/[0-9a-f]{32}/g, (h) => (compact[i].has(h) ? `<${compact[i].get(h).split('/')[0]}.id>` : h)) : v, v]));
  const [first, ...rest] = flat; const sorted = rest.map((l) => new Set(l.map(([p, v]) => JSON.stringify([p.replace(/\[\d+\]$/, ''), v]))));
  const differs = first.filter(([p, v]) => !sorted.every((q) => q.has(JSON.stringify([p.replace(/\[\d+\]$/, ''), v]))));
  const withId = first.filter(([, v, raw]) => v !== raw);
  out['structure of the schema'] = { births: structures.length, 'leaves of the first': first.length, 'leaves with an id of the instance': withId.length, 'their form': [...new Set(withId.map(([, v]) => v.replace(/^(CREATE (?:UNIQUE )?INDEX "[^"]*").*$/, '$1')))], 'leaves that differ beyond these ids': differs.length, examples: [...withId.slice(0, 2).map((x) => x[2]), ...differs.slice(0, 3).map((x) => x[2])] };
  const known = states.map((rows) => new Set(rows.flatMap((r) => uuidsOf(JSON.stringify(r.row)))));
  const api = {};
  for (const f of fs.readdirSync(path.join(dirs[1], 'created', 'api'))) {
    const only = dirs.slice(1).map((d, s) => { const p = path.join(d, 'created', 'api', f); return fs.existsSync(p) ? [...new Set(uuidsOf(fs.readFileSync(p, 'utf8')))].filter((x) => !known[s].has(x) && !installation.has(x)) : null; });
    if (only[0]?.length) api[f.replace('.json', '')] = { 'ids no row has': only.map((l) => l?.length ?? null), 'of these in every birth': only[0].filter((x) => only.every((l) => l?.includes(x))).length, examples: only.map((l) => l?.[0]) };
  }
  out['ids the API answers that no row of the state has'] = api;
  fs.mkdirSync(path.dirname(path.resolve(opt('out'))), { recursive: true });
  fs.writeFileSync(opt('out'), `${lines(out, 2)}\n`);
  for (const x of out.ids) if (x.kind !== 'universal') console.log(`${x.place}\t${x.kind}\t${x.count}\t${x.versions}\t${x.rule ?? ''}`);
  console.log('---'); for (const x of out['other values that differ']) if (x.kind !== 'instant') console.log(`${x.place}\t${x.kind}\t${x.count}\t${JSON.stringify(x.example).slice(0, 200)}`);
  console.log(JSON.stringify(unmatched), JSON.stringify(out['structure of the schema']).slice(0, 600), JSON.stringify(api).slice(0, 1500));
};

/** The rules of the sources that compute an id: { name, values: one set per birth }. `<x>` in a name: the value is one of the birth. */
const RULES = (states, workspaces) => {
  const WORKFLOWS = '8b213cac-a68b-4ffe-817a-3ec994e9932d'; // prefill-workflows.util.ts
  const PRINCIPALS = '7b5f3f6e-2c0d-4f0e-9d53-6f1a2c8f4b10'; // principal-base-access-role.constant.ts
  const tables = states.map((rows) => { const m = new Map(); for (const r of rows) { if (!m.has(r.table)) m.set(r.table, []); m.get(r.table).push(r.row); } return (t) => m.get(t) ?? []; });
  const rule = (name, f) => ({ name, values: states.map((_, s) => new Set(f(tables[s], workspaces[s]).filter(Boolean))) });
  const uids = new Map(states.flatMap((rows) => rows.map((r) => [r.row.id, r.row.universalIdentifier])));
  const uidOf = (id) => uids.get(id);
  const ofPermission = (table, column) => (q, w) => q(table).map((x) => v5(`${table}:${uidOf(x.roleId)}:${uidOf(x[column])}`, w.workspaceCustomApplicationId));
  const SEEDS = ['owner', 'directMessageFirstWorkspaceMemberId', 'directMessageSecondWorkspaceMemberId', 'participant', 'channel', 'ownParticipant'].map((x) => `agentChatThread:${x}`).concat(['attachmentNotOfMessage', 'callRecordingNotOfCalendarEvent']);
  return [
    ...['coreQuickLeadWorkflow', 'coreCreateCompanyWorkflow', 'coreQuickLeadWorkflowVersion', 'coreCreateCompanyWorkflowVersion', 'quickLeadWorkflowUniversalIdentifier', 'createCompanyWorkflowUniversalIdentifier', 'quickLeadWorkflowVersionUniversalIdentifier', 'createCompanyWorkflowVersionUniversalIdentifier']
      .map((n) => rule(`v5("${n}:<workspace id>", ${WORKFLOWS})`, (_, w) => [v5(`${n}:${w.id}`, WORKFLOWS)])),
    rule(`v5("<userWorkspace id>", ${PRINCIPALS})`, (q) => q('userWorkspace').map((u) => v5(u.id, PRINCIPALS))),
    ...['rule', 'group', 'predicate'].map((kind) => rule(`v5("<seed>:${kind}", <universalIdentifier of the role>), seed one of ${SEEDS.join(', ')}`, (q) => q('role').flatMap((r) => SEEDS.map((x) => v5(`${x}:${kind}`, r.universalIdentifier))))),
    rule('v5("objectPermission:<role>:<object>", <custom application>), each by its universalIdentifier', ofPermission('objectPermission', 'objectMetadataId')),
    rule('v5("fieldPermission:<role>:<field>", <custom application>), each by its universalIdentifier', ofPermission('fieldPermission', 'fieldMetadataId')),
    rule('v5("view:<object>:INITIAL", <custom application>), the object by its universalIdentifier', (q, w) => q('objectMetadata').map((o) => v5(`view:${o.universalIdentifier}:INITIAL`, w.workspaceCustomApplicationId))),
    rule('v5("viewField:<view>:<field>", <custom application>), each by its universalIdentifier', (q, w) => q('viewField').map((x) => v5(`viewField:${uidOf(x.viewId)}:${uidOf(x.fieldMetadataId)}`, w.workspaceCustomApplicationId))),
    rule(`v5("<universalIdentifier of the role>:roleTarget", ${PRINCIPALS})`, (q) => q('role').map((r) => v5(`${r.universalIdentifier}:roleTarget`, PRINCIPALS))),
  ];
};

// ---- a birth against another workspace ------------------------------------------------------------------------------------------------

// Rows of these tables are definitions; the others are people, sessions, records and work in progress.
const DEFINITIONS = ['objectMetadata', 'fieldMetadata', 'fieldMetadataOption', 'indexMetadata', 'searchFieldMetadata', 'view', 'viewField', 'viewFieldGroup', 'viewFilter', 'viewFilterGroup', 'viewGroup', 'viewSort', 'pageLayout', 'pageLayoutTab', 'pageLayoutWidget',
  'navigationMenuItem', 'commandMenuItem', 'relatedRecordPath', 'timelineActivityType', 'role', 'permissionFlag', 'rolePermissionFlag', 'objectPermission', 'fieldPermission', 'rowLevelPermissionRule', 'rowLevelPermissionPredicateGroup', 'rowLevelPermissionPredicate',
  'agent', 'skill', 'logicFunction', 'frontComponent', 'inboxChannel', 'application', 'workflow', 'workflowVersion', 'webhook', 'connectionProvider'];
// The rows of the custom application have identifiers of their instance: they are matched by what they are.
const demo = () => {
  const [mine, theirs] = [read(args[1], 'settled', 'state.json'), read(args[2], 'state.json')];
  const states = [load(mine), load(theirs)].map((rows) => {
    // Every member has a hidden role of its own with the same permissions: a thousand times in the demo, once in a birth
    const hidden = new Set(rows.filter((r) => r.table === 'role' && r.row.isSystemSideEffect && uuidsOf(r.row.label).length).map((r) => r.row.id));
    return rows.filter((r) => !(r.table === 'role' ? hidden.has(r.row.id) : hidden.has(r.row.roleId)));
  });
  const custom = states.map((rows) => rows.find((r) => r.table === 'workspace').row.workspaceCustomApplicationId);
  const apps = states.map((rows, s) => new Map(rows.filter((r) => r.table === 'application').map((r) => [r.row.id, r.row.id === custom[s] ? 'the custom application' : `${r.row.name} (${r.row.universalIdentifier})`])));
  const names = states.map(() => new Map());
  const n = (s, id) => (id ? names[s].get(id) ?? '?' : '');
  const NATURAL = {
    view: (r, s) => `${n(s, r.objectMetadataId)}:${r.name}`, viewField: (r, s) => `${n(s, r.viewId)}:${n(s, r.fieldMetadataId)}`,
    viewFilter: (r, s) => `${n(s, r.viewId)}:${n(s, r.fieldMetadataId)}:${r.operand}`, viewSort: (r, s) => `${n(s, r.viewId)}:${n(s, r.fieldMetadataId)}`, viewGroup: (r, s) => `${n(s, r.viewId)}:${r.fieldValue}`,
    workflow: (r) => r.name, workflowVersion: (r, s) => `${n(s, r.coreWorkflowId)}:${r.name}`,
    objectPermission: (r, s) => `${n(s, r.roleId)}:${n(s, r.objectMetadataId)}`, fieldPermission: (r, s) => `${n(s, r.roleId)}:${n(s, r.fieldMetadataId)}`,
  };
  const ORDER = ['objectMetadata', 'fieldMetadata', 'role', 'view', 'workflow'];
  states.forEach((rows, s) => {
    names[s].set(rows.find((r) => r.table === 'workspace').row.id, '<workspace>'); names[s].set(custom[s], '<custom application>');
    const taken = new Set();
    for (const r of [...rows].sort((x, y) => (ORDER.indexOf(x.table) + 100) % 100 - (ORDER.indexOf(y.table) + 100) % 100)) {
      if (!r.row.universalIdentifier || r.row.id === custom[s]) continue;
      const own = r.row.applicationId === custom[s] && NATURAL[r.table] ? `${r.table}/${NATURAL[r.table](r.row, s)}` : undefined;
      r.key = own && !taken.has(own) ? own : `${r.table}/${r.row.universalIdentifier}`; taken.add(r.key); names[s].set(r.row.id, r.key);
    }
  });
  const title = (r) => r.nameSingular ?? r.name ?? r.label ?? r.title ?? r.key ?? '';
  const out = { about: 'the definitions of a workspace born from nothing against those of the demo workspace of the seed, ids read as names (WP-082); without the hidden role of every member and what belongs to it', fresh: path.basename(args[1]), demo: read(args[2], 'state.json').core.workspace[0].displayName, tables: {} };
  for (const t of DEFINITIONS) {
    const [a, b] = states.map((rows, s) => { const m = new Map(); for (const r of rows) if (r.table === t) m.set(r.key ?? (r.row.id === custom[s] ? 'the custom application' : r.row.id), r.row); return m; });
    if (!a.size && !b.size) continue;
    const say = (row, s) => ({ universalIdentifier: row.universalIdentifier, name: title(row), application: apps[s].get(row.applicationId), ...(row.objectMetadataId ? { object: states[s].find((r) => r.table === 'objectMetadata' && r.row.id === row.objectMetadataId)?.row.nameSingular } : {}), ...(row.viewId ? { view: n(s, row.viewId) } : {}) });
    const e = { fresh: a.size, demo: b.size, 'in both': 0, 'only in the fresh one': [], 'only in the demo': [], 'other values': [] };
    for (const [k, row] of a) {
      const other = b.get(k);
      if (!other) { e['only in the fresh one'].push(say(row, 0)); continue; }
      e['in both'] += 1;
      const text = (v, s) => JSON.stringify(v)?.replace(UUID, (x) => names[s].get(x) ?? x);
      const set = {};
      for (const c of new Set([...Object.keys(row), ...Object.keys(other)])) {
        if (['id', 'workspaceId', 'createdAt', 'updatedAt'].includes(c) || (c === 'universalIdentifier' && k.includes(':')) || k === 'the custom application' && c === 'universalIdentifier') continue;
        const [x, y] = [text(row[c], 0), text(other[c], 1)];
        if (x !== y && !(INSTANT.test(row[c]) && INSTANT.test(other[c]))) set[c] = { fresh: x === undefined ? undefined : JSON.parse(x), demo: y === undefined ? undefined : JSON.parse(y) };
      }
      if (Object.keys(set).length) e['other values'].push({ ...say(row, 0), set });
    }
    for (const [k, row] of b) if (!a.has(k)) e['only in the demo'].push(say(row, 1));
    e['other values by column'] = Object.fromEntries([...e['other values'].reduce((m, x) => { for (const c of Object.keys(x.set)) m.set(c, (m.get(c) ?? 0) + 1); return m; }, new Map())]);
    e['only in the demo, by application'] = Object.fromEntries([...e['only in the demo'].reduce((m, x) => m.set(x.application, (m.get(x.application) ?? 0) + 1), new Map())]);
    out.tables[t] = e;
  }
  const w = states.map((rows) => rows.find((r) => r.table === 'workspace').row);
  out.workspace = Object.fromEntries(Object.keys(w[0]).filter((c) => JSON.stringify(w[0][c]) !== JSON.stringify(w[1][c])).map((c) => [c, { fresh: w[0][c], demo: w[1][c] }]));
  out['born by'] = Object.fromEntries(['fresh', 'demo'].map((n, s) => { const list = states[s].filter((r) => r.table === 'upgradeMigration').map((r) => r.row); const first = list.find((r) => r.isInitial); return [n, { version: first?.executedByVersion, at: first?.createdAt, 'upgrade commands run since': list.filter((r) => !r.isInitial).length, 'last by': list.map((r) => r.executedByVersion).sort((a, b) => a.localeCompare(b, 'en', { numeric: true })).at(-1) }]; }));
  out['feature flags'] = Object.fromEntries(['fresh', 'demo'].map((n, s) => [n, Object.fromEntries(states[s].filter((r) => r.table === 'featureFlag').map((r) => [r.row.key, r.row.value]))]));
  out['rows of the other tables'] = Object.fromEntries([...new Set(states.flatMap((rows) => rows.map((r) => r.table)))].filter((t) => !DEFINITIONS.includes(t) && !t.startsWith('records.')).sort().map((t) => [t, states.map((rows) => rows.filter((r) => r.table === t).length)]));
  out['records by table'] = Object.fromEntries(Object.keys(theirs.records).map((t) => [t, [mine.records[t]?.length ?? 0, theirs.records[t]]]));
  // An index of the engine carries the id of its object without the dashes
  // The rules found in the births, asked of a workspace that is older than they are: how many of its rows carry a computed id
  const all = [load(mine), load(theirs)];
  out['rows whose id a rule of the births computes'] = Object.fromEntries(RULES(all, all.map((rows) => rows.find((r) => r.table === 'workspace').row)).map((q) => [q.name, Object.fromEntries(['fresh', 'demo'].map((n, s) => [n, all[s].filter((r) => q.values[s].has(r.row.id) || q.values[s].has(r.row.universalIdentifier)).length]))]));
  const structures = [read(args[1], 'settled', 'structure.json'), read(args[2], 'structure.json')].map((x, s) => JSON.parse(JSON.stringify(x).replace(/_([0-9a-f]{32})(?=\\")/g, (all, h) => { const o = states[s].find((r) => r.table === 'objectMetadata' && r.row.id.replace(/-/g, '') === h); return o ? `_<id of ${o.row.nameSingular}>` : all; })));
  const tables = structures.map((x) => Object.keys(x.tables));
  out['structure of the schema'] = { 'tables only in the fresh one': tables[0].filter((t) => !tables[1].includes(t)), 'tables only in the demo': tables[1].filter((t) => !tables[0].includes(t)),
    'other tables': Object.fromEntries(tables[0].filter((t) => tables[1].includes(t)).map((t) => { const d = {}; for (const part of ['columns', 'indexes', 'constraints']) { const [x, y] = structures.map((q) => q.tables[t][part].map((v) => JSON.stringify(v))); const [only, more] = [x.filter((v) => !y.includes(v)), y.filter((v) => !x.includes(v))]; if (only.length || more.length) d[part] = { fresh: only.map((v) => JSON.parse(v)), demo: more.map((v) => JSON.parse(v)) }; } return [t, d]; }).filter(([, d]) => Object.keys(d).length)),
    'enums': Object.fromEntries([...new Set(structures.flatMap((q) => Object.keys(q.enums)))].filter((n) => JSON.stringify(structures[0].enums[n]) !== JSON.stringify(structures[1].enums[n])).map((n) => [n, { fresh: structures[0].enums[n], demo: structures[1].enums[n] }])) };
  fs.writeFileSync(opt('out'), `${lines(out, 4)}\n`);
  for (const [t, e] of Object.entries(out.tables)) console.log(`${t}\tfresh ${e.fresh}\tdemo ${e.demo}\tboth ${e['in both']}\tonly fresh ${e['only in the fresh one'].length}\tonly demo ${JSON.stringify(e['only in the demo, by application'])}\tother values ${e['other values'].length} ${JSON.stringify(e['other values by column'])}`);
};

const installation = () => {
  const state = read(args[1], 'installation.json');
  for (const rows of Object.values(state.core)) if (Array.isArray(rows)) for (const row of rows) for (const c of ['manifest', 'aboutDescription', 'galleryImages']) if (row[c]) row[c] = `<${JSON.stringify(row[c]).length} characters>`;
  fs.writeFileSync(opt('out'), `${lines(state, 3)}\n`);
};

if (args[0] === 'births') births();
else if (args[0] === 'installation') installation();
else if (args[0] === 'demo') demo();
else throw new Error('births | installation | demo');
