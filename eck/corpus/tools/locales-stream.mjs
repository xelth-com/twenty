// WP-083: opens an event stream as the frontend does, listens for a moment and closes it. The stream's id is masked in what came.
import http from 'node:http';

const QUERY = `subscription OnEventSubscription($eventStreamId: String!) { onEventSubscription(eventStreamId: $eventStreamId) {
  eventStreamId objectRecordEventsWithQueryIds { queryIds } metadataEvents { type metadataName recordId } queueJobEvents { jobId } } }`;

export const openStream = (url, { host, token, locale, milliseconds = 3000 }) => new Promise((resolve, reject) => {
  const { hostname, port } = new URL(url); const id = crypto.randomUUID();
  const headers = { 'content-type': 'application/json', accept: 'text/event-stream', host, origin: `http://${host}`, authorization: `Bearer ${token}`, ...(locale === undefined ? {} : { 'x-locale': locale }) };
  const req = http.request({ hostname, port, path: '/metadata', method: 'POST', headers }, (res) => {
    let text = ''; let ended = false; res.setEncoding('utf8');
    const done = () => { req.destroy(); resolve({ status: res.statusCode, type: res.headers['content-type'], ended, text: text.replaceAll(id, '<stream>') }); };
    const timer = setTimeout(done, milliseconds);
    res.on('data', (c) => { text += c; }); res.on('end', () => { ended = true; clearTimeout(timer); done(); });
    res.on('error', () => {});
  });
  const late = setTimeout(() => req.destroy(new Error('no answer in 60 s')), 60000);
  req.on('response', () => clearTimeout(late));
  req.on('error', reject);
  req.end(JSON.stringify({ operationName: 'OnEventSubscription', query: QUERY, variables: { eventStreamId: id } }));
});
