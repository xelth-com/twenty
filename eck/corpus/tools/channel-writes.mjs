// WP-071 stage 7 (F18-1, F19-2): what the reference answers to a write of a part of a calendar event or a message, by how much of it the
// caller is shown: `hidden` (a channel at NONE), `part` (METADATA), `whole`, and `none` (a row on no channel, the recorded case).
// It makes and destroys rows: for a disposable stack only (`ECK_DISPOSABLE=<port>`), one channel of each kind set to NONE before (`channel-set.mjs`).
//
//   ECK_CONTRACT_VERSION=v2.74.0 ECK_REFERENCE=http://127.0.0.1:<port> ECK_PERM_HOST=localhost:<port> ECK_DISPOSABLE=<port> \
//     node eck/corpus/tools/channel-writes.mjs --password-file <file> --key-file <file> --out <file>
//
// A member may not create a `callRecording` on an event or an `attachment` on a message. `--hang make` makes free ones and prints the SQL that
// hangs them there; after it was run, `--hang ask` asks the writes of them, and a create there by every caller.
import fs from 'node:fs';
import { CALLERS, REFERENCE, gql, keyOf, setPerMinute, signIn, signOut } from './perm-lib.mjs';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : ''; };
if (process.env.ECK_DISPOSABLE !== String(REFERENCE.port)) throw new Error('ECK_DISPOSABLE does not name this stack');
setPerMinute(55);
const password = fs.readFileSync(opt('password-file'), 'utf8').trim();
const PLACEHOLDER = 'FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED';
const sessions = {};
for (const [who, caller] of Object.entries(CALLERS)) if (caller.email) sessions[who] = await signIn(caller.email, password);
const tokens = { key: keyOf(opt('key-file')) };
for (const [who, s] of Object.entries(sessions)) tokens[who] = s.token ?? s.access;
const ask = async (who, query) => (await gql(tokens[who], query)).body;
const WHO = ['admin', 'member', 'guest', 'demo', 'key'];

const shown = {};
const seen = async (plural, text) => {
  for (const who of WHO) {
    const rows = new Map(); let after = null;
    do {
      const page = (await ask(who, `{ ${plural}(first: 200${after ? `, after: "${after}"` : ''}) { edges { node { id ${text} } } pageInfo { hasNextPage endCursor } } }`)).data?.[plural];
      if (!page) break;
      for (const { node } of page.edges) rows.set(node.id, node[text] === PLACEHOLDER ? 'part' : 'whole');
      after = page.pageInfo.hasNextPage ? page.pageInfo.endCursor : null;
    } while (after);
    (shown[plural] ??= {})[who] = rows;
  }
};
await seen('calendarEvents', 'title');
await seen('messages', 'text');
const levelOf = (plural, id, who) => shown[plural][who].get(id) ?? 'hidden';
for (const plural of Object.keys(shown)) console.log(plural, WHO.map((who) => `${who} ${shown[plural][who].size}`).join(', '));

// few records that show every caller every level it has, each with somebody who sees it whole to make the rows
const picksOf = (plural) => {
  const patterns = new Map();
  for (const id of new Set(WHO.flatMap((who) => [...shown[plural][who].keys()]))) {
    const levels = WHO.map((who) => `${who} ${levelOf(plural, id, who)}`);
    if (['admin', 'member', 'demo'].some((who) => levels.includes(`${who} whole`))) patterns.set(levels.join(), { id, levels });
  }
  const missing = new Set([...patterns.values()].flatMap((p) => p.levels)); const picks = [];
  while (missing.size) {
    const gain = (p) => p.levels.filter((l) => missing.has(l)).length;
    const best = [...patterns.values()].reduce((x, y) => (gain(y) > gain(x) ? y : x));
    picks.push(best.id); best.levels.forEach((l) => missing.delete(l));
  }
  return picks;
};
const PARTS = [
  ['CalendarEventParticipant', 'calendarEvents', 'calendarEventId', 'handle: "eck@probe.test"', 'handle: "eck2@probe.test"'],
  ['CalendarEventTarget', 'calendarEvents', 'calendarEventId', '', null],
  ['CallRecording', 'calendarEvents', 'calendarEventId', '', null],
  ['MessageParticipant', 'messages', 'messageId', 'handle: "eck@probe.test", role: FROM', 'handle: "eck2@probe.test"'],
];
const results = [];
const told = (body) => (body.errors?.[0] ? { refused: body.errors[0].message, subCode: body.errors[0].extensions?.subCode, code: body.errors[0].extensions?.code } : { done: true });
const write = async (name, id, who, set, note) => {
  note('update', await ask(who, `mutation { update${name}(id: "${id}", data: { ${set} }) { id } }`));
  note('updateMany', await ask(who, `mutation { update${name}s(filter: { id: { eq: "${id}" } }, data: { ${set} }) { id } }`));
  note('delete', await ask(who, `mutation { delete${name}(id: "${id}") { id } }`));
};
const HUNG = [['CallRecording', 'calendarEvents', 'calendarEventId', 'position: 1'], ['Attachment', 'messages', 'targetMessageId', 'name: "eck"']];
const hang = opt('hang');
if (hang) {
  const file = opt('out').replace(/\.json$/, '.rows.json');
  if (hang === 'make') {
    const rows = [];
    for (const [name, plural, column] of HUNG) for (const on of picksOf(plural)) for (const who of WHO) {
      const made = await ask('admin', `mutation { create${name}(data: {}) { id } }`);
      if (!made.data?.[`create${name}`]) throw new Error(`${name}: ${JSON.stringify(told(made))}`);
      const id = made.data[`create${name}`].id;
      rows.push({ name, who, on, id });
      console.log(`SQL update "${name[0].toLowerCase()}${name.slice(1)}" set "${column}"='${on}' where id='${id}';`);
    }
    fs.writeFileSync(file, JSON.stringify(rows));
  } else {
    for (const { name, who, on, id } of JSON.parse(fs.readFileSync(file, 'utf8'))) {
      const [, plural, column, set] = HUNG.find((h) => h[0] === name);
      const level = levelOf(plural, on, who); const list = `${name[0].toLowerCase()}${name.slice(1)}s`;
      const note = (kind, body) => {
        const t = told(body); const value = Object.values(body.data ?? {})[0]; const rows = (value?.edges ?? (Array.isArray(value) ? value : [])).length;
        results.push({ object: name, kind, caller: who, level, ...t, ...(kind === 'read' || kind === 'updateMany' ? { rows } : {}) });
        console.log(`${name} ${kind} ${who} ${level}: ${t.done ? `done ${rows}` : `${t.subCode ?? t.code}: ${t.refused}`}`.slice(0, 220));
      };
      note('create', await ask(who, `mutation { create${name}(data: { ${column}: "${on}" }) { id } }`));
      note('read', await ask(who, `{ ${list}(filter: { id: { eq: "${id}" } }) { edges { node { id } } } }`));
      await write(name, id, who, set, note);
      note('restore', await ask(who, `mutation { restore${name}(id: "${id}") { id } }`));
      note('destroy', await ask(who, `mutation { destroy${name}(id: "${id}") { id } }`));
    }
  }
}
for (const [name, plural, column, fields, change] of hang ? [] : PARTS) {
  for (const target of [null, ...picksOf(plural)]) {
    const maker = target ? WHO.find((who) => who !== 'guest' && who !== 'key' && levelOf(plural, target, who) === 'whole') : 'admin';
    if (!maker) continue;
    const link = target ? `${column}: "${target}"` : '';
    const data = [fields, link].filter(Boolean).join(', ');
    const make = async (who) => ask(who, `mutation { create${name}(data: { ${data} }) { id } }`);
    const drop = (id) => ask(maker, `mutation { destroy${name}(id: "${id}") { id } }`);
    for (const who of WHO) {
      const level = target ? levelOf(plural, target, who) : 'none';
      const note = (kind, body) => { const t = told(body); results.push({ object: name, kind, caller: who, level, maker, ...t }); console.log(`${name} ${kind} ${who} ${level}: ${t.done ? 'done' : `${t.subCode ?? t.code}: ${t.refused}`}`.slice(0, 200)); return t; };
      const own = await make(who); note('create', own);
      if (own.data?.[`create${name}`]?.id) await drop(own.data[`create${name}`].id);
      const row = await make(maker); const id = row.data?.[`create${name}`]?.id;
      if (!id) { results.push({ object: name, kind: 'fixture', caller: maker, level, ...told(row) }); break; }
      const set = change ?? (target ? link : 'position: 1');
      await write(name, id, who, set, note);
      await ask(maker, `mutation { delete${name}(id: "${id}") { id } }`);
      note('restore', await ask(who, `mutation { restore${name}(id: "${id}") { id } }`));
      note('destroy', await ask(who, `mutation { destroy${name}(id: "${id}") { id } }`));
      await drop(id);
    }
  }
}
for (const session of Object.values(sessions)) await signOut(session);
if (hang !== 'make') fs.writeFileSync(opt('out'), `${JSON.stringify(results, null, 1)}\n`);
