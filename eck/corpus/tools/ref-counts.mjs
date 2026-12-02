// WP-071 stage 1b, item 3: what a reference stack holds that the engine's permission rule and the formula-field decision depend on - READS ONLY.
//
//   node eck/corpus/tools/ref-counts.mjs --key-file <API key file> --reference http://127.0.0.1:3441 --host localhost:3440 --release v2.65.1 [--out <file.json>]
//
// With the API key (and, for the workspace's feature flags, a session of the demo user): per role, the number of row-level permission
// rules, predicates, predicate groups and row-level field permissions (`getRoles`; a field the release does not have is "not in this release");
// the fields with a `formula` and their kind; the workspace's feature flags against the list our permission rule refuses on
// (`feature_flags_observed_false` of compat/permission-intrinsics.json, which crm-perm's `refused_when_on` is read from). About six requests
// through refdiff.mjs's stack (queries only; the one session is signed out again).
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import { makeStack } from './refdiff.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const release = opt('release', 'v2.65.1');
const keyFile = opt('key-file', '');
if (!keyFile) throw new Error('usage: ref-counts.mjs --key-file <file> --reference <url> --host <host> --release <vX.Y.Z> [--out <file>]');
const key = fs.readFileSync(keyFile, 'utf8').trim();
const stack = makeStack({ name: release, url: opt('reference', 'http://127.0.0.1:3441'), host: opt('host', 'localhost:3440'), key, perMinute: 30, hitFile: null });

const schema = JSON.parse(fs.readFileSync(path.join(ECK, 'contract', release, 'schema', 'metadata.json'), 'utf8')).data.__schema;
const fieldsOf = (name) => schema.types.find((t) => t.name === name)?.fields?.map((f) => f.name) ?? [];
const roleFields = fieldsOf('Role');
const ROW_LEVEL = ['rowLevelPermissionRules', 'rowLevelPermissionPredicates', 'rowLevelPermissionPredicateGroups', 'rowLevelPermissionFieldPermissions'];
const present = ROW_LEVEL.filter((f) => roleFields.includes(f));
const hasFormula = fieldsOf('Field').includes('formula');

const gql = async (cred, query) => {
  const r = await stack.ask({ cred, method: 'POST', route: '/metadata', headers: cred.cookie ? { 'x-twenty-session-cookie': '1' } : {}, body: { query, variables: {} } });
  if (r.unanswered || r.body?.errors) throw new Error(`${query.slice(0, 40)}: ${r.why ?? JSON.stringify(r.body?.errors?.[0]?.message)}`);
  return r.body.data;
};

const out = { release, taken: new Date().toISOString(), reference: stack.url };
try {
  const roles = (await gql({ bearer: 'key' }, `{ getRoles { id label canBeAssignedToUsers canBeAssignedToAgents canBeAssignedToApiKeys isEditable ${present.map((f) => `${f} { id }`).join(' ')} } }`)).getRoles;
  out.rowLevelFieldsInRelease = present; out.rowLevelFieldsNotInRelease = ROW_LEVEL.filter((f) => !present.includes(f));
  out.roles = roles.map((r) => ({ id: r.id, label: r.label, assignable: [r.canBeAssignedToUsers && 'users', r.canBeAssignedToAgents && 'agents', r.canBeAssignedToApiKeys && 'apiKeys'].filter(Boolean).join('+'), ...Object.fromEntries(present.map((f) => [f, r[f].length])) }));
  out.rolesWithRowLevel = out.roles.filter((r) => present.some((f) => r[f] > 0)).length;
  out.totals = Object.fromEntries(present.map((f) => [f, out.roles.reduce((n, r) => n + r[f], 0)]));
  if (hasFormula) {
    const fields = [];
    for (let after = null; ;) { // a page is at most 1000
      const page = (await gql({ bearer: 'key' }, `{ fields(paging: { first: 1000${after ? `, after: "${after}"` : ''} }) { edges { node { id name type formula isActive object { nameSingular } } } pageInfo { hasNextPage endCursor } } }`)).fields;
      fields.push(...page.edges.map((e) => e.node));
      if (!page.pageInfo.hasNextPage) break;
      after = page.pageInfo.endCursor;
    }
    out.fieldsTotal = fields.length;
    out.formulaFields = fields.filter((f) => f.formula !== null && f.formula !== undefined && f.formula !== '').map((f) => ({ object: f.object?.nameSingular, name: f.name, type: f.type, active: f.isActive, formula: f.formula }));
  } else { out.formulaFields = 'the field `formula` is not in this release'; }
  const workspace = (await gql({ cookie: { name: 'twenty-session', value: 'live' } }, '{ currentWorkspace { id featureFlags { key value } } }')).currentWorkspace;
  out.featureFlags = Object.fromEntries(workspace.featureFlags.map((f) => [f.key, f.value]).sort(([a], [b]) => (a < b ? -1 : 1)));
  const refused = JSON.parse(fs.readFileSync(path.join(ECK, 'compat', 'permission-intrinsics.json'), 'utf8')).feature_flags_observed_false;
  out.refusedWhenOn = refused;
  out.refusedFlagsOn = refused.filter((f) => out.featureFlags[f] === true);
  out.refusedFlagsAbsent = refused.filter((f) => !(f in out.featureFlags));
  out.flagsOn = Object.entries(out.featureFlags).filter(([, v]) => v).map(([k]) => k);
} finally {
  await stack.signOutAll();
}
const target = opt('out', '');
if (target) fs.writeFileSync(path.resolve(target), `${JSON.stringify(out, null, 2)}\n`);
console.log(JSON.stringify({ ...out, roles: out.roles }, null, 1));
