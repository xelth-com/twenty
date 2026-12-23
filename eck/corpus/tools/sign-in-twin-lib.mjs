// The parts of the sign-in twin (`sign-in-twin.mjs`) that can be tested without a server: reading an exchange answer
// whose refresh token may be null (v2.65.1 gives `refreshToken: null`; it is an answer shape, compared as such), opening
// a session so that it is known to be open before anything that can fail, and signing every open session out.

/** The session cookie a response sets, or null. */
export const cookieOf = (r) => {
  for (const line of [r.headers['set-cookie'] ?? []].flat()) {
    const [pair] = line.split(';');
    const i = pair.indexOf('=');
    if (pair.slice(0, i) === 'twenty-session' && pair.slice(i + 1)) return pair.slice(i + 1);
  }
  return null;
};

/** The tokens of a `getAuthTokensFromLoginToken` answer; `refresh` is null when the answer carries no refresh token. */
export const readExchange = (json) => {
  const tokens = json?.data?.getAuthTokensFromLoginToken?.tokens;
  if (!tokens) return null;
  return { access: tokens.accessOrWorkspaceAgnosticToken?.token ?? null, refresh: tokens.refreshToken?.token ?? null };
};

/**
 * login + exchange. `login()` and `exchange(loginToken)` each send one request and give the response (`{ headers, json }`).
 * `onOpen(session)` is called the moment the exchange has set a cookie, before the answer is read any further, so a
 * session that a later failure leaves behind is still one the caller can sign out.
 */
export const openSession = async ({ name, login, exchange, onOpen = () => {} }) => {
  const a = await login();
  const loginToken = a.json?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!loginToken) throw new Error(`${name}: sign-in refused: ${a.json?.errors?.[0]?.extensions?.code}/${a.json?.errors?.[0]?.message}`);
  const b = await exchange(loginToken);
  const cookie = cookieOf(b);
  const session = { cookie, access: null, refresh: null, loginToken, login: a, exchange: b };
  if (cookie) onOpen(session);
  const tokens = readExchange(b.json);
  if (!tokens || !cookie) throw new Error(`${name}: exchange refused: ${b.json?.errors?.[0]?.message}`);
  session.access = tokens.access;
  session.refresh = tokens.refresh;
  return session;
};

/** Signs every session out, one failing sign-out never leaves the others open; returns how many were asked. */
export const closeSessions = async (sessions, signOut) => {
  let asked = 0;
  for (const session of sessions.splice(0)) {
    asked += 1;
    try { await signOut(session); } catch { /* best effort: the next session is still signed out */ }
  }
  return asked;
};

/** A case that needs a refresh token, on a release whose exchange gives none: reported, not run. */
export const notApplicable = (id, title, reason) => ({ id, title, verdict: 'not applicable to this release', diff: null, byDesign: '', note: reason });

/** The sessions of both sides that give no refresh token, as words for the report. */
export const sidesWithoutRefresh = (sessions) => Object.entries(sessions).filter(([, s]) => s.refresh === null).map(([side]) => side);

/** The verdict of a compared case; `ours` is the body our gateway answered. */
export const verdictOf = ({ different, byDesign, ours }) => {
  if (!different) return byDesign ? 'equal (expected to differ by design)' : 'equal';
  if (byDesign) return 'by design';
  return ours?.errors?.[0]?.extensions?.code === 'eck_unsupported' ? 'by name' : 'DIFFERENT';
};

/** The closing line of a run. "not applicable" appears only when a case was; the other words are the same as ever. */
export const summaryLine = (results, failedSignIns) => {
  const count = (v) => results.filter((r) => r.verdict.startsWith(v)).length;
  const equal = results.filter((r) => r.verdict === 'equal' || r.verdict.startsWith('equal (')).length;
  const na = count('not applicable');
  const byName = count('by name');
  return `cases ${results.length}: equal ${equal}, by design ${count('by design')}${byName ? `, refused by name ${byName}` : ''}${na ? `, not applicable ${na}` : ''}, DIFFERENT ${count('DIFFERENT')}; failed sign-ins sent to A in all: ${failedSignIns}`;
};
