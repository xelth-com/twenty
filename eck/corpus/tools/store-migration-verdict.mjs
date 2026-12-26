// WP-071 stage 2b-2b: the verdict on a migrated store. Two reports of `crm-storediff` are read:
//
//   --control  the pre-upgrade control: the LIVE store (A) against the import of the twin stack before its upgrade (B): what the
//              engine's native edits differ in from the reference's own (instants, ids the reference makes, its side effects);
//   --final    the migrated store (A) against the import of the upgraded twin stack = the expected store (B).
//
//   node eck/corpus/tools/store-migration-verdict.mjs --control control.json --final final.json [--out verdict.json]
//
// A difference of the final report passes when it is (1) CARRIED: the control listed it and names the same rows (the digests of the
// ids equal), or (2) a RANDOM class of doc 18 section 5 (rules below, each with its reason): what two upgrade runs of one dump
// make differently. Anything else is a finding with its type, key and one id. Only counts and ids are read; the reports hold no value
// of a record.
import fs from 'node:fs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const control = JSON.parse(fs.readFileSync(opt('control', ''), 'utf8'));
const final = JSON.parse(fs.readFileSync(opt('final', ''), 'utf8'));

// The RANDOM classes of doc 18 section 5 (the proof stage 2b-2 should use), as rules over (part, type, path). A rule that is not in
// that table is not here.
const REFERENCE_OWNED_UPDATES = /^(Field|NavigationMenuItem|CommandMenuItem|PageLayoutWidget|Object|Index|Skill|Role|Agent|Application|ApplicationContentItem|Workspace|MarketplaceApp|FrontComponent)$/;
const RULES = [
  { name: 'new ids of rows the upgrade made (RANDOM: re-identified by universalIdentifier or content key, equal but for the id)', test: (c) => c.kind === 'reidentified' && c.part !== 'records' },
  { name: 'the instant the upgrade updated a row (U4, U7-U9)', test: (c) => ((c.part === 'state_entities' && REFERENCE_OWNED_UPDATES.test(c.type)) || (c.part === 'view_rows' && c.type === 'navigationMenuItem')) && /(^|\.)updatedAt$/.test(c.path) },
  { name: 'the instant of the compacted LIST view (U5)', test: (c) => c.part === 'view_rows' && c.type === 'view' && /(^|\.)updatedAt$/.test(c.path) },
  { name: 'STACK: the host the reference serves from (logoUrl, subdomainUrl)', test: (c) => /(^|\.)(logoUrl|subdomainUrl)$/.test(c.path) },
  { name: 'the instant the upgrade made a row (createdAt, updatedAt of a re-identified row: two upgrade runs of one dump)', test: (c) => c.kind === 'reidentified-changed' && ['state_entities', 'view_rows'].includes(c.part) && /^(createdAt|updatedAt)$/.test(c.path) },
  { name: 'CURSORS: the embedded `fields` / `indexMetadatas` connection of an Object that gained fields or indexes (U3), cursors of the new rows (doc 18 section 5: the `objects` cursors)', test: (c) => c.part === 'state_entities' && c.type === 'Object' && /^(fields|indexMetadatas)\./.test(c.path) },
  { name: 'a count over the last 14 days moves with the day the import was made (agentRunSummaries.runCountLast14Days: new class, not in doc 18 section 5)', test: (c) => c.part === 'roots' && c.type === 'agentRunSummaries' && /runCountLast14Days/.test(c.path) },
  { name: 'EXTERNAL: the marketplace catalogue, read by the reference from the registry on the day', test: (c) => (c.type === 'MarketplaceApp' && /^only-/.test(c.kind)) || (c.type === 'findManyMarketplaceApps' && /\(length\)/.test(c.path)) },
  { name: 'K10: the metadata version counter', test: (c) => c.type === 'Workspace' && /(^|\.)metadataVersion$/.test(c.path) },
  { name: 'ORDER: the order of a list the reference makes by its heap (U15)', test: (c) => /\(order only\)|\(length and order\)/.test(c.path) },
  { name: 'ORDER: the place of a view row among the rows (`$ord`)', test: (c) => c.part === 'view_rows' && /\$ord/.test(c.path) },
  { name: 'the cursors of `objects` and the roots of random ids (RANDOM)', test: (c) => c.part === 'roots' && /^(objects|findManyObjects)/.test(c.type) },
  { name: 'marks: the migration\'s own instant, generation and revision (doc 18 section 5)', test: (c) => c.part === 'marks' && /^(crm_state_mark:|crm_import_mark:)/.test(c.type) && /(^|\.)(at|generation|revision|model_revision)$/.test(c.path) },
  { name: 'marks: the tokens, `next_ord` and the field group order of the control record (RANDOM tokens: every collection differs)', test: (c) => c.part === 'marks' && /^crm_state_control:/.test(c.type) },
  { name: 'marks: the store origin (its journal goes on)', test: (c) => c.part === 'marks' && /^crm_meta:/.test(c.type) && /(^|\.)origin$/.test(c.path) },
];

const findings = [];
const classes = new Map(); // class -> { count, where: Set }
const note = (cls, c, n = 1) => {
  const entry = classes.get(cls) ?? { count: 0, where: new Set() };
  entry.count += n;
  entry.where.add(`${c.part}/${c.type}`);
  classes.set(cls, entry);
};
const verdictOf = (c) => {
  if (c.carried) return 'carried (the control lists the same rows)';
  const rule = RULES.find((r) => r.test(c));
  return rule ? `random: ${rule.name}` : null;
};
const controlType = (part, type) => control.parts?.[part]?.[type] ?? {};

// K5 (doc 18 section 4.3): the views of an inbox channel, their filters and view fields are made by the upgrade from rows outside the
// store (the channel); two upgrade runs of one dump make the same NUMBER of them with other ids and no key to pair them by. The class holds
// only when the two sides hold as many (views, view fields, filters), and the rows that follow them (the content items of the application,
// the `getViewFieldGroups` roots by view) are the same number again, beyond what the control already listed.
const finalType = (part, type) => final.parts?.[part]?.[type] ?? {};
const K5_ROWS = ['view', 'viewField', 'viewFilter', 'viewSort'];
const k5Balanced = () => K5_ROWS.every((type) => {
  const t = finalType('view_rows', type);
  const ctl = controlType('view_rows', type);
  return (t.only_in_a ?? 0) === (t.only_in_b ?? 0) && (ctl.only_in_a ?? 0) === 0 && (ctl.only_in_b ?? 0) === 0;
});
const k5Class = (part, type, side, t, ctl) => {
  const n = t[`only_in_${side}`];
  const name = 'K5: the inbox channel views, their filters and view fields, made by the upgrade (new ids, no key to pair them by; as many on each side)';
  if (part === 'view_rows' && K5_ROWS.includes(type) && k5Balanced()) return { cls: name, random: n, carried: 0 };
  if (!k5Balanced()) return null;
  const viewsAndFields = (finalType('view_rows', 'view').only_in_a ?? 0) + (finalType('view_rows', 'viewField').only_in_a ?? 0);
  const views = finalType('view_rows', 'view').only_in_a ?? 0;
  const [expected, tag] = type === 'ApplicationContentItem' && part === 'state_entities' ? [viewsAndFields, 'content items'] : type === 'getViewFieldGroups' && part === 'roots' ? [views, 'roots'] : [null, null];
  if (expected === null) return null;
  const beyond = n - (ctl[`only_in_${side}`] ?? 0);
  if (beyond !== expected) return null;
  return { cls: `K5: the ${tag} that follow the inbox channel views`, random: beyond, carried: ctl[`only_in_${side}`] ?? 0 };
};

// The fields of the indexes the upgrade made (v2.74.0): several of one index have one content key, so they are not paired. They pass only
// when every one of them is named by a re-identified index, as many on each side.
const indexFieldClass = (part, type, kind) => {
  if (part !== 'state_entities' || !['Index', 'IndexField'].includes(type)) return null;
  const f = finalType('state_entities', 'IndexField');
  const named = finalType('state_entities', 'Index').reidentified?.changed_keys?.['indexFieldMetadataList[].id'] ?? 0;
  const n = f.only_in_a ?? 0;
  if (n === 0 || n !== (f.only_in_b ?? 0) || n !== named) return null;
  if (type === 'Index' && kind !== 'reidentified-changed') return null;
  return 'the fields of the indexes the upgrade made (one content key for several, as many on each side, each named by its index)';
};

for (const [part, types] of Object.entries(final.parts)) {
  for (const [type, t] of Object.entries(types)) {
    const ctl = controlType(part, type);
    const consider = (c, n, example) => {
      const cls = verdictOf(c) ?? (/^only-/.test(c.kind) || c.path === 'indexFieldMetadataList[].id' ? indexFieldClass(part, type, c.kind) : null);
      if (cls) note(cls, c, n);
      else findings.push({ part, type, kind: c.kind, path: c.path, count: n, example });
    };
    for (const [path, n] of Object.entries(t.changed_keys ?? {})) {
      const carried = ctl.changed_digests?.[path] !== undefined && ctl.changed_digests[path] === t.changed_digests?.[path];
      consider({ part, type, path, kind: 'changed', carried }, n, t.examples?.[path]?.[0]?.id);
    }
    const r = t.reidentified ?? {};
    const reidentified = (r.by_universal_identifier ?? 0) + (r.by_content_key ?? 0) + (r.by_mapped_id ?? 0);
    if (reidentified > 0) consider({ part, type, path: '(re-identified rows)', kind: 'reidentified', carried: false }, reidentified);
    for (const [path, n] of Object.entries(r.changed_keys ?? {})) {
      if (path === 'id') continue;
      const carried = ctl.reidentified?.changed_digests?.[path] !== undefined && ctl.reidentified.changed_digests[path] === r.changed_digests?.[path];
      consider({ part, type, path, kind: 'reidentified-changed', carried }, n, r.examples?.[path]?.[0]?.id);
    }
    const ambiguous = (r.ambiguous ?? 0) > 0 ? indexFieldClass(part, type, 'ambiguous') : null;
    if (ambiguous) note(ambiguous, { part, type }, r.ambiguous);
    else if ((r.ambiguous ?? 0) > 0) findings.push({ part, type, kind: 'ambiguous keys', path: '', count: r.ambiguous });
    for (const side of ['a', 'b']) {
      const n = t[`only_in_${side}`] ?? 0;
      if (n === 0) continue;
      const k5 = k5Class(part, type, side, t, ctl);
      if (k5) { note(k5.cls, { part, type }, k5.random); if (k5.carried > 0) note('carried (the control lists the same rows)', { part, type }, k5.carried); continue; }
      const carried = ctl[`only_in_${side}_digest`] !== undefined && ctl[`only_in_${side}_digest`] === t[`only_in_${side}_digest`];
      consider({ part, type, path: `(only in ${side.toUpperCase()})`, kind: `only-${side}`, carried }, n, t[`only_in_${side}_ids`]?.[0]);
    }
    if (t.common_order_kept === false) {
      // the reference moves a row it updates to the end of its listing and the engine updates it in place: the control shows it too
      if (ctl.common_order_kept === false) note('carried (the control also shows the common rows in another order)', { part, type }, 1);
      else findings.push({ part, type, kind: 'order', path: 'the rows both hold are not in the same order', count: 1 });
    }
  }
}
for (const [name, m] of Object.entries(final.marks ?? {})) {
  if (m.equal || (!m.in_a && !m.in_b)) continue;
  if (!m.in_a || !m.in_b) { findings.push({ part: 'marks', type: name, kind: m.in_a ? 'only in A' : 'only in B', path: '', count: 1 }); continue; }
  const ctlMark = control.marks?.[name];
  const ctlKeys = new Set((ctlMark?.changes ?? []).map((x) => x.key));
  for (const change of m.changes) {
    const cls = ctlKeys.has(change.key) ? 'carried (the control lists the same key)' : verdictOf({ part: 'marks', type: name, path: change.key, kind: 'mark', carried: false });
    if (cls) note(cls, { part: 'marks', type: name }, 1);
    else findings.push({ part: 'marks', type: name, kind: 'mark', path: change.key, count: 1 });
  }
}

const out = {
  control: control.a + ' against ' + control.b,
  final: final.a + ' against ' + final.b,
  classes: [...classes].map(([name, v]) => ({ class: name, count: v.count, where: [...v.where].sort() })).sort((x, y) => y.count - x.count),
  findings,
  pass: findings.length === 0,
};
const outFile = opt('out', '');
if (outFile) fs.writeFileSync(outFile, `${JSON.stringify(out, null, 2)}\n`);
for (const c of out.classes) console.log(`${String(c.count).padStart(7)}  ${c.class}  [${c.where.slice(0, 6).join(', ')}${c.where.length > 6 ? ', ...' : ''}]`);
console.log(out.pass ? 'PASS: every difference is carried or a RANDOM class' : `${findings.length} FINDINGS`);
for (const f of findings.slice(0, 60)) console.log(`  FINDING ${f.part}/${f.type}: ${f.kind} ${f.path} x${f.count}${f.example ? ` (e.g. ${f.example})` : ''}`);
process.exit(out.pass ? 0 : 1);
