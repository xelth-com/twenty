// WP-070 stage 1: derives `compat/group-by-rules.json` - the reference's refusals of a group-by document, word for word - from the
// recordings of `contract/v2.59.3/group-by/` (WP-070a, `docs/upstream/15-group-by-observed.md` section 4). The crate `crm-core` (module
// `group_by`) reads the file and holds no sentence of the reference in code.
//
//   node eck/corpus/tools/derive-groupby-rules.mjs [--write] [--check]
//
// --write  writes the file; --check  exits 1 if the committed file differs from what the recordings give; without either it prints the file.
//
// Stage 2c adds the rest of section 4 of the observation: the sentences of the grouping (a composite's parts, the fields that cannot be
// grouped, a relation's sub-field), rule 19's `orderBy` sentences (extensions `{code}` only), and the document-level duplicate root
// (`data` is `{}`: no root field is named in it).
//
// Each rule names its recordings. For every recording the script finds, in the recorded request, the value the sentence names (a field, an
// argument, a value), replaces it in the recorded message by its placeholder, and requires every recording of the rule to give the same
// template and the same `extensions` (in the recorded key order) and the recorded envelope: HTTP 200, `data` `{<root>: null}` before
// `errors`, one error with `message` and `extensions` only (no `path`, no `locations`). Anything else stops the script: a rule is never guessed.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';
import { rootsOf } from './groupby-compare.mjs';

const WRITE = process.argv.includes('--write');
const CHECK = process.argv.includes('--check');
const REC = path.join(CONTRACT_DIR, 'group-by');
const OUT = path.join(ECK, 'compat', 'group-by-rules.json');
const fail = (m) => { throw new Error(m); };

const asList = (v) => (v == null ? [] : Array.isArray(v) ? v : [v]);
const theEntry = (args) => { const l = asList(args.groupBy); if (l.length !== 1) fail('not one grouping entry'); return l[0]; };
const theKey = (args) => { const ks = Object.keys(theEntry(args)); if (ks.length !== 1) fail('not one key'); return ks[0]; };
const recordsOrderKey = (args) => { const l = asList(args.orderByForRecords); if (l.length !== 1) fail('not one order entry'); const ks = Object.keys(l[0]); if (ks.length !== 1) fail('not one order key'); return ks[0]; };
const orderEntry = (args) => { const l = asList(args.orderBy); if (l.length !== 1) fail('not one order entry'); const ks = Object.keys(l[0]); if (ks.length !== 1) fail('not one order key'); return [ks[0], l[0][ks[0]]]; };
const orderKey = (args) => orderEntry(args)[0];
const innerKeys = (v) => { if (v === null || typeof v !== 'object') fail('not an object'); return Object.keys(v); };
const firstInner = (args) => { const [, v] = orderEntry(args); const ks = innerKeys(v); if (ks.length !== 1) fail('not one inner key'); return ks[0]; };
const entryValue = (args) => theEntry(args)[theKey(args)];
const partKey = (args) => { const ks = innerKeys(entryValue(args)); if (ks.length !== 1) fail('not one part'); return ks[0]; };
// the sub-key of a relation given an object (`{owner: {}}` has none: the reference names it `undefined`)
const nestedKey = (args) => { const ks = innerKeys(entryValue(args)); if (ks.length > 1) fail('several sub-keys'); return ks.length ? ks[0] : 'undefined'; };
const quotedAfter = (re) => (_args, message) => { const m = re.exec(message); if (!m) fail(`the message does not match ${re}: ${message}`); return m[1]; };
const ALLOWED_ARGUMENTS = ['groupBy', 'filter', 'orderBy', 'orderByForRecords', 'viewId', 'limit', 'offsetForRecords'];

/**
 * The rules: id -> { recordings (part/case), placeholders: { name: (args) -> the value it stands for in the message } }.
 * `when` says, in words, when the engine answers it (the engine's gate is narrower than the reference's check where only that is recorded).
 */
const RULES = {
  missing_group_by: {
    when: '`groupBy` absent or null',
    recordings: ['validate/validate.missing', 'validate/validate.null'],
    placeholders: {},
  },
  multiple_fields: {
    when: 'one grouping object with two or more keys, each a field of the object (checked before the field is looked up)',
    recordings: ['validate/validate.two.keys', 'two/two.opp.onekey2'],
    placeholders: {},
  },
  unidentified_field: {
    when: 'the one key of the one grouping object names no field and no join column of the object, or a morph relation by its own name',
    recordings: ['validate/validate.unknown.field', 'validate/validate.unknown.field.var', 'relations/rel.var.opp.unknownkey', 'validate/validate.rel.morph', 'relations/rel.probe.fMorph'],
    placeholders: { field: theKey },
  },
  invalid_definition: {
    when: 'a SELECT field given false, null, a text or a number',
    recordings: ['validate/validate.false', 'validate/validate.null.val', 'validate/validate.notbool'],
    placeholders: { field: theKey },
  },
  nested_subfields: {
    when: 'a SELECT field given an object (that has no `unnest` key); a date field given an object whose `granularity` is absent or is a text that is no granularity (HOUR, day; `{}`, only a time zone)',
    recordings: [
      'validate/validate.sub.of.scalar', 'validate/validate.date.on.nondate',
      'validate/validate.gran.bad', 'validate/validate.gran.lower', 'validate/validate.gran.var.bad',
      'dates/dates.args.empty', 'dates/dates.args.tzonly',
    ],
    placeholders: { field: theKey },
  },
  limit_not_number: {
    when: '`limit` given as a text',
    recordings: ['limits/limits.string'],
    placeholders: {},
  },
  argument_not_allowed: {
    when: 'an argument the field does not declare',
    recordings: ['validate/validate.arg.unknown'],
    placeholders: { argument: (args) => { const extra = Object.keys(args).filter((k) => !ALLOWED_ARGUMENTS.includes(k)); if (extra.length !== 1) fail('not one extra argument'); return extra[0]; } },
  },
  records_order_unknown_field: {
    when: 'with `edges` selected: an `orderByForRecords` key that names no field and no join column of the object',
    recordings: ['validate/validate.ofr.unknown'],
    placeholders: { field: recordsOrderKey },
  },
  records_order_direction: {
    when: 'with `edges` selected: `position` in `orderByForRecords` given a text that is not a direction',
    recordings: ['validate/validate.ofr.badDir'],
    placeholders: { field: recordsOrderKey },
  },
  view_not_found: {
    when: '`viewId` names no view of the object. The engine answers it for a text that is no form of a UUID (and has no quote, backslash or control character)',
    recordings: ['validate/validate.view.notuuid', 'records/records.view.random', 'records/records.view.filtered.0', 'records/records.view.filtered.1', 'records/records.view.filtered.2'],
    placeholders: { value: (args) => { if (typeof args.viewId !== 'string') fail('viewId is not a text'); return args.viewId; }, object: quotedAfter(/ not found for (\w+)$/) },
  },
  missing_timezone: {
    when: 'a DATE_TIME field cut by DAY, WEEK, MONTH, QUARTER or YEAR with a `timeZone` that is absent or a number',
    recordings: [
      'dates/dates.closeDate.DAY.notz', 'dates/dates.closeDate.WEEK.notz', 'dates/dates.closeDate.MONTH.notz',
      'dates/dates.closeDate.QUARTER.notz', 'dates/dates.closeDate.YEAR.notz', 'dates/dates.tz.09.closeDate.MONTH',
      'validate/validate.tz.number',
    ],
    placeholders: {},
  },
  invalid_timezone: {
    when: 'a DATE_TIME field cut by DAY, WEEK, MONTH, QUARTER or YEAR with a `timeZone` text that is not an exact name of the zone table (a wrong case, `UTC+1`, `Z`, an unknown name)',
    recordings: [
      'dates/dates.tz.07.closeDate.MONTH', 'dates/dates.tz.08.closeDate.MONTH', 'dates/dates.tz.10.closeDate.MONTH',
      'dates/dates.tz.12.closeDate.MONTH',
    ],
    placeholders: { value: (args) => { const zone = theEntry(args)[theKey(args)]?.timeZone; if (typeof zone !== 'string') fail('timeZone is not a text'); return zone; } },
  },

  // ---- stage 2c: the sentences of the grouping (section 4) ----
  field_not_supported: {
    when: '`id`, `position`, `deletedAt`, `searchVector`, a RAW_JSON or a FILES field, a one-to-many relation, or a system field other than createdAt, updatedAt, createdBy and updatedBy, given as a dimension (whatever the definition)',
    recordings: [
      'validate/validate.id', 'validate/validate.position', 'validate/validate.deletedAt', 'validate/validate.searchVector',
      'validate/validate.fRawJson', 'validate/validate.fFiles',
    ],
    placeholders: { field: theKey },
  },
  composite_subfield_unsupported: {
    when: 'a composite field given an object with one key that is no part of it, set to true',
    recordings: ['validate/validate.composite.unknown.sub'],
    placeholders: { part: partKey, field: theKey },
  },
  composite_subfield_must_be_true: {
    when: 'a composite field given an object with one part of it, set to false',
    recordings: ['validate/validate.composite.sub.false'],
    placeholders: { part: partKey, field: theKey },
  },
  multiple_subfields: {
    when: 'a composite field given an object with two or more of its parts, each set to true',
    recordings: ['two/two.probe.fullname.samekey'],
    placeholders: {},
  },
  nested_field_not_found: {
    when: 'a many-to-one relation given an object with no key (named `undefined`) or with one key that is no field of the target object, set to true',
    recordings: ['relations/rel.opp.nested.unknown', 'relations/rel.opp.owner.empty'],
    placeholders: { field: nestedKey, object: quotedAfter(/target object "([^"]+)"$/) },
  },
  relation_of_relation: {
    when: 'a many-to-one relation given an object with one key that is a many-to-one relation of the target object, given an object',
    recordings: ['validate/validate.rel.ofrel', 'relations/rel.opp.company.accountOwner', 'relations/rel.opp.poc.company.name'],
    placeholders: { field: nestedKey, object: quotedAfter(/relation field of "([^"]+)"$/) },
  },

  // ---- stage 2c: the two sentences of the list's filter that no list recording has and that name no database ----
  filter_in_empty: {
    when: 'a filter field given `in: []`, the one thing wrong with the filter (the engine\'s compiler refuses it by name)',
    recordings: ['filter/filter.stage.in.empty'],
    placeholders: { field: (args) => { const ks = Object.keys(args.filter ?? {}); if (ks.length !== 1) fail('not one filter key'); return ks[0]; } },
  },
  filter_unknown_field: {
    when: 'a filter key that is no field of the object and no and / or / not, the one thing wrong with the filter',
    recordings: ['filter/filter.unknown.field'],
    placeholders: {
      field: (args) => { const ks = Object.keys(args.filter ?? {}); if (ks.length !== 1) fail('not one filter key'); return ks[0]; },
      object: quotedAfter(/^Object (\S+) doesn't/),
    },
    inExtensions: true,
  },

  // ---- stage 2c: rule 19, the refusals of `orderBy` (BAD_USER_INPUT, no sub-code; before the permission check) ----
  order_unknown_value: {
    when: 'a grouped scalar field given a text that is no direction word',
    recordings: ['validate/validate.order.badDir'],
    placeholders: { value: (args) => { const [, v] = orderEntry(args); if (typeof v !== 'string') fail('not a text'); return v; } },
  },
  order_unknown_field: {
    when: 'an `orderBy` key that is no field of the object (a join column is none)',
    recordings: ['validate/validate.order.unknown', 'order/order.opp.ownerId.order'],
    placeholders: { field: orderKey },
  },
  order_not_grouped: {
    when: 'a scalar field of the object that is not grouped, given a direction word',
    recordings: ['validate/validate.order.notgrouped'],
    placeholders: { field: orderKey },
  },
  order_not_grouped_part: {
    when: 'a part of a composite field that is not grouped, given a direction word; a grouped date given an object with no granularity',
    recordings: [
      'validate/validate.order.other.dim', 'order/order.opp.closeDate.MONTH.nogran',
      'who/who.company.linkedin.notgrouped.admin', 'who/who.company.linkedin.notgrouped.demo', 'who/who.company.linkedin.notgrouped.guest',
      'who/who.company.linkedin.notgrouped.key', 'who/who.company.linkedin.notgrouped.member',
      'who/who.company.linkedin.order.admin', 'who/who.company.linkedin.order.demo', 'who/who.company.linkedin.order.guest',
      'who/who.company.linkedin.order.key', 'who/who.company.linkedin.order.member',
    ],
    placeholders: { field: firstInner },
  },
  order_date_granularity: {
    when: 'a grouped date ordered by `{orderBy, granularity}` with a granularity that is not the grouping\'s',
    recordings: ['validate/validate.order.date.nogran'],
    placeholders: { granularity: (args) => { const [, v] = orderEntry(args); const g = v?.granularity; if (typeof g !== 'string') fail('no granularity'); return g; } },
  },
  order_unknown_aggregate: {
    when: '`aggregate: {<name>: Dir}` with a name that is no aggregate of the object',
    recordings: ['validate/validate.order.notgrouped.agg'],
    placeholders: { field: (args) => { const [, v] = orderEntry(args); const ks = innerKeys(v); if (ks.length !== 1) fail('not one aggregate'); return ks[0]; } },
  },
};

/** The document-level refusal: no root field is named in `data`, which is `{}`; the sentence names the root field (not its alias). */
const DOCUMENT_RULES = {
  duplicate_root: {
    when: 'two root fields of a document that are the same group-by field (aliases do not matter): the document is refused before any root runs',
    recordings: ['validate/validate.dup.root'],
    placeholders: { root: (roots) => roots[0].name },
  },
};

const derive = () => {
  const out = {};
  for (const [id, rule] of Object.entries(RULES)) {
    let template = null; let extensions = null;
    for (const rel of rule.recordings) {
      const file = path.join(REC, `${rel}.json`);
      if (!fs.existsSync(file)) fail(`${id}: recording ${rel} is missing`);
      const rec = JSON.parse(fs.readFileSync(file, 'utf8'));
      const body = rec.response?.body;
      if (rec.response?.status !== 200) fail(`${id}: ${rel} is not HTTP 200`);
      if (JSON.stringify(Object.keys(body ?? {})) !== JSON.stringify(['data', 'errors'])) fail(`${id}: ${rel}: the body is not {data, errors}`);
      const [root, ...more] = rootsOf(rec.request.query, rec.request.variables ?? {});
      if (more.length) fail(`${id}: ${rel} has several root fields`);
      const rootKey = root.alias ?? root.name;
      if (JSON.stringify(body.data) !== JSON.stringify({ [rootKey]: null })) fail(`${id}: ${rel}: data is not {${rootKey}: null}`);
      if (!Array.isArray(body.errors) || body.errors.length !== 1) fail(`${id}: ${rel}: not one error`);
      const e = body.errors[0];
      if (JSON.stringify(Object.keys(e)) !== JSON.stringify(['message', 'extensions'])) fail(`${id}: ${rel}: the error has other keys than message and extensions`);
      let t = String(e.message);
      let ext = JSON.stringify(e.extensions);
      for (const [name, valueOf] of Object.entries(rule.placeholders)) {
        const v = String(valueOf(root.args, String(e.message)));
        const n = t.split(v).length - 1;
        if (n !== 1) fail(`${id}: ${rel}: the value ${JSON.stringify(v)} of {${name}} occurs ${n} times in the message`);
        t = t.replace(v, `{${name}}`);
        if (rule.inExtensions) ext = ext.split(JSON.stringify(v).slice(1, -1)).join(`{${name}}`);
      }
      if (template !== null && template !== t) fail(`${id}: ${rel} gives another template: ${t} against ${template}`);
      if (extensions !== null && JSON.stringify(extensions) !== ext) fail(`${id}: ${rel} gives other extensions`);
      template = t; extensions = JSON.parse(ext);
    }
    out[id] = { when: rule.when, recordings: rule.recordings, placeholders: Object.keys(rule.placeholders), message: template, extensions };
  }
  for (const [id, rule] of Object.entries(DOCUMENT_RULES)) {
    let template = null; let extensions = null;
    for (const rel of rule.recordings) {
      const file = path.join(REC, `${rel}.json`);
      if (!fs.existsSync(file)) fail(`${id}: recording ${rel} is missing`);
      const rec = JSON.parse(fs.readFileSync(file, 'utf8'));
      const body = rec.response?.body;
      if (rec.response?.status !== 200) fail(`${id}: ${rel} is not HTTP 200`);
      if (JSON.stringify(Object.keys(body ?? {})) !== JSON.stringify(['data', 'errors'])) fail(`${id}: ${rel}: the body is not {data, errors}`);
      if (JSON.stringify(body.data) !== '{}') fail(`${id}: ${rel}: data is not {}`);
      const roots = rootsOf(rec.request.query, rec.request.variables ?? {});
      if (roots.length < 2 || new Set(roots.map((r) => r.name)).size !== 1) fail(`${id}: ${rel}: not one root field repeated`);
      if (!Array.isArray(body.errors) || body.errors.length !== 1) fail(`${id}: ${rel}: not one error`);
      const e = body.errors[0];
      if (JSON.stringify(Object.keys(e)) !== JSON.stringify(['message', 'extensions'])) fail(`${id}: ${rel}: the error has other keys than message and extensions`);
      let t = String(e.message);
      for (const [name, valueOf] of Object.entries(rule.placeholders)) {
        const v = String(valueOf(roots, t));
        const n = t.split(v).length - 1;
        if (n !== 1) fail(`${id}: ${rel}: the value ${JSON.stringify(v)} of {${name}} occurs ${n} times in the message`);
        t = t.replace(v, `{${name}}`);
      }
      if (template !== null && template !== t) fail(`${id}: ${rel} gives another template`);
      template = t; extensions = e.extensions;
    }
    out[id] = { when: rule.when, recordings: rule.recordings, placeholders: Object.keys(rule.placeholders), scope: 'document', message: template, extensions };
  }
  return {
    source: `derived by eck/corpus/tools/derive-groupby-rules.mjs from eck/contract/${CONTRACT_VERSION}/group-by/ (WP-070a); do not edit by hand`,
    envelope: 'HTTP 200; data {<root field>: null} first, then errors with this one entry: message, extensions; no path, no locations',
    refusals: out,
  };
};

const text = `${JSON.stringify(derive(), null, 2)}\n`;
if (WRITE) { fs.writeFileSync(OUT, text); console.log(`wrote ${path.relative(ECK, OUT)}: ${Object.keys(RULES).length} refusals`); }
else if (CHECK) {
  const now = fs.existsSync(OUT) ? fs.readFileSync(OUT, 'utf8').replace(/\r\n/g, '\n') : '';
  if (now !== text) { console.error(`${path.relative(ECK, OUT)} differs from what the recordings give: run with --write`); process.exit(1); }
  console.log(`${path.relative(ECK, OUT)}: as the recordings give (${Object.keys(RULES).length} refusals)`);
} else process.stdout.write(text);
