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

// A root asked in parts (WP-066): the full selection is over the server's limit of 2000 fields, so the importer asks the parts the frontend
// selects (the six view lists are the stored views) and the gateway composes the answer. A part is listed only if the table says it was
// answered to the key and to a session, equal on every run.
const COMPOSED = [{
  field: 'currentWorkspace',
  parts: ['scalars', 'workspaceUrls', 'featureFlags', 'iframeMediaPermissions', 'aiChatAssistantProfile', 'aiDataPolicy', 'defaultRole', 'workspaceCustomApplication', 'installedApplications', 'billingCustomer', 'billingSubscriptions', 'currentBillingSubscription', 'billingEntitlements'],
  evidence: "WP-066: the workspace the signed-in caller belongs to (GetCurrentUser.currentWorkspace). Answered to the key and to a session alike in every part (document 11, section 3: 18 parts, equal); the full selection is over the server's limit of 2000 fields, so it is asked in parts - only those the frontend selects (the six view lists are the stored views). Composed by the gateway (startup.rs), not served as a bare state read: its workspaceUrls and workspaceMembersCount depend on the request and on the records",
}];
for (const c of COMPOSED) {
  const row = table.rows.find((r) => r.field === c.field);
  if (!row?.parts) throw new Error(`${c.field}: the table has no parts`);
  for (const part of c.parts) {
    const p = row.parts.find((x) => x.part === part);
    if (!p || p.key !== 'answered' || p.session !== 'answered' || !p.key_equals_session) throw new Error(`${c.field}.${part}: not answered to both and equal in ${TABLE}`);
  }
  roots.push({ field: c.field, import: true, serve: true, composed: true, parts: c.parts, evidence: c.evidence });
}

// A root the table's runs could not ask (the workspace they read held no such row), with the recording that shows its answer.
const RECORDED_ELSEWHERE = [{
  field: 'getViewFilterGroup',
  evidence: `contract/${CONTRACT_VERSION}/view-writes/mutations/M.life.getViewFilterGroup-after-delete.json and effects/E.destroy.after.viewFilterGroups.1.json: a row and the answer for an id that is not there; the list getViewFilterGroups is answered to the key and to a session, equal (table.json)`,
}];
for (const r of RECORDED_ELSEWHERE) {
  const row = table.rows.find((x) => x.field === r.field);
  if (row?.answered_to !== 'not run') throw new Error(`${r.field}: the table says ${row?.answered_to}, so its own row decides`);
  roots.push({ field: r.field, import: true, serve: true, evidence: r.evidence });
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
  ['getViewFilterGroup', 'id', 'ViewFilterGroup'],
  ['getViewGroup', 'id', 'ViewGroup'],
  ['getViewSort', 'id', 'ViewSort'],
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
const idFields = new Set(ids.map((i) => i.field));
for (const r of table.rows) if (r.needs_argument && rootNames.has(r.field) && !idFields.has(r.field)) throw new Error(`${r.field} needs an argument and has no id source`);

const out = {
  reference: `Twenty ${CONTRACT_VERSION}`,
  locale: {
    value: 'en',
    evidence: 'asked of the reference (2026-11-20): the labels of objects and the names of views come back translated by x-locale (de-DE: "Reaktion auf Chat-Nachricht", "Alle Aufgaben"); no x-locale answers as en; the frontend of the corpus sends x-locale: en. The copy is imported with x-locale: en; what differs in another locale is imported beside it (`locales`, WP-083)',
  },
  locales: {
    evidence: 'asked of the reference (2026-12-25): every served state read in every locale; the fields below are the only ones that differ from English, each by the entity it is on. contract/v2.74.0/locales/ (docs/upstream/27-locales-observed.md)',
    known: JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'locales/messages.json'), 'utf8')).locales,
    roots: ['objects', 'getPageLayouts', 'getViews', 'minimalMetadata', 'commandMenuItems', 'navigationMenuItems', 'skills', 'timelineActivityTypes'],
    translated: [
      { type: 'Object', fields: ['labelSingular', 'labelPlural', 'description'] },
      { type: 'MinimalObjectMetadata', fields: ['labelSingular', 'labelPlural'] },
      { type: 'Field', fields: ['label', 'description'] },
      { type: 'View', fields: ['name'] },
      { type: 'MinimalView', fields: ['name'] },
      { type: 'ViewFieldGroup', fields: ['name'] },
      { type: 'PageLayout', fields: ['name'] },
      { type: 'PageLayoutTab', fields: ['title'] },
      { type: 'PageLayoutWidget', fields: ['title'] },
      { type: 'CommandMenuItem', fields: ['label', 'shortLabel'] },
      { type: 'NavigationMenuItem', fields: ['name'] },
      { type: 'TimelineActivityType', fields: ['label'] },
      { type: 'Skill', fields: ['label', 'description'] },
    ],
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
    { type: 'Workspace', field: 'databaseSchema', reason: "the name of the reference's Postgres schema for the workspace: nothing of this engine, and not something the frontend asks" },
  ],
  secret_words: ['secret', 'token', 'password', 'hash'],
  asked_by_the_frontend: [
    { type: 'MinimalMetadata', field: 'collectionHashes' },
    { type: 'CollectionHash', field: 'hash' },
    { type: 'Workspace', field: 'inviteHash' },
    { type: 'Workspace', field: 'hasValidEnterpriseValidityToken' },
    { type: 'Workspace', field: 'isPasswordAuthEnabled' },
    { type: 'Workspace', field: 'isPasswordAuthBypassEnabled' },
  ],
  derived: [
    {
      field: 'getViews', arg: 'viewTypes', item_field: 'type', op: 'in',
      evidence: 'corpus FindAllViews, FindTableWidgetViews, FindFieldsWidgetViews: getViews(viewTypes: [...]) is the items of getViews() whose type is in the list, in the same order (proved by crates/crm-state/tests/corpus.rs and, live, by the replay)',
    },
    {
      field: 'getViews', arg: 'objectMetadataId', item_field: 'objectMetadataId', op: 'eq',
      evidence: 'corpus v2.74.0 FindManyViews (26 answers, 17 objects): getViews(objectMetadataId: O) is the items of getViews() whose object is O, by (position, id) (proved by crates/crm-state/tests/corpus.rs and, live, by the replay)',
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
    { type: 'NavigationMenuItem', field: 'targetRecordIdentifier', reason: 'the label and image of the record a menu item points at are read from that record: the stored state holds the null of an item that points at none, the gateway reads the others from the records for the one who asks' },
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
