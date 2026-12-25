// Shared code of `live-observe.mjs` and `live-browser.mjs` (WP-079): event streams held open side by side, the calls that write while they
// are open, and the recording of a case with every frame whole, its wall-clock time and the time of the write's answer.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { sleep, REFERENCE_URL, GATEWAY_URL } from './lib.mjs';
import { ORIGIN, CALLERS, exchange, openSession, closeSession, registerSecret, scrub, setKey as setFilesKey, as as filesAs } from './files-lib.mjs';

export { ORIGIN, CALLERS, registerSecret, scrub, closeSession, openSession };
export const PREFIX = 'eck-live';
const HOST = new URL(GATEWAY_URL).host;
const TARGET = new URL(REFERENCE_URL);

// ---- the frontend's documents (twenty-front v2.74.0, src/modules/sse-db-event/graphql) ------------------------------------------------

export const SUBSCRIBE = `subscription OnEventSubscription($eventStreamId: String!) {
  onEventSubscription(eventStreamId: $eventStreamId) {
    eventStreamId
    objectRecordEventsWithQueryIds { objectRecordEvent { action objectNameSingular recordId userId workspaceMemberId properties { updatedFields before after diff } } queryIds }
    metadataEvents { type metadataName recordId updatedCollectionHash properties { updatedFields before after diff } }
    queueJobEvents { jobId state attemptsMade failedReason progress enqueuedAt startedAt finishedAt }
  }
}`;
export const ADD = 'mutation AddQueryToEventStream($input: AddQuerySubscriptionInput!) { addQueryToEventStream(input: $input) }';
export const REMOVE = 'mutation RemoveQueryFromEventStream($input: RemoveQueryFromEventStreamInput!) { removeQueryFromEventStream(input: $input) }';

// ---- callers -------------------------------------------------------------------------------------------------------------------------

const LIFE = 20 * 60000; // an access token lives 30 minutes
const sessions = new Map(); const opened = [];
export const setKey = (file) => setFilesKey(file);
/** The session a caller writes with. An old one is replaced, and closed only at the end: a stream may hang on it. */
export const as = async (caller) => {
  if (caller === 'key') return filesAs('key');
  const s = sessions.get(caller);
  if (s && Date.now() - s.at < LIFE) return s;
  const fresh = await freshSession(caller);
  sessions.set(caller, fresh);
  return fresh;
};
export const freshSession = async (caller) => { const s = await openSession(CALLERS[caller].email); opened.push(s); return s; };
export const closeSessions = async () => { for (const s of opened.splice(0)) await closeSession(s).catch(() => {}); sessions.clear(); };
export const describeCaller = (caller) => (caller ? `${caller} (${CALLERS[caller]?.role ?? caller})` : 'nobody');

// ---- calls ---------------------------------------------------------------------------------------------------------------------------

export class Slow extends Error {}
const SLOW = /"(?:message|messages)":\s*\[?"(Query read timeout|timeout exceeded when trying to connect|Connection terminated[^"]*)"/;
const iso = (ms) => new Date(ms).toISOString();

/** One request; the answer with the wall-clock time of its sending and of its end. An answer that only says the database was too slow throws `Slow`. */
export const call = async ({ session, method = 'POST', route = '/graphql', body, headers = {}, timeout = 120000 }) => {
  const payload = body === undefined ? undefined : Buffer.from(JSON.stringify(body));
  const sentAt = Date.now();
  const r = await exchange({ method, route, payload, timeout, headers: { ...(payload ? { 'content-type': 'application/json' } : {}), accept: 'application/json', origin: ORIGIN, 'x-locale': 'en', ...headers, ...(session ? { authorization: `Bearer ${session.bearer}` } : {}) } });
  const text = r.bytes.toString('utf8'); const answeredAt = Date.now();
  if (text.length < 6000 && SLOW.test(text)) throw new Slow(text.slice(0, 200));
  let json; try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 500) }; }
  return { status: r.status, json, sentAt, answeredAt };
};
export const gql = (session, query, variables, more = {}) => call({ session, body: { operationName: /^\s*(?:query|mutation)\s+(\w+)/.exec(query)?.[1], query, variables }, ...more });
let ownWrite = 0;
/** A request of the tool itself (fixtures, reading back): waits out a slow database, throws on any other refusal. */
export const ask = async (session, query, variables, more = {}) => {
  if (/^\s*mutation/.test(query)) ownWrite = Date.now();
  for (let attempt = 0; ; attempt++) {
    try {
      const r = await gql(session, query, variables, more);
      if (r.json.errors) throw new Error(`${/\w+ \w+/.exec(query)?.[0]}: ${r.json.errors[0].message}`);
      return r.json.data;
    } catch (e) { if (!(e instanceof Slow) || attempt >= 12) throw e; await sleep(15000); }
  }
};

// ---- streams -------------------------------------------------------------------------------------------------------------------------

const streams = new Set(); const ever = new Set();
export const openStreams = () => [...streams];
const isHeartbeat = (d) => d && !d.errors && d.data?.onEventSubscription && !['objectRecordEventsWithQueryIds', 'metadataEvents', 'queueJobEvents'].some((k) => d.data.onEventSubscription[k]?.length > 0);

/** An event stream as the page opens it. `all` keeps every comment and heartbeat with its time too, not only the frames that say something. */
export class Stream {
  constructor(name, caller, session, { id = crypto.randomUUID(), locale = 'en', all = false, pinned = false } = {}) {
    Object.assign(this, { name, caller, session, id, locale, all, pinned, queries: {}, frames: [], comments: 0, heartbeats: 0, bytes: 0, ended: null, status: null, headers: null });
  }
  async open({ query = SUBSCRIBE, variables = { eventStreamId: this.id }, expectRefusal = false } = {}) {
    this.openedAt = Date.now();
    await new Promise((resolve, reject) => {
      const req = http.request({ host: TARGET.hostname, port: TARGET.port, path: '/metadata', method: 'POST', agent: false,
        headers: { 'content-type': 'application/json', accept: 'text/event-stream', host: HOST, origin: ORIGIN, 'x-locale': this.locale, ...(this.session ? { authorization: `Bearer ${this.session.bearer}` } : {}) } }, (res) => {
        this.res = res; this.status = res.statusCode; this.headers = Object.fromEntries(Object.entries(res.headers).filter(([k]) => !/^(set-cookie|date|x-ratelimit.*|ratelimit.*)$/i.test(k)));
        this.answeredAt = Date.now();
        res.setEncoding('utf8'); let rest = '';
        res.on('data', (chunk) => {
          this.bytes += Buffer.byteLength(chunk); const now = Date.now(); rest += chunk;
          if (!/event-stream/.test(res.headers['content-type'] ?? '')) return;
          for (;;) { const i = rest.indexOf('\n\n'); if (i < 0) break; const raw = rest.slice(0, i); rest = rest.slice(i + 2); this.take(raw, now); }
        });
        res.on('end', () => { this.ended = Date.now(); this.rest = rest; resolve(); });
        res.on('error', () => { this.ended ??= Date.now(); });
        if (/event-stream/.test(res.headers['content-type'] ?? '')) resolve();
      });
      req.setTimeout(0); req.on('error', (e) => { this.ended ??= Date.now(); reject(e); });
      this.req = req;
      req.end(JSON.stringify({ operationName: 'OnEventSubscription', query, variables }));
    });
    if (/event-stream/.test(this.headers['content-type'] ?? '')) {
      streams.add(this); ever.add(this);
      const until = Date.now() + 60000;
      while (this.first === undefined && !this.ended && Date.now() < until) await sleep(50);
      if (this.first === undefined && !expectRefusal) throw new Slow(`the stream ${this.name} sent nothing within a minute`);
    } else this.refusal = (() => { try { return JSON.parse(this.rest); } catch { return this.rest; } })();
    return this;
  }
  take(raw, at) {
    const event = /^event: ?(.*)$/m.exec(raw)?.[1]; const dataText = raw.split('\n').filter((l) => l.startsWith('data:')).map((l) => l.slice(5).trimStart()).join('\n');
    let data; try { data = dataText === '' ? undefined : JSON.parse(dataText); } catch { data = dataText; }
    const kind = event === undefined && raw.trimStart().startsWith(':') ? 'comment' : isHeartbeat(data) ? 'heartbeat' : 'frame';
    if (kind === 'comment') this.comments += 1; if (kind === 'heartbeat') this.heartbeats += 1;
    if (event === 'next') this.first ??= at;
    if (kind === 'frame' || this.all) this.frames.push({ at, kind, event, data, raw: this.all && kind !== 'frame' ? raw : undefined, size: Buffer.byteLength(raw) });
  }
  /** A stream outlives its token (30 minutes): a later registration is sent with a fresh session of the same user, unless the case is about this one. */
  async sender() { return this.pinned ? this.session : as(this.caller); }
  input(more) { return { input: { eventStreamId: this.id, ...more } }; }
  async add(queryId, objectNameSingular, filter, more = {}) { return this.register(queryId, { objectNameSingular, variables: { ...(filter ? { filter } : {}), ...more } }); }
  async register(queryId, operationSignature) {
    for (let attempt = 0; ; attempt++) {
      try {
        const r = await gql(await this.sender(), ADD, this.input({ queryId, operationSignature }), { route: '/metadata' });
        if (r.json.data?.addQueryToEventStream !== true) throw new Error(`${this.name}: ${queryId} was not registered: ${JSON.stringify(r.json).slice(0, 300)}`);
        this.queries[queryId] = operationSignature; return r;
      } catch (e) { if (!(e instanceof Slow) || attempt >= 8) throw e; await sleep(10000); }
    }
  }
  async drop(queryId) { const r = await gql(await this.sender(), REMOVE, this.input({ queryId }), { route: '/metadata' }); delete this.queries[queryId]; return r; }
  close() { streams.delete(this); this.closedAt = Date.now(); this.req?.destroy(); }
}
const lastFrameAt = () => Math.max(0, ...openStreams().map((s) => s.frames.findLast((f) => f.kind === 'frame')?.at ?? 0));
/** Frames of what the tool wrote outside a case still come long after the answer: a case begins when none has come for 25 seconds. */
const settled = async () => { while (ownWrite && Date.now() - Math.max(ownWrite, lastFrameAt()) < 25000) await sleep(200); ownWrite = 0; };
export const closeStreams = () => { for (const s of [...streams]) s.close(); };

// ---- cleaning ------------------------------------------------------------------------------------------------------------------------

export const cap = (s) => s[0].toUpperCase() + s.slice(1);
export const PLURAL = { company: 'companies', person: 'people', rocket: 'rockets', pet: 'pets', note: 'notes', noteTarget: 'noteTargets', task: 'tasks', taskTarget: 'taskTargets', opportunity: 'opportunities', attachment: 'attachments', callRecording: 'callRecordings', timelineActivity: 'timelineActivities', calendarEvent: 'calendarEvents', eckProbe: 'eckProbes', message: 'messages' };
export const LABEL = { company: 'name', eckProbe: 'name', rocket: 'name', pet: 'name', opportunity: 'name', attachment: 'name', note: 'title', task: 'title', callRecording: 'title', person: 'name.firstName' };
export const manyDoc = (verb, o) => `mutation ${cap(verb)}Many${cap(PLURAL[o])}($filter: ${cap(o)}FilterInput!) { ${verb}${cap(PLURAL[o])}(filter: $filter) { id } }`;
export const ANY = { or: [{ deletedAt: { is: 'NULL' } }, { deletedAt: { is: 'NOT_NULL' } }] };
/** Destroys every record named after this tool, those in the trash too. */
export const purge = async () => {
  const key = await as('key');
  for (const [o, label] of Object.entries(LABEL)) {
    const like = label.split('.').reduceRight((inner, k) => ({ [k]: inner }), { ilike: `%${PREFIX}%` });
    for (;;) {
      const found = (await ask(key, `query Left($filter: ${cap(o)}FilterInput) { ${PLURAL[o]}(filter: $filter, first: 60) { edges { node { id } } } }`, { filter: { and: [like, ANY] } }))[PLURAL[o]].edges.map((e) => e.node.id);
      if (found.length === 0) break;
      await ask(key, manyDoc('destroy', o), { filter: { and: [{ id: { in: found } }, ANY] } });
    }
  }
};

// ---- a case --------------------------------------------------------------------------------------------------------------------------

let out = '/out'; let part = ''; const names = new Map();
export const setOut = (dir) => { out = dir; };
export const setPart = (p) => { part = p; fs.mkdirSync(path.join(out, p), { recursive: true }); };
export const nameId = (id, name) => { if (id) names.set(id, name); return id; };
const squash = (q) => q.replace(/\s+/g, ' ').trim();
const EVERY = 'every:';
const queriesOf = (s) => {
  const own = Object.fromEntries(Object.entries(s.queries).filter(([k]) => !k.startsWith(EVERY)));
  const every = Object.keys(s.queries).filter((k) => k.startsWith(EVERY)).length;
  return { ...own, ...(every ? { [`${EVERY}<object>`]: `one query without a filter for each of ${every} objects` } : {}) };
};
/** The registration that makes a stream a witness of everything: one unfiltered query per object, `every:<object>`. */
export const listenToAll = async (stream, objects) => { for (const o of objects) await stream.add(`${EVERY}${o}`, o); };

const save = (name, record) => {
  const whole = JSON.stringify(record); const used = [...names].filter(([k]) => whole.includes(k));
  if (used.length > 0) record.names = Object.fromEntries(used);
  const text = `${JSON.stringify(scrub(record), null, 1)}\n`;
  if (/eyJ[A-Za-z0-9_-]+\.eyJ/.test(text)) throw new Error(`${name}: a token is still in the text`);
  fs.writeFileSync(path.join(out, part, `${name}.json`), text);
};
export const writeJson = save;

/**
 * Runs `body(c)` and writes `<part>/<id>.json`: the calls with their times, then every frame that came to any open stream from the start of the case until
 * `c.silence()` ended. A frame that is byte for byte the one another stream got (but for the id of the stream) is named instead of repeated.
 */
export const kase = async (id, title, body, { note, repeat = 5 } = {}) => {
  for (let attempt = 1; ; attempt++) {
    await settled();
    const steps = []; const writes = []; let waited = null; const extra = {}; const begin = Date.now(); const already = new Map(openStreams().map((s) => [s, s.frames.length]));
    const step = (label, who, request, r) => { steps.push({ step: label, as: describeCaller(who), request, sentAt: iso(r.sentAt), answeredAt: iso(r.answeredAt), tookMs: r.answeredAt - r.sentAt, response: { status: r.status, body: r.json } }); return r; };
    const c = {
      note: (n) => { note = note ? `${note} ${n}` : n; },
      say: (key, value) => { extra[key] = value; },
      /** A GraphQL call that is part of the case. `quiet` leaves the answer's body out of the recording. */
      gql: async (label, caller, query, variables, { write = true, session, ...more } = {}) => {
        const r = await gql(session ?? (caller ? await as(caller) : null), query, variables, more);
        if (write) writes.push(r);
        return step(label, caller, { method: 'POST', path: more.route ?? '/graphql', query: squash(query), variables }, r);
      },
      rest: async (label, caller, method, route, data, { write = method !== 'GET' } = {}) => {
        const r = await call({ session: await as(caller), method, route, body: data }); if (write) writes.push(r);
        return step(label, caller, { method, path: route, ...(data === undefined ? {} : { body: data }) }, r);
      },
      /** Waits until no stream has been sent anything but heartbeats for `seconds`, counted from the last write or frame. */
      silence: async (seconds = 30, limit = 240) => {
        const t0 = Date.now();
        for (;;) {
          const since = Math.max(t0, lastFrameAt(), ...writes.map((w) => w.answeredAt));
          if (Date.now() - since >= seconds * 1000) break;
          if (Date.now() - t0 > limit * 1000) { extra.stillComing = true; break; }
          await sleep(200);
        }
        waited = { silenceSeconds: seconds, sinceLastWriteSeconds: Math.round((Date.now() - Math.max(begin, ...writes.map((w) => w.answeredAt))) / 1000) };
      },
      /** The record events a stream got in this case so far. */
      events: (s) => s.frames.slice(already.get(s) ?? 0).flatMap((f, i) => (f.data?.data?.onEventSubscription?.objectRecordEventsWithQueryIds ?? []).map((e) => ({ ...e, at: f.at, frame: i }))),
      frames: (s) => s.frames.slice(already.get(s) ?? 0),
    };
    try {
      const result = await body(c);
      const seen = []; const frames = [];
      const during = [...ever].filter((s) => s.closedAt === undefined || s.closedAt >= begin);
      for (const s of during) {
        let n = 0;
        for (const f of s.frames.slice(already.get(s) ?? 0)) {
          n += 1; const w = writes.filter((x) => x.sentAt <= f.at).at(-1);
          const plain = JSON.stringify(f.data ?? f.raw ?? null).split(s.id || '<no id>').join('<stream>'); const twin = f.kind === 'frame' ? seen.find((x) => x.plain === plain) : undefined; const name = `${s.name}#${n}`;
          if (!twin) seen.push({ plain, name });
          frames.push({ frame: name, at: iso(f.at), ...(w ? { afterSentMs: f.at - w.sentAt, afterAnswerMs: f.at - w.answeredAt } : {}), ...(f.kind === 'frame' ? { event: f.event } : { kind: f.kind }), ...(twin ? { sameAs: twin.name } : f.data === undefined ? { raw: f.raw } : { data: f.data }), atMs: f.at });
        }
      }
      frames.sort((a, b) => a.atMs - b.atMs); for (const f of frames) delete f.atMs;
      const held = during.map((s) => ({ stream: s.name, of: describeCaller(s.caller), id: s.id, ...(s.locale === 'en' ? {} : { locale: s.locale }), queries: queriesOf(s), framesInThisCase: s.frames.slice(already.get(s) ?? 0).filter((f) => f.kind === 'frame').length }));
      save(id, { case: `${part}/${id}`, title, ...(note ? { note } : {}), ...(attempt > 1 ? { attempt } : {}), streams: held, steps, ...(waited ? { waited } : {}), frames, ...extra });
      console.log(`  ${part}/${id}: ${steps.map((s) => `${s.response.status}${s.response.body?.errors ? `!${s.response.body.errors[0].extensions?.subCode ?? s.response.body.errors[0].extensions?.code ?? ''}` : ''}`).slice(0, 12).join(' ')} | ${held.map((h) => `${h.stream} ${h.framesInThisCase}`).join(', ')}`);
      return result;
    } catch (e) {
      if (!(e instanceof Slow) || attempt >= repeat) throw new Error(`${part}/${id}: ${e.message}`, { cause: e });
      console.log(`  ${part}/${id}: the database was too slow, the case is begun again`); await sleep(15000);
    }
  }
};
