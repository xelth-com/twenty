// Every route of the stock frontend of a release, as data (WP-089, stage 1).
//
//   node eck/corpus/tools/frontend-routes.mjs [--ref twenty/v2.74.0] [--out eck/contract/v2.74.0/frontend/routes.json]
//
// Reads the sources of the release from git (the tag in `eck/UPSTREAM_VERSION`), like `frontend-operations.mjs`: run it where the
// repository's objects are (the laptop). A file marked `@license Enterprise` is never read: the tool stops if one it needs is marked.
//
// A route: its path, the key of the enum that names it, the component, and what stands before it: the permission and the feature flag of
// `SettingsProtectedRouteWrapper`, `admin` for the block the router adds only for an administrator of the server, `redirect` when the
// element only sends elsewhere. `part`: `workspace` (behind the sign-in, in the app's layout), `settings`, `outside` (without that layout).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, CONTRACT_VERSION, ECK } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const REF = opt('ref', fs.readFileSync(path.join(ECK, 'UPSTREAM_VERSION'), 'utf8').trim());
const OUT = path.resolve(opt('out', path.join(CONTRACT_DIR, 'frontend', 'routes.json')));
if (!REF.endsWith(CONTRACT_VERSION)) throw new Error(`the sources are of ${REF}, the contract of ${CONTRACT_VERSION}`);

const read = (file) => {
  const text = execFileSync('git', ['-C', path.dirname(ECK), 'show', `${REF}:${file}`], { maxBuffer: 1 << 26 }).toString('utf8').replace(/\r\n/g, '\n');
  if (/@license Enterprise/.test(text)) throw new Error(`${file} is marked Enterprise: not read`);
  return text;
};
const APP = 'packages/twenty-front/src/modules/app';
const FILES = {
  AppPath: 'packages/twenty-shared/src/types/AppPath.ts',
  SettingsPath: 'packages/twenty-shared/src/types/SettingsPath.ts',
  workspace: `${APP}/routing/utils/createWorkspaceRouteObjects.tsx`,
  outside: `${APP}/hooks/useCreateWorkspaceAppRouter.tsx`,
  settings: `${APP}/components/SettingsRoutes.tsx`,
  legacyAccounts: 'packages/twenty-front/src/modules/settings/app-preferences/constants/AppPreferencesPathByLegacyAccountsPath.ts',
};
const text = Object.fromEntries(Object.entries(FILES).map(([k, f]) => [k, read(f)]));

const enumOf = (source, name) => {
  const values = {};
  for (const [, key, raw] of source.replace(/\/\/[^\n]*/g, '').matchAll(/^\s*(\w+) = (['`][^'`]*['`]),/gm)) values[key] = raw.slice(1, -1).replace(/\$\{(\w+)\}/g, (_, k) => values[k]);
  if (!Object.keys(values).length) throw new Error(`no values in ${name}`);
  return values;
};
const PATHS = { AppPath: enumOf(text.AppPath, 'AppPath'), SettingsPath: enumOf(text.SettingsPath, 'SettingsPath') };
/** `SettingsPath.X`, '`${SettingsPath.X}/*`', 'a string' -> [the key, the path] */
const valueOf = (expression) => {
  const e = expression.trim();
  const direct = e.match(/^(AppPath|SettingsPath)\.(\w+)$/);
  if (direct) { const v = PATHS[direct[1]][direct[2]]; if (v === undefined) throw new Error(`${e} is not in the enum`); return [direct[2], v]; }
  if (/^`.*`$/.test(e)) {
    const parts = [...e.matchAll(/\$\{([^}]+)\}/g)].map((m) => valueOf(m[1]));
    return parts.some((p) => !p) ? null : [parts[0]?.[0] ?? null, e.slice(1, -1).replace(/\$\{[^}]+\}/g, () => parts.shift()[1])];
  }
  if (/^(['"]).*\1$/.test(e)) return [null, e.slice(1, -1)];
  return null;
};

const routes = [];
const add = (route) => routes.push(route);

// ---- the settings: a tree of <Route> elements
{
  const at = text.settings.indexOf('const createSettingsRouteElements');
  if (at < 0) throw new Error('SettingsRoutes: the elements are not where they were');
  const source = text.settings.slice(at).replace(/\{\/\*[\s\S]*?\*\/\}/g, '');
  const start = source.indexOf('isAdminPageEnabled && ('); const end = source.indexOf('\n    )}', start);
  if (start < 0 || end < 0) throw new Error('SettingsRoutes: the block of the admin panel is not where it was');
  const stack = [];
  for (let i = 0; i < source.length; i++) {
    if (source.startsWith('</Route>', i)) { stack.pop(); continue; }
    if (!source.startsWith('<Route', i) || /\w/.test(source[i + 6])) continue;
    let depth = 0, j = i + 6;
    for (; j < source.length; j++) { if (source[j] === '{') depth++; else if (source[j] === '}') depth--; else if (source[j] === '>' && depth === 0) break; }
    const tag = source.slice(i, j + 1); const closed = tag.endsWith('/>');
    const braces = (name) => { const k = tag.indexOf(`${name}={`); if (k < 0) { const q = tag.match(new RegExp(`${name}="([^"]*)"`)); return q ? `"${q[1]}"` : null; } let d = 0; for (let m = k + name.length + 1; m < tag.length; m++) { if (tag[m] === '{') d++; else if (tag[m] === '}' && --d === 0) return tag.slice(k + name.length + 2, m); } return null; };
    const element = braces('element') ?? '';
    const permission = element.match(/settingsPermission=\{PermissionFlagType\.(\w+)\}/)?.[1]; const flag = element.match(/requiredFeatureFlag=\{FeatureFlagKey\.(\w+)\}/)?.[1];
    const wrap = stack.reduce((w, s) => ({ permissions: [...w.permissions, ...s.permissions], flags: [...w.flags, ...s.flags] }), { permissions: [], flags: [] });
    const expression = braces('path');
    if (expression) {
      const component = element.replace(/\s+/g, ' ').match(/<(\w+)/)?.[1] ?? null;
      const target = element.match(/to=\{([\s\S]*?)\}\s*(?:replace|\/>)/)?.[1]?.replace(/\s+/g, ' ').trim();
      const base = { component, part: 'settings', ...(wrap.permissions.length ? { permissions: wrap.permissions } : {}), ...(wrap.flags.length ? { flag: wrap.flags[0] } : {}), ...(i > start && i < end ? { admin: true } : {}) };
      const redirect = /^(Navigate|LegacySettingsPathRedirect|SettingsLegacyAccountsRedirect)$/.test(component);
      const known = valueOf(expression);
      if (known) add({ path: `/settings/${known[1]}`, name: known[0] ?? known[1], ...base, ...(redirect ? { redirect: target ?? true } : {}) });
      else if (/legacyAccountsPath/.test(expression)) {
        const map = [...text.legacyAccounts.matchAll(/^\s*'?([\w/:-]+)'?:\s*SettingsPath\.(\w+),/gm)];
        if (!map.length) throw new Error('no legacy paths of the accounts');
        for (const [, from, to] of map) add({ path: `/settings/${from}`, name: from, ...base, redirect: `SettingsPath.${to}` });
      } else if (/LEGACY_DEVELOPERS_SETTINGS_PATH_PREFIX/.test(expression)) {
        const prefix = text.settings.match(/LEGACY_DEVELOPERS_SETTINGS_PATH_PREFIX = '([^']+)'/)[1];
        for (const [, suffix, to] of text.settings.matchAll(/\{ suffix: '([^']*)', to: SettingsPath\.(\w+) \}/g)) add({ path: `/settings/${prefix}${suffix}`, name: prefix + suffix, ...base, redirect: `SettingsPath.${to}` });
      } else if (expression === 'LEGACY_APPLICATION_REGISTRATION_DETAIL_PATH') {
        const v = text.settings.match(/LEGACY_APPLICATION_REGISTRATION_DETAIL_PATH =\s*'([^']+)'/)[1];
        add({ path: `/settings/${v}`, name: v, ...base, redirect: target ?? true });
      } else throw new Error(`a path that is not understood: ${expression}`);
    }
    if (!closed) stack.push({ permissions: permission ? [permission] : [], flags: flag ? [flag] : [] });
    i = j;
  }
}
// ---- the workspace's pages: objects `{ path, element }`
{
  const source = text.workspace.slice(text.workspace.indexOf('export const createWorkspaceRouteObjects'));
  for (const [, expression, rest] of source.matchAll(/^    \{\n      path: ([\s\S]*?),\n      element: ([\s\S]*?)\n    \},/gm)) {
    if (/SETTINGS_ROOT_PATH/.test(expression)) continue;
    const known = valueOf(expression);
    const component = [...rest.matchAll(/<(\w+)/g)].map((m) => m[1]).filter((n) => !/^(LazyRoute|RecordIndexSkeletonLoader)$/.test(n)).pop() ?? null;
    if (known) add({ path: known[1], name: known[0], component, part: 'workspace', ...(/^null/.test(rest) ? { redirect: 'before the router: a redirect after the sign-in' } : {}) });
    else if (/AppPath\.RecordIndexPage[\s\S]*StandardObjectNamePlural\.Workflow/.test(expression)) add({ path: '/objects/workflows', name: 'RecordIndexPage(workflows)', component, part: 'workspace', redirect: 'AppPath.WorkflowIndexPage' });
    else throw new Error(`a path that is not understood: ${expression}`);
  }
}
// ---- the pages without the app's layout: sign-in, onboarding, links from mails
for (const [, expression, component] of text.outside.matchAll(/path: (AppPath\.\w+),[\s\S]*?<((?!LazyRoute|Onboarding\w*Loader)\w+) \/>/g)) {
  const [name, value] = valueOf(expression); add({ path: value, name, component, part: 'outside' });
}

const seen = new Set();
for (const r of routes) { if (seen.has(r.path)) throw new Error(`${r.path} twice`); seen.add(r.path); }
const routed = new Set(routes.map((r) => r.name));
const unrouted = ['AppPath', 'SettingsPath'].flatMap((e) => Object.entries(PATHS[e]).filter(([k]) => !routed.has(k)).map(([k, v]) => ({ name: `${e}.${k}`, path: e === 'SettingsPath' ? `/settings/${v}` : v })));
const lines = (list) => list.map((x) => ` ${JSON.stringify(x)}`).join(',\n');
fs.mkdirSync(path.dirname(OUT), { recursive: true });
fs.writeFileSync(OUT, `{\n"release": ${JSON.stringify(CONTRACT_VERSION)},\n"sources": ${JSON.stringify(Object.values(FILES))},\n"routes": [\n${lines(routes)}\n],\n"in the enum, not in a router": [\n${lines(unrouted)}\n]\n}\n`);
const count = (part) => routes.filter((r) => r.part === part).length;
console.log(`${routes.length} routes: ${count('workspace')} of the workspace, ${count('settings')} of the settings, ${count('outside')} outside the layout; ${unrouted.length} paths of the enums without a route`);
