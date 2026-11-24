// WP-070 stage 1: derives `compat/group-by-rules.json` - the reference's refusals of a group-by document, word for word - from the
// recordings of `contract/v2.59.3/group-by/` (WP-070a, `docs/upstream/15-group-by-observed.md` section 4). The crate `crm-core` (module
// `group_by`) reads the file and holds no sentence of the reference in code.
//
//   node eck/corpus/tools/derive-groupby-rules.mjs [--write] [--check]
//
// --write  writes the file; --check  exits 1 if the committed file differs from what the recordings give; without either it prints the file.
//
// Each rule names its recordings. For every recording the script finds, in the recorded request, the value the sentence names (a field, an
// argument, a value), replaces it in the recorded message by its placeholder, and requires every recording of the rule to give the same
// template and the same `extensions` (in the recorded key order) and the recorded envelope: HTTP 200, `data` `{<root>: null}` before
// `errors`, one error with `message` and `extensions` only (no `path`, no `locations`). Anything else stops the script: a rule is never guessed.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import { rootsOf } from './groupby-compare.mjs';

const WRITE = process.argv.includes('--write');
const CHECK = process.argv.includes('--check');
const REC = path.join(ECK, 'contract', 'v2.59.3', 'group-by');
const OUT = path.join(ECK, 'compat', 'group-by-rules.json');
const fail = (m) => { throw new Error(m); };

const asList = (v) => (v == null ? [] : Array.isArray(v) ? v : [v]);
const theEntry = (args) => { const l = asList(args.groupBy); if (l.length !== 1) fail('not one grouping entry'); return l[0]; };
const theKey = (args) => { const ks = Object.keys(theEntry(args)); if (ks.length !== 1) fail('not one key'); return ks[0]; };
const recordsOrderKey = (args) => { const l = asList(args.orderByForRecords); if (l.length !== 1) fail('not one order entry'); const ks = Object.keys(l[0]); if (ks.length !== 1) fail('not one order key'); return ks[0]; };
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
    when: 'the one key of the one grouping object names no field and no join column of the object',
    recordings: ['validate/validate.unknown.field', 'validate/validate.unknown.field.var', 'relations/rel.var.opp.unknownkey'],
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
  view_not_uuid: {
    when: '`viewId` a text that holds a character no form of a UUID has (and no quote, backslash or control character)',
    recordings: ['validate/validate.view.notuuid'],
    placeholders: { value: (args) => { if (typeof args.viewId !== 'string') fail('viewId is not a text'); return args.viewId; } },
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
      for (const [name, valueOf] of Object.entries(rule.placeholders)) {
        const v = String(valueOf(root.args));
        const n = t.split(v).length - 1;
        if (n !== 1) fail(`${id}: ${rel}: the value ${JSON.stringify(v)} of {${name}} occurs ${n} times in the message`);
        t = t.replace(v, `{${name}}`);
      }
      if (template !== null && template !== t) fail(`${id}: ${rel} gives another template: ${t} against ${template}`);
      if (extensions !== null && JSON.stringify(extensions) !== JSON.stringify(e.extensions)) fail(`${id}: ${rel} gives other extensions`);
      template = t; extensions = e.extensions;
    }
    out[id] = { when: rule.when, recordings: rule.recordings, placeholders: Object.keys(rule.placeholders), message: template, extensions };
  }
  return {
    source: 'derived by eck/corpus/tools/derive-groupby-rules.mjs from eck/contract/v2.59.3/group-by/ (WP-070a); do not edit by hand',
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
