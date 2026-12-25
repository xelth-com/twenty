// WP-100: derives `compat/state-rights.json` - which right each served root of the workspace state asks for, and in which words it is refused - from
// the recordings of `contract/<release>/state-rights/` (`docs/upstream/31-state-rights-observed.md`). The gateway reads the file and names no root in code.
//
//   node eck/corpus/tools/derive-state-rights.mjs [--write] [--check]
//
// Offline: committed files only. A served root that was not asked, or whose answers do not follow from one right, stops the script.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_DIR } from './lib.mjs';
import { DENIED, isRefused, servedRoots } from './state-rights-lib.mjs';

const REC = path.join(CONTRACT_DIR, 'state-rights');
const OUT = path.join(ECK, 'compat', 'state-rights.json');
const read = (name) => JSON.parse(fs.readFileSync(path.join(REC, name), 'utf8'));
const fail = (message) => { throw new Error(message); };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const [alone, rest, flags] = ['alone.json', 'rest.json', 'flags.json'].map(read);

/** The one flag that opens a refused thing, beside the switch for all flags of its kind. */
const rightOf = (name) => {
  const { key, member } = flags.opened_by[name] ?? fail(`${name} was not asked with one flag at a time`);
  if (!same(key, member)) fail(`${name}: a key and a member need different rights`);
  const [flag, all, ...more] = key;
  if (!flags.types[flag] || more.length || all !== (flags.types[flag] === 'tool' ? '(canAccessAllTools)' : '(canUpdateAllSettings)')) fail(`${name} is opened by ${key.join(', ')}`);
  return flag;
};
const heldBy = (caller, flag) => ({ admin: true, demo: true, key: true, 'key-one': flag === 'ROLES', member: flags.types[flag] === 'tool' })[caller] ?? false;
/** Who gets something else than the administrator, where `differs` says so. */
const others = (c, differs) => c.answers.filter(differs).flatMap((a) => a.callers).filter((caller) => caller !== 'none');
const refusals = new Set();
const accessOf = (name, cases, refused, recordings) => {
  const denied = others(cases[0], refused);
  for (const c of cases) if (!same(others(c, refused).sort(), [...denied].sort())) fail(`${c.case}: refused to others than ${cases[0].case}`);
  if (denied.length) {
    const needs = rightOf(name);
    const expected = Object.keys(alone.callers).filter((caller) => caller !== 'none' && !heldBy(caller, needs));
    if (!same(expected.sort(), [...denied].sort())) fail(`${name} asks for ${needs}, and is refused to ${denied.join(', ')}`);
    return { needs, recording: `${recordings} ${cases[0].case}; flags.json ${name}` };
  }
  const nobody = cases[0].answers.find((a) => a.callers.includes('none'));
  return { open_to: nobody.callers.length > 1 ? 'anybody' : 'signed-in', recording: `${recordings} ${cases[0].case}` };
};

const roots = {};
for (const field of servedRoots()) {
  const cases = alone.cases.filter((c) => c.root === field);
  if (!cases.some((c) => c.case === `${field}/smallest`)) fail(`${field} is served and was not asked: run state-rights.sh observe`);
  for (const a of cases.flatMap((c) => c.answers)) if (isRefused(a.body ?? {}) && !a.callers.includes('none')) refusals.add(JSON.stringify(a.body.errors[0]));
  roots[field] = accessOf(field, cases, (a) => isRefused(a.body ?? {}) && !a.callers.includes('none'), 'alone.json');
}
if (refusals.size !== 1) fail(`${refusals.size} different refusals`);

// what differs inside an answer that nobody is refused
const fields = [];
for (const c of alone.cases) {
  for (const [place] of Object.entries(Object.assign({}, ...c.answers.filter((a) => a.body?.errors === undefined && a.errors === undefined).map((a) => a.differs?.places ?? {})))) {
    const [root, field, ...deeper] = place.split('.');
    if (root !== 'currentWorkspace' || deeper.length) fail(`${c.case}: ${place} depends on who asks, and no rule here says how`);
    const shown = c.answers.filter((a) => a.differs).flatMap((a) => a.differs.shown).filter((s) => s.at === place);
    if (!shown.length || shown.some((s) => s.theirs !== null)) fail(`${place} is not null for the others`);
    fields.push({ type: 'Workspace', field, needs: rightOf(place), recording: `alone.json ${c.case}; flags.json ${place}` });
  }
}

// the routes: the first path segments, in small letters as the reference matches them
const routes = {};
const refusedRoute = (a) => a.body?.code === DENIED;
const routeRefusals = new Set();
for (const c of rest.cases.filter((x) => /\/(list|old-list)$/.test(x.case))) {
  const route = c.route.replace(/^\/rest\//, '').replace(/\?.*$/, '');
  const thing = c.case.split('/')[0];
  const cases = [c, ...rest.cases.filter((x) => x !== c && x.case !== `${thing}/three-segments` && x.case.startsWith(`${thing}/`) && x.route.replace(/^\/rest\//, '').toLowerCase().startsWith(route.toLowerCase()))];
  for (const a of cases.flatMap((x) => x.answers).filter(refusedRoute)) routeRefusals.add(JSON.stringify({ status: a.status, body: a.body }));
  routes[route.toLowerCase()] = accessOf(`GET /rest/${route}`, cases, refusedRoute, 'rest.json');
}
if (routeRefusals.size !== 1) fail(`${routeRefusals.size} different refusals under /rest`);

const table = {
  reference: 'Twenty v2.74.0',
  derived_by: 'eck/corpus/tools/derive-state-rights.mjs (WP-100): do not edit, run it again',
  evidence: 'eck/contract/v2.74.0/state-rights/, docs/upstream/31-state-rights-observed.md',
  refusal: JSON.parse([...refusals][0]),
  roots,
  fields_shown_as_null: fields,
  rest: { refusal: JSON.parse([...routeRefusals][0]), routes },
};
const text = `${JSON.stringify(table, null, 1)}\n`;
if (process.argv.includes('--write')) fs.writeFileSync(OUT, text);
else if (process.argv.includes('--check')) { if (fs.readFileSync(OUT, 'utf8').replace(/\r\n/g, '\n') !== text) fail('compat/state-rights.json is not what the recordings give'); }
const count = (of, wanted) => Object.values(of).filter(wanted).length;
console.log(`${Object.keys(roots).length} roots, ${count(roots, (r) => r.needs)} of them ask for a right; ${fields.length} field; ${Object.keys(routes).length} routes, ${count(routes, (r) => r.needs)} of them ask for a right`);
