// WP-066 part C, executed against our gateway: the live-update stream and its registry as a browser uses them - the stream opens with the comment and
// the one empty `next`; a registration on the caller's own stream answers true and on another session's or an unknown stream false; a request with no caller
// is refused by the gate; the ninth stream of a session is a named refusal; the stream ends at the next keep-alive tick after its session is signed out.
//
//   node eck/corpus/tools/stream-check.mjs --ours http://127.0.0.1:3480 --password-file <file>     (two seeded members; sessions are signed out)
import fs from 'node:fs';
const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };

const pw = fs.readFileSync(opt('password-file'), 'utf8').trim();
const O = opt('ours', 'http://127.0.0.1:3480');
const post=async(q,tok,vars)=>{const r=await fetch(O+'/metadata',{method:'POST',headers:{'content-type':'application/json',origin:O,...(tok?{authorization:'Bearer '+tok}:{})},body:JSON.stringify({query:q,variables:vars})});return {status:r.status,body:await r.json()};};
const login=async(email)=>{const a=await post(`mutation { getLoginTokenFromCredentials(email: "${email}", password: ${JSON.stringify(pw)}, origin: "${O}") { loginToken { token } } }`);
 const b=await post(`mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(a.body.data.getLoginTokenFromCredentials.loginToken.token)}, origin: "${O}") { tokens { accessOrWorkspaceAgnosticToken { token } } } }`); return b.body.data.getAuthTokensFromLoginToken.tokens.accessOrWorkspaceAgnosticToken.token;};
const t1=await login('tim@apple.dev'), t2=await login('jane.austen@apple.dev');
const sub='subscription OnEventSubscription($eventStreamId: String!) { onEventSubscription(eventStreamId: $eventStreamId) { eventStreamId objectRecordEventsWithQueryIds { queryIds } metadataEvents { type } queueJobEvents { jobId } } }';
const id=crypto.randomUUID(); const t0=Date.now(); const frames=[]; let ended=null;
const res=await fetch(O+'/metadata',{method:'POST',headers:{'content-type':'application/json',accept:'text/event-stream',origin:O,authorization:'Bearer '+t1},body:JSON.stringify({operationName:'OnEventSubscription',query:sub,variables:{eventStreamId:id}})});
console.log('stream', res.status, res.headers.get('content-type'), res.headers.get('cache-control'));
(async()=>{ const rd=res.body.getReader(); const dec=new TextDecoder(); for(;;){ const {done,value}=await rd.read(); if(done){ended=Date.now()-t0;break;} frames.push([Date.now()-t0,dec.decode(value)]); } })();
await new Promise(r=>setTimeout(r,1000));
const add='mutation AddQueryToEventStream($input: AddQuerySubscriptionInput!) { addQueryToEventStream(input: $input) }';
const inp=(sid)=>({input:{eventStreamId:sid,queryId:'q1',operationSignature:{objectNameSingular:'person',variables:{}}}});
console.log('add own      ', JSON.stringify((await post(add,t1,inp(id))).body));
console.log('add by other ', JSON.stringify((await post(add,t2,inp(id))).body));
console.log('add unknown  ', JSON.stringify((await post(add,t1,inp(crypto.randomUUID()))).body));
console.log('add no caller', JSON.stringify((await post(add,null,inp(id))).body).slice(0,120));
console.log('remove own   ', JSON.stringify((await post('mutation R($input: RemoveQueryFromEventStreamInput!) { removeQueryFromEventStream(input: $input) }',t1,{input:{eventStreamId:id,queryId:'q1'}})).body));
// the cap: 8 per session
let refused=null; const extra=[];
for(let i=0;i<9;i++){ const r=await fetch(O+'/metadata',{method:'POST',headers:{'content-type':'application/json',accept:'text/event-stream',origin:O,authorization:'Bearer '+t2},body:JSON.stringify({query:sub,operationName:'OnEventSubscription',variables:{eventStreamId:crypto.randomUUID()}})}); const ct=r.headers.get('content-type'); if(!/event-stream/.test(ct)){ refused=(await r.text()).slice(0,200); break;} extra.push(r); }
console.log('streams opened by the second session before the refusal:', extra.length, refused);
for(const r of extra) r.body.cancel();
console.log('signOut', JSON.stringify((await post('mutation { signOut }',t1)).body));
const t=Date.now(); while(ended===null && Date.now()-t<20000) await new Promise(r=>setTimeout(r,500));
console.log('stream ended after sign-out:', ended!==null, 'at', ended, 'ms; frames:', frames.map(f=>f[0]+'ms '+JSON.stringify(f[1]).slice(0,60)).join(' | '));
await post('mutation { signOut }',t2);
