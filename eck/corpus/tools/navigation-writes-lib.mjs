// Shared code of the WP-075 tools (`navigation-writes-observe.mjs`, `navigation-twin.mjs`, `navigation-live-twin.mjs`): the documents the
// stock frontend sends for navigation menu items, a session of several callers with their event streams, the reads around a write.
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import { sleep, CONTRACT_DIR } from './lib.mjs';
import * as L from './perm-lib.mjs';
import { corpusRequests, stateReads, uuid } from './view-writes-lib.mjs';

const requests = corpusRequests();
const recorded = (name) => {
  const r = requests.find((x) => x.request.body?.operationName === name);
  if (!r) throw new Error(`the corpus has no ${name}`);
  return r.request.body.query;
};
/** The read of the menu as the corpus recorded it; the mutations are the frontend's source with the same fragments. */
export const FIND_MANY = recorded('FindManyNavigationMenuItems');
const fragments = FIND_MANY.slice(FIND_MANY.indexOf('\n\nfragment '));
const mutation = (head, field) => `mutation ${head} {\n  ${field} {\n    ...NavigationMenuItemQueryFields\n    __typename\n  }\n}${fragments}`;
export const DOCS = {
  CreateManyNavigationMenuItems: mutation('CreateManyNavigationMenuItems($inputs: [CreateNavigationMenuItemInput!]!)', 'createManyNavigationMenuItems(inputs: $inputs)'),
  UpdateManyNavigationMenuItems: mutation('UpdateManyNavigationMenuItems($inputs: [UpdateOneNavigationMenuItemInput!]!)', 'updateManyNavigationMenuItems(inputs: $inputs)'),
  DeleteManyNavigationMenuItems: mutation('DeleteManyNavigationMenuItems($ids: [UUID!]!)', 'deleteManyNavigationMenuItems(ids: $ids)'),
  ResetNavigationMenuHomeToDefault: mutation('ResetNavigationMenuHomeToDefault', 'resetNavigationMenuHomeToDefault'),
};
export const FIELD = Object.fromEntries(Object.keys(DOCS).map((n) => [n, n[0].toLowerCase() + n.slice(1)]));
export const SUBSCRIPTION = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'view-writes/events/V.stream.admin.json'), 'utf8')).subscription;
export const START_UP_READS = stateReads(requests).list;
export const MINIMAL = START_UP_READS.find((r) => r.name === 'FindMinimalMetadata');
export const GET_ONE = `query GetNavigationMenuItem($id: UUID!) {\n  navigationMenuItem(id: $id) {\n    ...NavigationMenuItemQueryFields\n    __typename\n  }\n}${fragments}`;

/** One target (the reference or our gateway): requests, sign-ins and event streams. `client` is `perm-lib.mjs` or an object of its shape. */
export const openStream = async (target, token, locale = 'en') => {
  const streamId = uuid();
  const payload = JSON.stringify({ operationName: 'OnEventSubscription', query: SUBSCRIPTION, variables: { eventStreamId: streamId } });
  const st = { frames: [], status: null, closed: false, opened: Date.now() };
  let buf = '';
  const url = new URL(target.url);
  const req = http.request({ host: url.hostname, port: url.port, path: '/metadata', method: 'POST', agent: false,
    headers: { host: target.host, origin: `http://${target.host}`, accept: 'text/event-stream', 'content-type': 'application/json', 'x-locale': locale, authorization: `Bearer ${token}`, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    st.status = res.statusCode;
    res.setEncoding('utf8');
    res.on('data', (chunk) => {
      buf += chunk;
      for (let at; (at = buf.indexOf('\n\n')) >= 0;) {
        const block = buf.slice(0, at); buf = buf.slice(at + 2);
        const data = block.split('\n').find((l) => l.startsWith('data: '));
        if (block.includes('event: next') && data) st.frames.push({ t: Date.now(), data: JSON.parse(data.slice(6)) });
      }
    });
    res.on('end', () => { st.closed = true; });
  });
  req.on('error', () => { st.closed = true; });
  req.end(payload);
  st.close = () => req.destroy();
  // long enough to tell a slow answer from one that never comes
  for (let i = 0; i < 1200 && !st.frames.length && !st.closed; i++) await sleep(100);
  st.openedAfter = Date.now() - st.opened;
  if (st.status !== 200 || !st.frames.length) throw Object.assign(new Error(`a stream did not open in ${st.openedAfter} ms: status ${st.status}, ${st.closed ? 'closed' : 'no answer'}`), { status: st.status, frames: st.frames.map((f) => f.data) });
  return st;
};
/** The frames after `from` that hold a metadata event about navigation items, each as its list of events. */
export const navigationFrames = (st, from) => st.frames.slice(from).map((f) => (f.data?.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.metadataName === 'navigationMenuItem')).filter((e) => e.length);

export const hashesOf = (body) => Object.fromEntries((body?.data?.minimalMetadata?.collectionHashes ?? []).map((h) => [h.collectionName, h.hash]));
/** Collections both reads list and whose token differs. */
export const movedHashes = (a, b) => Object.keys(b).filter((k) => k in a && a[k] !== b[k]).sort();
export { L, uuid };
