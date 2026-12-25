// WP-082: shared code of `fresh-observe.mjs` and `fresh-compare.mjs`: a workspace as data, with its ids and instants as they are.
// Secrets are marks (`<passwordHash: bcrypt $2b$10$>`, `<token: jwt>`, `<inviteHash: 36 characters>`); nothing else is changed.
import fs from 'node:fs';
import path from 'node:path';
import { sql, secret, maskSecrets, differences } from './identity-lib.mjs';

export const mark = (kind, v) => {
  if (/^eyJ/.test(v)) return `<${kind}: jwt>`;
  const bcrypt = /^\$2[aby]\$\d\d\$/.exec(v);
  if (bcrypt) return `<${kind}: bcrypt ${bcrypt[0]}>`;
  return `<${kind}: ${v.length} ${/^[0-9a-f]{32,}$/.test(v) ? 'hex' : 'characters'}>`;
};

const PASSWORD = /^(password|newPassword)$/;
const TOKEN = /^(token|loginToken|personalInviteToken|refreshToken|accessToken|secret|clientSecret|inviteHash|workspaceInviteHash|passwordHash)$/;
const ADDRESS = /::ffff:[\d.]+/g;
const cleanText = (text) => maskSecrets(text)
  .replace(/eyJ[\w-]{5,}(\.[\w-]*){1,2}/g, '<jwt>').replace(/sess_[\w-]{8,}/g, '<session token>').replace(ADDRESS, '<address>');
export const masked = (v, key = '') => {
  if (Array.isArray(v)) return v.map((x) => masked(x, key));
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, masked(x, k)]));
  if (typeof v !== 'string') return v;
  if (PASSWORD.test(key)) return mark('password', v);
  if (TOKEN.test(key) && v.length >= 16 && !v.startsWith('<')) return mark(key, v);
  return cleanText(v);
};

// ---- the database ---------------------------------------------------------------------------------------------------------------

const SECRET_COLUMN = /^(user\.passwordHash|appToken\.value|userSession\.(tokenHash|ipAddress)|workspace\.inviteHash|signingKey\.(privateKey|publicKey)|webhook\.secret|twoFactorAuthenticationMethod\.secret|workspaceSSOIdentityProvider\.clientSecret|connectionProviderOAuthClient\.clientSecret|applicationRegistration\.oAuthClientSecretHash|application(Registration)?Variable\.(value|encryptedValue)|connectedAccount\.(accessToken|refreshToken|connectionParameters|oidcTokenClaims)|webPushSubscription\.\w+)$/;
const rowOut = (table, row) => Object.fromEntries(Object.entries(row).map(([k, v]) => {
  if (typeof v === 'string' && v !== '' && SECRET_COLUMN.test(`${table}.${k}`)) { if (k !== 'ipAddress') secret(v, k); return [k, mark(k, v)]; }
  return [k, masked(v, '')];
}));

export const sortKey = (r) => `${r.universalIdentifier ?? ''} ${r.createdAt ?? ''} ${r.id ?? JSON.stringify(r)}`;
const tablesOf = async (schema) => (await sql(`select table_name t from information_schema.tables where table_schema = $1 and table_type = 'BASE TABLE' order by 1`, [schema])).map((x) => x.t);
const rowsOf = async (schema, table, where = '', values = []) => (await sql(`select to_jsonb(x) r from "${schema}"."${table}" x ${where}`, values)).map((x) => rowOut(table, x.r)).sort((a, b) => (sortKey(a) < sortKey(b) ? -1 : 1));

/** Every table of the workspace's own schema: columns, indexes, constraints, enum types. Its name stands as `{schema}` in the definitions. */
export const structureOf = async (schema) => {
  const text = (s) => (s === null ? null : s.replaceAll(schema, '{schema}'));
  const out = {};
  for (const t of await tablesOf(schema)) out[t] = { columns: [], indexes: [], constraints: [] };
  for (const c of await sql(`select c.relname t, a.attname name, format_type(a.atttypid, a.atttypmod) type, a.attnotnull "notNull", pg_get_expr(d.adbin, d.adrelid) "default", a.attgenerated <> '' as generated
    from pg_attribute a join pg_class c on c.oid = a.attrelid join pg_namespace n on n.oid = c.relnamespace left join pg_attrdef d on d.adrelid = a.attrelid and d.adnum = a.attnum
    where n.nspname = $1 and c.relkind = 'r' and a.attnum > 0 and not a.attisdropped order by c.relname, a.attnum`, [schema])) out[c.t].columns.push({ name: c.name, type: text(c.type), notNull: c.notNull, default: text(c.default), ...(c.generated ? { generated: true } : {}) });
  for (const i of await sql('select tablename t, indexdef d from pg_indexes where schemaname = $1 order by tablename, indexname', [schema])) out[i.t].indexes.push(text(i.d));
  for (const k of await sql(`select c.relname t, k.conname name, pg_get_constraintdef(k.oid) d from pg_constraint k join pg_class c on c.oid = k.conrelid join pg_namespace n on n.oid = c.relnamespace where n.nspname = $1 order by 1, 2`, [schema])) out[k.t].constraints.push(`${k.name}: ${text(k.d)}`);
  const enums = {};
  for (const e of await sql(`select t.typname name, array_agg(e.enumlabel::text order by e.enumsortorder) labels from pg_type t join pg_enum e on e.enumtypid = t.oid join pg_namespace n on n.oid = t.typnamespace where n.nspname = $1 group by 1 order by 1`, [schema])) enums[e.name] = e.labels;
  return { tables: out, enums };
};

/** Every row of `core` and of every workspace schema (with `workspaceId`: the rows of `core` that name this workspace, and how many records there are). */
export const capture = async ({ workspaceId } = {}) => {
  const core = {};
  const owned = new Set((await sql(`select table_name t from information_schema.columns where table_schema = 'core' and column_name = 'workspaceId'`)).map((x) => x.t));
  for (const t of await tablesOf('core')) {
    if (t === '_typeorm_migrations') continue;
    if (!workspaceId) core[t] = await rowsOf('core', t);
    else if (owned.has(t)) core[t] = await rowsOf('core', t, 'where "workspaceId" = $1', [workspaceId]);
    else if (t === 'workspace') core[t] = await rowsOf('core', t, 'where id = $1', [workspaceId]);
  }
  const records = {};
  for (const w of await sql(`select id, "databaseSchema" s from core.workspace w where "databaseSchema" <> '' ${workspaceId ? 'and id = $1' : ''}`, workspaceId ? [workspaceId] : [])) {
    for (const t of await tablesOf(w.s)) records[t] = workspaceId ? (await sql(`select count(*)::int n from "${w.s}"."${t}"`))[0].n : await rowsOf(w.s, t);
  }
  return { core, records };
};

const idOf = (r) => r.id ?? JSON.stringify(r);
/** What the second capture has that the first has not: { core: { table: { inserted, updated: [{ id, set }], deleted } }, records: ... } */
export const changes = (a, b, { count = Infinity, quiet = false } = {}) => {
  const out = {};
  for (const part of ['core', 'records']) {
    for (const t of new Set([...Object.keys(a[part]), ...Object.keys(b[part])])) {
      const before = new Map((a[part][t] ?? []).map((r) => [idOf(r), r])); const after = new Map((b[part][t] ?? []).map((r) => [idOf(r), r]));
      const inserted = [...after].filter(([k]) => !before.has(k)).map(([, r]) => r);
      const deleted = [...before].filter(([k]) => !after.has(k)).map(([k]) => k);
      const updated = [...after].filter(([k, r]) => before.has(k) && JSON.stringify(before.get(k)) !== JSON.stringify(r))
        .map(([k, r]) => ({ id: k, set: Object.fromEntries(Object.keys(r).filter((c) => JSON.stringify(r[c]) !== JSON.stringify(before.get(k)[c])).map((c) => [c, { from: before.get(k)[c], to: r[c] }])) }))
        .filter((u) => !(quiet && t === 'userSession' && Object.keys(u.set).every((c) => c === 'lastActiveAt' || c === 'updatedAt')));
      const e = {};
      if (inserted.length) e.inserted = inserted.length > count ? inserted.length : inserted;
      if (updated.length) e.updated = updated.length > count ? updated.length : updated;
      if (deleted.length) e.deleted = deleted.length > count ? deleted.length : deleted;
      if (Object.keys(e).length) (out[part] ??= {})[t] = e;
    }
  }
  return out;
};
/** The rows of the second capture that are new or changed since the first, by table: what a birth added to an empty installation. */
export const added = (a, b) => Object.fromEntries(['core', 'records'].map((part) => [part, Object.fromEntries(Object.entries(b[part]).map(([t, rows]) => {
  const before = new Map((a[part][t] ?? []).map((r) => [idOf(r), JSON.stringify(r)]));
  return [t, rows.filter((r) => before.get(idOf(r)) !== JSON.stringify(r))];
}))]));
export { differences };

// ---- files ----------------------------------------------------------------------------------------------------------------------

const isObject = (x) => x !== null && typeof x === 'object';
/** JSON with one line per row: objects and lists open down to `depth`, what is below stands on one line. */
export const lines = (v, depth, pad = '') => {
  if (!isObject(v) || depth === 0) return JSON.stringify(v);
  const inner = `${pad} `;
  const items = Array.isArray(v) ? v.map((x) => inner + lines(x, depth - 1, inner)) : Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => `${inner}${JSON.stringify(k)}: ${lines(x, depth - 1, inner)}`);
  const [open, close] = Array.isArray(v) ? '[]' : '{}';
  return items.length ? `${open}\n${items.join(',\n')}\n${pad}${close}` : open + close;
};
export const save = (dir, name, value, depth) => {
  const text = `${lines(value, depth)}\n`;
  if (/eyJ[\w-]{5,}\./.test(text) || /sess_[\w-]{8,}/.test(text) || /\$2[aby]\$\d\d\$[./A-Za-z0-9]{20,}/.test(text) || maskSecrets(text) !== text) throw new Error(`${name}: a secret is still in the text`);
  fs.mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
  fs.writeFileSync(path.join(dir, name), text);
  console.log(`${name}\t${text.length}`);
};
