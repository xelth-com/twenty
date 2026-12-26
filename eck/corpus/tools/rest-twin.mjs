// WP-081 part 3: the same `/rest` reads of the reference and of our gateway, as each caller.
//
//   node eck/corpus/tools/rest-twin.mjs --definitions <definitions.json> --ids <ids.json> --key-file <reference key> --our-key-file <our key>
//        --password-file <file> --ours http://127.0.0.1:3640 --out <dir> [--recorded <dir>] [--callers a,b] [--only <group,..>] [--at-once 4]
//
// Two classes are counted apart from `equal`: `cursor` (only the texts of cursors differ and both name the same record: the values come from
// our codec, corpus/ignore.toml) and `unordered` (a group-by without `order_by`, the same groups in another order). `owner` is an answer in
// which only what a calendar's owner reads differs (owners-title.mjs); a recorded digest cannot tell, the reference is asked again.
// A case is `equal` (status, media type of the answer and body, the order of an object's keys not looked at), `refused` (our answer says
// `eck_unsupported`) or `different`. With `--recorded` the reference's side is read from the recordings (`rest-observe.mjs`) and nothing is
// asked of it but the sign-ins. Writes `<out>/twin.json` (counts by group and caller, the refusals by reason) and `<out>/differences.jsonl`.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { REFERENCE_URL, REFERENCE_HOST } from './lib.mjs';
import { CALLERS, credentials, firstDiff, makeServer, parsed, scrub, signOut } from './rest-lib.mjs';
import { asOthersReadIt, PLACEHOLDER } from './owners-title.mjs';
import { buildCases } from './rest-cases.mjs';
import { craftedCases } from './rest-crafted.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const read = (n) => fs.readFileSync(opt(n), 'utf8').trim();
const OUT = opt('out');
const recorded = opt('recorded');
const definitions = JSON.parse(read('definitions'));
const ids = JSON.parse(read('ids'));
const wanted = opt('callers', Object.keys(CALLERS).join(',')).split(',');
const only = opt('only', '').split(',').filter(Boolean);
const reference = makeServer({ base: REFERENCE_URL, host: REFERENCE_HOST, perMinute: Number(opt('per-minute', '1500')) });
const ours = makeServer({ base: opt('ours'), perMinute: 0 });
const password = read('password-file');
const cases = [...(recorded && !args.includes('--crafted-only') ? buildCases({ definitions, ids }) : []), ...(args.includes('--recorded-only') ? [] : craftedCases({ definitions, ids }))].filter((c) => only.length === 0 || only.includes(c.group));
const media = (r) => (r.contentType ?? '').replace(/\s/g, '').toLowerCase();
const decoded = (c) => { try { return JSON.parse(Buffer.from(c, 'base64').toString()); } catch { return null; } };
const sameButForCursors = (a, b) => {
  if (!a?.pageInfo || !b?.pageInfo) return false;
  for (const k of ['startCursor', 'endCursor']) {
    if (a.pageInfo[k] === b.pageInfo[k]) continue;
    const [x, y] = [decoded(a.pageInfo[k]), decoded(b.pageInfo[k])];
    if (!x?.id || x.id !== y?.id || Object.keys(x).join() !== Object.keys(y).join()) return false;
  }
  return !firstDiff({ ...a, pageInfo: { ...a.pageInfo, startCursor: 0, endCursor: 0 } }, { ...b, pageInfo: { ...b.pageInfo, startCursor: 0, endCursor: 0 } });
};
const sameGroups = (a, b) => {
  const set = (list) => list.map((g) => JSON.stringify(Object.entries(g).sort(([x], [y]) => (x < y ? -1 : 1)))).sort();
  return Array.isArray(a) && Array.isArray(b) && !firstDiff(set(a), set(b));
};
const digest = (text) => ({ length: text.length, sha256: crypto.createHash('sha256').update(text).digest('hex') });

fs.mkdirSync(OUT, { recursive: true });
const differences = [];
const refusals = [];
const counts = {};
const reasons = {};
let keyOrder = 0;
let timeouts = 0;
// an access token lives 30 minutes, a run on a loaded machine longer: a caller signs in at its turn and again after 15 minutes
const signedIn = [];
const signInBoth = async (caller) => {
  const side = async (server, keyFile) => { const c = (await credentials(server, [caller], { keyText: read(keyFile), password }))[caller]; if (c.cookie) signedIn.push([server, c]); return c; };
  return { theirs: await side(reference, 'key-file'), mine: await side(ours, 'our-key-file') };
};
try {
  for (const caller of wanted) {
    const kept = new Map();
    const file = recorded && path.join(recorded, `${caller}.jsonl`);
    if (file && fs.existsSync(file)) for (const l of fs.readFileSync(file, 'utf8').split('\n').filter(Boolean)) { const r = JSON.parse(l); kept.set(r.id, r); }
    const open = cases.filter((c) => c.callers.includes(caller));
    let current = signInBoth(caller);
    let since = Date.now();
    const signIns = () => { if (Date.now() - since > 900000) { since = Date.now(); current = signInBoth(caller); } return current; };
    const one = async (c) => {
      const { theirs, mine } = await signIns();
      const b = await ours.ask({ method: c.method, route: c.path, token: mine.token, body: c.body });
      const ourText = scrub(b.text);
      const our = { status: b.status, contentType: b.headers['content-type'] ?? null, body: parsed(ourText) };
      let result;
      let detail;
      if (our.body?.code === 'eck_unsupported') {
        result = 'refused';
        const why = whyRefused(our.body.messages[0]).replace(/`[^`]*`/g, '`..`').replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, '<id>');
        refusals.push({ caller, id: c.id, group: c.group, path: c.path, why: our.body.messages[0] });
        reasons[why] = (reasons[why] ?? 0) + 1;
      } else {
        let ref = kept.get(c.id);
        if (ref?.sha256 && ourText.includes(PLACEHOLDER) && ref.sha256 !== digest(ourText).sha256) ref = undefined;
        if (!ref) {
          const asked = () => reference.ask({ method: c.method, route: c.path, token: theirs.token, body: c.body });
          let a = await asked();
          // its database client gives up on a loaded machine; that is no answer to compare, and counts as a difference if it stays
          for (let again = 0; again < 3 && a.text.includes('"Query read timeout"'); again += 1) { timeouts += 1; await new Promise((r) => setTimeout(r, 10000)); a = await asked(); }
          ref = { status: a.status, contentType: a.headers['content-type'] ?? null, body: parsed(scrub(a.text)) };
        }
        if (ref.sha256) our.body = digest(ourText);
        const others = ref.sha256 ? { value: { length: ref.length, sha256: ref.sha256 }, replaced: 0 } : asOthersReadIt(ref.body, our.body);
        const theirBody = others.value;
        if (ref.status !== our.status) detail = `status ${ref.status} / ${our.status}: ${JSON.stringify(ref.body)?.slice(0, 200)} / ${ourText.slice(0, 200)}`;
        else if (media(ref) !== media(our)) detail = `media ${ref.contentType} / ${our.contentType}`;
        else detail = firstDiff(theirBody, our.body);
        result = detail ? 'different' : others.replaced ? 'owner' : 'equal';
        const comparable = ref.status === our.status && media(ref) === media(our);
        if (detail && comparable && sameButForCursors(theirBody, our.body)) result = 'cursor';
        else if (detail && comparable && c.path.includes('/groupBy') && !c.path.includes('order_by') && sameGroups(theirBody, our.body)) result = 'unordered';
        if (detail && typeof detail !== 'string') detail = JSON.stringify(detail);
        if (!detail && JSON.stringify(theirBody) !== JSON.stringify(our.body)) keyOrder += 1;
      }
      if (result === 'different') differences.push({ caller, id: c.id, group: c.group, path: c.path, detail });
      const at = ((counts[c.group] ??= {})[caller] ??= { equal: 0, cursor: 0, unordered: 0, owner: 0, refused: 0, different: 0 });
      at[result] += 1;
    };
    await Promise.all(Array.from({ length: Number(opt('at-once', '4')) }, async () => { for (let c; (c = open.shift()); ) await one(c); }));
  }
} finally {
  for (const [server, c] of signedIn) await signOut(server, c);
}
const total = { equal: 0, cursor: 0, unordered: 0, owner: 0, refused: 0, different: 0 };
for (const g of Object.values(counts)) for (const c of Object.values(g)) for (const k of Object.keys(total)) total[k] += c[k];
const top = Object.fromEntries(Object.entries(reasons).sort((a, b) => b[1] - a[1]));
fs.writeFileSync(path.join(OUT, 'twin.json'), `${JSON.stringify({ total, equalButForTheOrderOfKeys: keyOrder, askedAgainAfterATimeout: timeouts, counts, refusals: top }, null, 1)}\n`);
fs.writeFileSync(path.join(OUT, 'differences.jsonl'), differences.map((d) => `${JSON.stringify(d)}\n`).join(''));
fs.writeFileSync(path.join(OUT, 'refusals.jsonl'), refusals.map((d) => `${JSON.stringify(d)}\n`).join(''));
console.log(JSON.stringify({ total, keyOrder, timeouts }));
for (const d of differences.slice(0, 40)) console.log(d.caller, d.id, String(d.detail).slice(0, 260));
if (total.different > 0) process.exitCode = 1;
