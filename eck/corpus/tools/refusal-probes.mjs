// WP-071 stage 2b-2b: the native view writes that `crm-migrate` must refuse, made through OUR v2.59.3 gateway (no reference is asked).
//
//   node eck/corpus/tools/refusal-probes.mjs --case removed-object|list-view --definitions <definitions.json> \
//        --b http://127.0.0.1:3498 --b-host 127.0.0.1:3498 --b-key-file <key of ours, Admin role>
//
// `removed-object`: a table view on `workflowVersion`, an object the v2.65.1 release removes.
// `list-view`: the gateway refuses a view of type LIST by name (`view-type`), so a table view on `person` is made natively and the
// program `store_edit make-view-list` (crm-migrate's examples) turns the stored row into a LIST view: the one store a native LIST view
// could not otherwise exist in (the migration's compaction rule would give it an instant the engine cannot know).
// The request is the frontend's CreateView document (`contract/v2.59.3/view-writes/`); the answer is printed as served / refused / error.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import { loadDefinitions } from './twin-cases.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const lib = loadDefinitions(path.resolve(opt('definitions', '')));
const key = fs.readFileSync(opt('b-key-file', ''), 'utf8').trim();
const gesture = JSON.parse(fs.readFileSync(path.join(ECK, 'contract', 'v2.59.3', 'view-writes', 'gestures', 'G.tbl.createView.json'), 'utf8'));
const query = gesture.request.query;
const which = opt('case', '');
const spec = { 'removed-object': { object: 'workflowVersion', type: 'TABLE' }, 'list-view': { object: 'person', type: 'TABLE' } }[which];
if (!spec) throw new Error('--case is removed-object or list-view');
const object = lib.object(spec.object);
if (!object) throw new Error(`no object ${spec.object} in the definitions`);
const input = { id: 'e0d17000-0000-4000-8000-0000000000f1', name: `ed2b probe ${which}`, icon: 'IconTable', key: null, type: spec.type, objectMetadataId: object.id, visibility: 'WORKSPACE' };
const res = await fetch(`${opt('b', '')}/metadata`, { method: 'POST', headers: { 'content-type': 'application/json', host: opt('b-host', ''), authorization: `Bearer ${key}` }, body: JSON.stringify({ operationName: 'CreateView', query, variables: { input } }) });
const json = await res.json();
const error = json.errors?.[0];
console.log(error ? `${error.extensions?.code === 'eck_unsupported' ? 'REFUSED' : 'ERROR'}: ${String(error.message).slice(0, 200)}` : `served: view ${json.data?.createView?.id} of type ${json.data?.createView?.type}`);
