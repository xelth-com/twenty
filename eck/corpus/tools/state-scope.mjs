#!/usr/bin/env node
// WP-062: writes eck/compat/workspace-state.json, the data file of `crm-state`.
//
//   node eck/corpus/tools/state-scope.mjs [--check]
//
// The list of root fields is computed from contract/v2.59.3/non-record-state/table.json (document 11, section 3): a field is
// workspace state when it was answered to the API key AND to a session, and the two answers were equal on every run. Everything
// else in the file is a decision written down below with the evidence it stands on. `--check` compares instead of writing.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';
const here = path.dirname(fileURLToPath(import.meta.url));
const eck = path.resolve(here, '..', '..');
const table = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'non-record-state/table.json'), 'utf8'));

const TABLE = `contract/${CONTRACT_VERSION}/non-record-state/table.json`;

// Fields that are in the table's scope and still not imported / not served, with the reason.
const NOT_STATE = {
  getUsageAnalytics: 'the key\'s and the session\'s answers differ at periodStart and periodEnd: they are the time of the asking (document 11, section 3), not stored state',
  findWorkspaceAiStats: 'the key\'s and the session\'s answers differ at toolsCount (document 11, section 3): not one stored value',
  objectRecordCounts: 'the answer is the number of records of every object: derived from records, it goes stale with every record write (native writes: WP-037), so it is never imported',
};

const roots = [];
for (const r of table.rows) {
  if (r.answered_to !== 'both') continue;
  const eq = r.runs ? r.runs.map((x) => x.key_equals_session) : [r.key_equals_session];
  const same = eq.every(Boolean);
  const why = same
    ? `${TABLE}: answered to the key and to a session, equal on every run (${eq.length} run${eq.length === 1 ? '' : 's'})`
    : NOT_STATE[r.field] || `${TABLE}: the key's and the session's answers differ`;
  if (!same || NOT_STATE[r.field]) {
    roots.push({ field: r.field, import: false, serve: false, evidence: NOT_STATE[r.field] || why });
  } else {
    roots.push({ field: r.field, import: true, serve: true, evidence: why });
  }
}

const ID = 'corpus/tools/non-record-state.mjs, table IDS: the ids the recorded runs used, here every entity of the type the list answers hold';
const ids = [
  ['getPageLayout', 'id', 'PageLayout'],
  ['getPageLayoutTabs', 'pageLayoutId', 'PageLayout'],
  ['getPageLayoutTab', 'id', 'PageLayoutTab'],
  ['getPageLayoutWidgets', 'pageLayoutTabId', 'PageLayoutTab'],
  ['getPageLayoutWidget', 'id', 'PageLayoutWidget'],
  ['getView', 'id', 'View'],
  ['getViewFields', 'viewId', 'View'],
  ['getViewField', 'id', 'ViewField'],
  ['getViewFieldGroups', 'viewId', 'View'],
  ['getViewFieldGroup', 'id', 'ViewFieldGroup'],
  ['getViewFilter', 'id', 'ViewFilter'],
  ['getViewGroup', 'id', 'ViewGroup'],
  ['getRole', 'id', 'Role'],
  ['skill', 'id', 'Skill'],
  ['findOneApplicationRegistration', 'id', 'ApplicationRegistration'],
  ['navigationMenuItem', 'id', 'NavigationMenuItem'],
  ['commandMenuItem', 'id', 'CommandMenuItem'],
  ['applicationConnectionProviders', 'applicationId', 'Application'],
  ['applicationSdkClientChecksums', 'applicationId', 'Application'],
].map(([field, arg, entity]) => ({ field, arg, entity, evidence: ID }));

const rootNames = new Set(roots.filter((r) => r.import).map((r) => r.field));
for (const i of ids) if (!rootNames.has(i.field)) throw new Error(`id source for a field that is not in scope: ${i.field}`);

const out = {
  reference: `Twenty ${CONTRACT_VERSION}`,
  locale: {
    value: 'en',
    evidence: 'asked of the reference (2026-11-20): the labels of objects and the names of views come back translated by x-locale (de-DE: "Reaktion auf Chat-Nachricht", "Alle Aufgaben"); no x-locale answers as en; the frontend of the corpus sends x-locale: en. The copy is imported with x-locale: en and answers a request only when it asks for en or for none',
  },
  roots,
  forms: [
    {
      field: 'objects',
      args: { paging: { first: 1000 } },
      evidence: 'corpus ObjectMetadataItems (all five sessions): objects(paging: {first: 1000}); the plain objects() answers the default page of 10 objects',
    },
  ],
  ids,
  omit: [
    { type: 'ApplicationVariable', field: 'value', reason: 'the value of a variable that is flagged isSecret may be a secret of the workspace; the flag itself is not imported either (its name says secret)' },
    { type: 'Role', field: 'workspaceMembers', reason: 'the members of a role are workspaceMember records (served by the record path; they change with record writes and carry names and e-mail addresses): derived from records, never imported' },
  ],
  secret_words: ['secret', 'token', 'password', 'hash'],
  asked_by_the_frontend: [
    { type: 'MinimalMetadata', field: 'collectionHashes' },
    { type: 'CollectionHash', field: 'hash' },
  ],
  derived: [
    {
      field: 'getViews', arg: 'viewTypes', item_field: 'type', op: 'in',
      evidence: 'corpus FindAllViews, FindTableWidgetViews, FindFieldsWidgetViews: getViews(viewTypes: [...]) is the items of getViews() whose type is in the list, in the same order (proved by crates/crm-state/tests/corpus.rs and, live, by the replay)',
    },
    {
      field: 'getPageLayouts', arg: 'pageLayoutType', item_field: 'type', op: 'eq',
      evidence: 'corpus FindAllRecordPageLayouts (RECORD_PAGE), FindAllRecordFormPageLayouts (RECORD_FORM): getPageLayouts(pageLayoutType: T) is the items of getPageLayouts() whose type is T, in the same order (proved by crates/crm-state/tests/corpus.rs and, live, by the replay)',
    },
  ],
  paging: [
    {
      field: 'objects', arg: 'paging', import_args: { paging: { first: 1000 } },
      evidence: 'corpus ObjectMetadataItems asks first: 1000. Asked of the reference (2026-11-20, 48 objects): first 48, 49, 100 and 1000 answer the same body, hasNextPage false, the same cursors; first 47 answers 47 edges and hasNextPage true. So a page of the first N with N at least the number of stored edges is the whole stored list',
    },
  ],
  only_null: [
    { type: 'NavigationMenuItem', field: 'targetRecordIdentifier', reason: 'the label and image of the record a menu item points at are read from that record (derived from records); served only where the item points at none, i.e. where it is null' },
  ],
  frontend_queries: [
    {
      operation: 'ObjectMetadataItems',
      evidence: 'the full-selection query of `objects` does not enter Object twice on a path, so it has no Relation.sourceObjectMetadata / targetObjectMetadata below Object.fieldsList, which ObjectMetadataItems selects (crates/crm-state: the corpus query read from the state of the committed answers is refused with "Relation.sourceObjectMetadata is not in the imported state"); the importer asks the frontend own query as well',
    },
  ],
  no_state_operations: [
    { operation: 'trackAnalytics', evidence: 'document 10, section 5: page-view analytics, answered {"success":true}, an analytics sink (class 5)' },
    { operation: 'addQueryToEventStream', evidence: 'document 10, section 5: registers a live query with the event stream (class 5)' },
    { operation: 'removeQueryFromEventStream', evidence: 'document 10, section 5: removes a live query from the event stream (class 5)' },
    { operation: 'getLoginTokenFromCredentials', evidence: 'document 10, section 5: the sign-in, differs only in expiresAt (class 2)' },
    { operation: 'getAuthTokensFromLoginToken', evidence: 'document 10, section 5: the sign-in exchange, differs only in expiresAt (class 2)' },
    { operation: 'generateFrontComponentApplicationTokenPair', evidence: 'document 10, section 5: mints the application token pair, differs only in expiresAt (class 5)' },
  ],
};

const target = path.join(eck, 'compat/workspace-state.json');
const text = JSON.stringify(out, null, 1) + '\n';
if (process.argv.includes('--check')) {
  const have = fs.existsSync(target) ? fs.readFileSync(target, 'utf8') : '';
  if (have !== text) { console.error('compat/workspace-state.json is not what this script writes'); process.exit(1); }
  console.log('compat/workspace-state.json is up to date');
} else {
  fs.writeFileSync(target, text);
  console.log(`wrote ${target}: ${roots.length} root fields (${roots.filter((r) => r.import).length} imported and served, ${roots.filter((r) => !r.import).length} not)`);
}
