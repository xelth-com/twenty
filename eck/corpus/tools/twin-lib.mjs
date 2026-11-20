// Shared parts of the twin-write oracle (WP-037): the rate limit on the reference, the two servers, ids per side, the
// comparison and its ignore rules. `twin-write.mjs` is the program; `twin-cases.mjs` makes the mutations.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---- the reference allows 100 requests a minute for a key; this stays at 55, counted over every process of this
// machine that uses the same hit file (the file holds one timestamp per line).
const HIT_FILE = process.env.ECK_TWIN_HIT_FILE ?? path.join(os.tmpdir(), 'eck-twin-ref-hits.log');
export const throttle = async (max) => {
  for (;;) {
    const now = Date.now();
    let hits = [];
    try { hits = fs.readFileSync(HIT_FILE, 'utf8').split('\n').filter(Boolean).map(Number).filter((t) => now - t < 60000); } catch { /* none yet */ }
    if (hits.length < max) {
      try { fs.writeFileSync(HIT_FILE, [...hits, now].join('\n') + '\n'); } catch { /* another process holds it: count it next time */ }
      return;
    }
    await sleep(Math.max(250, hits[0] + 60000 - now + 100));
  }
};

/** A server of the twin: `limited` = the reference's rate limit applies. */
export const makeServer = ({ name, base, host, limited, perMinute }) => ({
  name,
  base,
  limited,
  async post(pathname, body, token) {
    if (limited) await throttle(perMinute);
    for (let attempt = 0; ; attempt++) {
      try {
        const res = await fetch(base + pathname, {
          method: 'POST',
          headers: { 'content-type': 'application/json', host, authorization: `Bearer ${token}` },
          body: JSON.stringify(body),
        });
        const text = await res.text();
        let json;
        try { json = JSON.parse(text); } catch { json = { __nonJson: text.slice(0, 300) }; }
        if (limited && /Rate limit exceeded|Too many requests/i.test(text) && attempt < 20) { await sleep(10000); continue; }
        return { status: res.status, served: res.headers.get('x-eck-served'), json };
      } catch (e) {
        // the tunnel to the reference can drop for a minute (a run of WP-053 lost it once): wait it out, up to three minutes, before giving up
        if (attempt >= 60) throw new Error(`${name}: ${pathname} failed: ${e.cause?.code ?? e.message}`);
        await sleep(3000);
      }
    }
  },
  gql(query, variables, token) { return this.post('/graphql', variables === undefined ? { query } : { query, variables }, token); },
});

// ---- ids. Each side has its own ids for the same record (the same server twice gets two records): an id is a label's
// id for that side. A literal id the case sends keeps its form (version, variant, case of the later groups) and has
// its first group replaced by the side's prefix, so a dup test still names one id twice.
const UUID = /^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/;
export const isUuidShaped = (s) => typeof s === 'string' && UUID.test(s);
export const randomUuid = () => crypto.randomUUID();

export class Ids {
  constructor(prefixes) { this.prefixes = prefixes; this.byLabel = new Map(); this.bToA = new Map(); } // prefixes: { A: '8hex', B: '8hex' }
  /** The id of `label` on `side`; a label that looks like a UUID has its first group replaced, anything else is random. */
  of(label, side) {
    const key = `${side}/${label}`;
    if (!this.byLabel.has(key)) {
      this.byLabel.set(key, isUuidShaped(label) ? this.prefixes[side] + label.slice(8) : randomUuid());
      if (side === 'B') this.bToA.set(this.byLabel.get(key).toLowerCase(), this.of(label, 'A').toLowerCase());
    }
    return this.byLabel.get(key);
  }
  /** Both ids of every label ever asked for: [[idA, idB]]. */
  pairs() { return [...this.bToA].map(([b, a]) => [a, b]); }
}

// ---- comparison ----------------------------------------------------------------------------------------------------
const ISO_MS = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;
export const wellFormedRecent = (value, window) => {
  if (typeof value !== 'string' || !ISO_MS.test(value)) return false;
  const t = Date.parse(value);
  return Number.isFinite(t) && t >= window.from && t <= window.to;
};

/** The first difference of two JSON values as a path and both values (key order counts). */
export const firstDiff = (a, b, p = '') => {
  if (JSON.stringify(a) === JSON.stringify(b)) return null;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    const ka = Object.keys(a);
    const kb = Object.keys(b);
    if (!Array.isArray(a) && ka.join('\u0000') !== kb.join('\u0000') && ka.length === kb.length && ka.every((k) => kb.includes(k))) {
      return { path: p || '/', a: `key order ${ka.join(',')}`, b: `key order ${kb.join(',')}` };
    }
    const keys = Array.isArray(a) ? [...Array(Math.max(a.length, b.length)).keys()] : [...new Set([...ka, ...kb])];
    for (const k of keys) { const d = firstDiff(a[k], b[k], `${p}/${k}`); if (d) return d; }
  }
  return { path: p || '/', a: JSON.stringify(a)?.slice(0, 240), b: JSON.stringify(b)?.slice(0, 240) };
};

/** Replace every id of side B by the id of side A in a JSON value (ids are lower-case in every answer). */
export const mapIdsToA = (value, ids) =>
  JSON.parse(
    JSON.stringify(value)
      .replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, (id) => ids.bToA.get(id) ?? id)
      .split(ids.prefixes.B)
      .join(ids.prefixes.A), // what is left of B's prefix is a `§SIDE§` token the case sent
  );

// ---- empty text (WP-052) ------------------------------------------------------------------------------------------------
// The record API shows `""` for a null and for an `''`, so a read-back that compares what both sides show cannot see which
// one a write stored. The reference's filters can: `in: [""]` picks an `''` and never a null (eck/contract/v2.59.3/empty-text/).
// So a read-back also asks, of both sides, which of its records hold an `''` in some text field, and compares those ids.
const TEXT_PARTS = {
  FULL_NAME: ['firstName', 'lastName'],
  EMAILS: ['primaryEmail'],
  PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode'],
  LINKS: ['primaryLinkLabel', 'primaryLinkUrl'],
  ADDRESS: ['addressStreet1', 'addressStreet2', 'addressCity', 'addressState', 'addressCountry', 'addressPostcode'],
  CURRENCY: ['currencyCode'],
  ACTOR: ['name'],
  RICH_TEXT: ['markdown'],
};
/** The text fields and text parts of a list of field definitions: [{ display, filter }], `filter` true for an `''` there. */
export const textLeaves = (fields) => {
  const out = [];
  for (const f of fields) {
    if (f.type === 'TEXT') out.push({ display: f.name, filter: `{${f.name}: {in: [""]}}` });
    for (const part of TEXT_PARTS[f.type] ?? []) out.push({ display: `${f.name}.${part}`, filter: `{${f.name}: {${part}: {in: [""]}}}` });
  }
  return out;
};
