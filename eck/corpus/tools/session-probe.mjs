// WP-071 stage 2b-2b: a session opened on one gateway and asked of another that serves a store descended from the first.
//
//   node eck/corpus/tools/session-probe.mjs open  --base http://127.0.0.1:3497 --email tim@apple.dev --password-file <file> --out <session file>
//   node eck/corpus/tools/session-probe.mjs check --base http://127.0.0.1:3498 --session <session file> [--sign-out]
//
// `open` signs the member in (login token, then the token exchange) and writes the access token and the session cookie to `--out`;
// nothing of either is printed. `check` asks `/graphql` for the current member with that token and prints only the class of the answer:
// `served` (a data answer), `refused: <code>` (an error that is not an authentication failure, e.g. a permission) or
// `unauthenticated` (the session is not valid there). `--sign-out` ends the session at the end, by its cookie, as the frontend does.
import fs from 'node:fs';

const [command, ...rest] = process.argv.slice(2);
const opt = (name, fallback) => { const i = rest.indexOf(`--${name}`); return i >= 0 ? rest[i + 1] : fallback; };
const base = opt('base', '');
if (!base) throw new Error('--base is required');
const origin = new URL(base).origin;

const post = async (route, body, headers = {}) => {
  const res = await fetch(base + route, { method: 'POST', headers: { 'content-type': 'application/json', origin, ...headers }, body: JSON.stringify(body) });
  const text = await res.text();
  let json;
  try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 200) }; }
  return { status: res.status, json, headers: res.headers };
};

if (command === 'open') {
  const email = opt('email', '');
  const password = fs.readFileSync(opt('password-file', ''), 'utf8').trim();
  const a = await post('/metadata', { query: 'mutation($e:String!,$p:String!,$o:String!){ getLoginTokenFromCredentials(email:$e,password:$p,origin:$o){ loginToken { token } } }', variables: { e: email, p: password, o: origin } });
  const loginToken = a.json?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!loginToken) throw new Error(`sign-in refused: ${a.json?.errors?.[0]?.extensions?.code ?? a.status}`);
  const b = await post('/metadata', { query: 'mutation($l:String!,$o:String!){ getAuthTokensFromLoginToken(loginToken:$l,origin:$o){ tokens { accessOrWorkspaceAgnosticToken { token } } } }', variables: { l: loginToken, o: origin } }, { 'x-twenty-session-cookie': '1' });
  const token = b.json?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  const cookie = (b.headers.getSetCookie?.() ?? []).map((l) => l.split(';')[0]).filter((c) => /^(__Host-)?twenty-session=/.test(c)).join('; ');
  if (!token) throw new Error(`token exchange refused: ${b.json?.errors?.[0]?.extensions?.code ?? b.status}`);
  fs.writeFileSync(opt('out', ''), JSON.stringify({ token, cookie }));
  console.log(`a session was opened at ${origin} for ${email}; token and cookie are in the file`);
} else if (command === 'check') {
  const { token, cookie } = JSON.parse(fs.readFileSync(opt('session', ''), 'utf8'));
  const r = await post('/graphql', { query: '{ currentWorkspaceMember: workspaceMembers(first: 1) { totalCount } }' }, { authorization: `Bearer ${token}` });
  const code = r.json?.errors?.[0]?.extensions?.code;
  const unauthenticated = r.status === 401 || /UNAUTHENTICATED|FORBIDDEN_UNAUTH|unauthor/i.test(String(code ?? '') + String(r.json?.errors?.[0]?.message ?? ''));
  console.log(r.json?.data ? `served (status ${r.status})` : unauthenticated ? `unauthenticated (status ${r.status}, ${code ?? 'no code'})` : `refused: ${code ?? 'no code'} (status ${r.status}): ${String(r.json?.errors?.[0]?.message ?? '').slice(0, 160)}`);
  if (rest.includes('--sign-out') && cookie) {
    const s = await post('/metadata', { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} }, { cookie, 'x-twenty-session-cookie': '1' });
    console.log(`sign-out: ${s.json?.data?.signOut === true ? 'done' : `status ${s.status}`}`);
  }
} else {
  throw new Error('usage: session-probe.mjs open|check --base <url> ...');
}
