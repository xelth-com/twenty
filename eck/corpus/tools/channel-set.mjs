// WP-071 stage 7: sets the visibility of one mail or calendar channel as its owner, through the API, so that the reference's worker makes the
// rules of the callers again. It writes: for a disposable stack only (`ECK_DISPOSABLE=<port>` must name the port asked).
//
//   ECK_CONTRACT_VERSION=v2.74.0 ECK_REFERENCE=http://127.0.0.1:<port> ECK_PERM_HOST=localhost:<port> ECK_DISPOSABLE=<port> \
//     node eck/corpus/tools/channel-set.mjs --password-file <file> <owner email> message|calendar <channel id> <visibility>
import fs from 'node:fs';
import { REFERENCE, firstError, gql, signIn, signOut } from './perm-lib.mjs';

const [flag, passwordFile, email, kind, id, visibility] = process.argv.slice(2);
if (flag !== '--password-file' || !visibility) throw new Error('usage: see the head of the file');
if (process.env.ECK_DISPOSABLE !== String(REFERENCE.port)) throw new Error('ECK_DISPOSABLE does not name this stack');
const name = kind === 'message' ? 'updateMessageChannel' : 'updateCalendarChannel';
const session = await signIn(email, fs.readFileSync(passwordFile, 'utf8').trim());
try {
  const answer = await gql(session.token ?? session.access, `mutation { ${name}(input: { id: "${id}", update: { visibility: ${visibility} } }) { id visibility } }`, {}, { route: '/metadata' });
  const error = firstError(answer);
  console.log(error ? `${error.extensions?.code}: ${error.message}` : JSON.stringify(answer.body.data[name]));
  process.exitCode = error ? 1 : 0;
} finally { await signOut(session); }
