// Which seeded members of the reference can sign in with the seed's password convention (WP-061, part B.1). Read-only: no user is
// created, no invitation sent, no role or password changed. For each e-mail it tries, at most, the passwords the corpus tools use:
// the demo user's seed password (`DEMO_PASSWORD` of lib.mjs; the demo user's password is its own e-mail), then, if that differs,
// the member's own e-mail; a refusal is recorded with the server's own error code and message. After a sign-in it asks
// `{ currentUser { email } }` as the control that the session is the member asked for. No token or password is printed or written.
//
//   node eck/corpus/tools/caller-signin-check.mjs --emails a@x,b@y [--labels role-a,role-b] [--out <json>]
//
// The e-mails of the members are those of `getRoles` of the demo session (non-record-state/getRoles.session.json); the
// output labels each by role, not by e-mail.
import fs from 'node:fs';
import path from 'node:path';
import { DEMO_PASSWORD, CONTRACT_VERSION } from './lib.mjs';
import { makeClient, signIn } from './ref-client.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const emails = opt('emails', '').split(',').filter(Boolean);
const labels = opt('labels', '').split(',').filter(Boolean);
if (!emails.length || labels.length !== emails.length) throw new Error('usage: caller-signin-check.mjs --emails a,b --labels role-a,role-b [--out <json>]');
const client = makeClient({ perMinute: 12 });
const results = [];
for (const [i, email] of emails.entries()) {
  const attempts = [];
  let ok = null;
  for (const [how, password] of [['the demo user\'s seed password', DEMO_PASSWORD], ['the member\'s own e-mail', email]]) {
    if (how.startsWith('the member') && password === DEMO_PASSWORD) continue;
    const r = await signIn(client, email, password);
    if (r.token) {
      const c = await client.post('/metadata', { query: '{ currentUser { email } }' }, r.token);
      const same = c.body.data?.currentUser?.email === email;
      attempts.push({ credential: how, result: same ? 'signed in' : 'signed in, but the session is not this member' });
      ok = same ? how : null;
      if (same) break;
    } else attempts.push({ credential: how, result: 'refused', answer: r.error });
  }
  results.push({ role: labels[i], can_sign_in: !!ok, credential_used: ok, attempts });
  console.log(`${labels[i]}\t${ok ? `signed in with ${ok}` : `cannot sign in: ${attempts.map((a) => a.answer ?? a.result).join(' | ')}`}`);
}
const target = opt('out', '');
if (target) fs.writeFileSync(path.resolve(target), `${JSON.stringify({ reference: `Twenty ${CONTRACT_VERSION}`, taken: new Date().toISOString(), members: results }, null, 1)}\n`);
