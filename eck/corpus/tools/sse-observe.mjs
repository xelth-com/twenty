// WP-066 part C: what the reference's live-update stream sends, and when. Signs the demo member in (one session), opens the stream the way the
// frontend does (POST /metadata, `Accept: text/event-stream`, the subscription `OnEventSubscription`), registers one query with
// `AddQueryToEventStream`, lists every frame with its arrival time for a few seconds, removes the query, closes the stream and signs out.
// Prints frame shapes only (the stream id is random, tokens are never printed).
//
//   node eck/corpus/tools/sse-observe.mjs [--seconds 12] [--reference http://127.0.0.1:3411]
import http from 'node:http';
import { makeClient, signIn, HOST, ORIGIN } from './ref-client.mjs';
import { DEMO_EMAIL, DEMO_PASSWORD, sleep, REFERENCE_URL } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const SECONDS = Number(opt('seconds', '12'));
const REF = new URL(opt('reference', REFERENCE_URL));
const QUERY = `subscription OnEventSubscription($eventStreamId: String!) {
    onEventSubscription(eventStreamId: $eventStreamId) {
      eventStreamId
      objectRecordEventsWithQueryIds { objectRecordEvent { action objectNameSingular recordId userId workspaceMemberId properties { updatedFields before after diff } } queryIds }
      metadataEvents { type metadataName recordId updatedCollectionHash properties { updatedFields before after diff } }
      queueJobEvents { jobId state attemptsMade failedReason progress enqueuedAt startedAt finishedAt }
    }
  }`;
const client = makeClient({ reference: REF.href, perMinute: 20 });
const login = await signIn(client, DEMO_EMAIL, DEMO_PASSWORD);
if (!login.token) { console.log('sign-in failed:', login.error); process.exit(1); }
const token = login.token;
const streamId = crypto.randomUUID();
const t0 = Date.now();
const frames = [];
const req = http.request({ host: REF.hostname, port: REF.port, path: '/metadata', method: 'POST',
  headers: { 'content-type': 'application/json', accept: 'text/event-stream', host: HOST, origin: ORIGIN, authorization: `Bearer ${token}` } }, (res) => {
  console.log('stream: HTTP', res.statusCode, res.headers['content-type'], 'cache-control:', res.headers['cache-control'], 'connection:', res.headers.connection, 'transfer-encoding:', res.headers['transfer-encoding']);
  res.setEncoding('utf8');
  res.on('data', (c) => { frames.push({ at: Date.now() - t0, text: c }); });
  res.on('end', () => console.log('stream ended by the server at', Date.now() - t0, 'ms'));
});
req.on('error', (e) => console.log('stream error', e.message));
req.end(JSON.stringify({ operationName: 'OnEventSubscription', query: QUERY, variables: { eventStreamId: streamId } }));
await sleep(1500);
const add = await client.post('/metadata', { operationName: 'AddQueryToEventStream', query: 'mutation AddQueryToEventStream($input: AddQuerySubscriptionInput!) { addQueryToEventStream(input: $input) }',
  variables: { input: { eventStreamId: streamId, queryId: 'wp066-probe', operationSignature: { objectNameSingular: 'person', variables: {} } } } }, token);
console.log('add:', add.status, JSON.stringify(add.body));
const addBad = await client.post('/metadata', { operationName: 'AddQueryToEventStream', query: 'mutation AddQueryToEventStream($input: AddQuerySubscriptionInput!) { addQueryToEventStream(input: $input) }',
  variables: { input: { eventStreamId: crypto.randomUUID(), queryId: 'wp066-probe', operationSignature: { objectNameSingular: 'person', variables: {} } } } }, token);
console.log('add to a stream that does not exist:', addBad.status, JSON.stringify(addBad.body).slice(0, 400));
await sleep(SECONDS * 1000);
const rem = await client.post('/metadata', { operationName: 'RemoveQueryFromEventStream', query: 'mutation RemoveQueryFromEventStream($input: RemoveQueryFromEventStreamInput!) { removeQueryFromEventStream(input: $input) }',
  variables: { input: { eventStreamId: streamId, queryId: 'wp066-probe' } } }, token);
console.log('remove:', rem.status, JSON.stringify(rem.body));
req.destroy();
for (const f of frames) console.log(`frame +${f.at}ms`, JSON.stringify(f.text).slice(0, 400));
const out = await client.post('/metadata', { query: 'mutation { signOut }' }, token);
console.log('signOut:', out.status, JSON.stringify(out.body).slice(0, 200));
