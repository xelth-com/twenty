// WP-075, part 1: what the reference does when a navigation menu item is written (favorites and the left menu).
//
//   node eck/corpus/tools/navigation-writes-observe.mjs --key-file <the reference's api key> [--part all|<part,part>] [--run <id>] [--per-minute 1500]
//        [--ours] [--lists]
//
// `--ours`: the same plan against our gateway (`ECK_PERM_LOCAL=1`, `ECK_REFERENCE` its address), for `navigation-twin.mjs` to compare; `--lists`
// keeps what each reader's list held, in order, in every case.
//
// Every case is one mutation by one caller. Around it the tool reads the menu as the key, Admin, the Member, the Guest and the demo user
// (`FindManyNavigationMenuItems`) and the collection hashes, and keeps the event streams of the four users open. A case file holds the
// request, the whole answer, the rows stored before (as the difference to `state/baseline.json`), what changed, the hashes that moved,
// the identifiers each reader was shown, and the frames each user was sent. So each case can be replayed on its own.
//
// Rules: an id a mutation names must be of an item this run made, or be made up. Records and views that must go away it makes itself.
// The one exception is the part `standard`, which `--part all` leaves out: it hides, edits and deletes items of the applications and runs the
// reset, which deletes the workspace's own items. It is for a disposable stack, the last of all parts, and puts back what the API can put back.
// `locale`, left out by `all` too and run alone: what a name is in the answer, the reads and the frames by language. Its cases are kept apart, in
// `locale/`: the rule and the twins read `cases/` as answers in English. `--german <caller>` sets that user's profile to de-DE as the settings page
// does, for the stream, and back to what it was: a user's language is that of the profile, not of the request, and a key has no stream.
// The run ends with the clean-up and a comparison of the start-up reads before and after.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, REFERENCE_URL, sleep } from './lib.mjs';
import { L, uuid as newId, DOCS, FIELD, FIND_MANY, GET_ONE, MINIMAL, START_UP_READS, SUBSCRIPTION, openStream, navigationFrames, hashesOf, movedHashes } from './navigation-writes-lib.mjs';
import { diffPaths } from './view-writes-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, dflt) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : dflt; };
if (L.LOCAL_TARGET !== args.includes('--ours')) throw new Error('a reference is observed without --ours, our gateway with it and with ECK_PERM_LOCAL=1');
const LISTS = args.includes('--lists');
const KEY_FILE = opt('key-file', '');
const OUT = path.resolve(opt('out', path.join(CONTRACT_DIR, 'navigation-writes')));
const RUN = opt('run', Math.random().toString(36).slice(2, 7));
const PARTS = opt('part', 'all').split(',');
L.setPerMinute(Number(opt('per-minute', '45')));
const KEY = L.keyOf(KEY_FILE);
L.registerSecret(KEY);
const USERS = ['admin', 'member', 'guest', 'demo'];
if (PARTS.includes('locale') && PARTS.length > 1) throw new Error('the part locale is run alone');
const TARGET = { url: REFERENCE_URL, host: L.HOST };
const sess = {};
const token = (who) => (who === 'key' ? KEY : sess[who].token);
const meta = (who, query, variables, operationName, locale) => L.gql(token(who), query, variables, { route: '/metadata', operationName, ...(locale ? { headers: { 'x-locale': locale } } : {}) });
const data = (who, query, variables) => L.gql(token(who), query, variables, { route: '/graphql' });
const must = (r, field) => { const v = r.body?.data?.[field]; if (v === undefined || v === null || r.body.errors) throw new Error(`${field}: ${JSON.stringify(r.body?.errors ?? r.body).slice(0, 400)}`); return v; };
const write = (file, value) => { const f = path.join(OUT, file); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, `${JSON.stringify(value, null, 1)}\n`); };

const mine = new Set(); // ids of items this run made (or tried to)
const minted = new Set(); // every id this run made up
let found = null; // the part `standard`: the items as it found them, by id
const uuid = () => { const id = newId(); minted.add(id); return id; };
const guard = (vars) => {
  for (const id of [...(vars.ids ?? []), ...(vars.inputs ?? []).filter((x) => x?.update).map((x) => x.id)]) {
    if (/^[0-9a-f-]{36}$/.test(id) && !mine.has(id) && !minted.has(id) && !found?.has(id)) throw new Error(`refused by the tool: ${id} is not this run's`);
  }
};

// ---- the state around a write ------------------------------------------------------------------------------------------------------------
const readState = async () => {
  const rows = new Map(); const identifiers = {}; const seen = {};
  for (const who of ['key', ...USERS]) {
    const list = must(await meta(who, FIND_MANY, {}, 'FindManyNavigationMenuItems'), 'navigationMenuItems');
    seen[who] = list.map((x) => x.id);
    for (const { targetRecordIdentifier, ...row } of list) {
      rows.set(row.id, row);
      if (row.targetRecordId) (identifiers[row.id] ??= {})[who] = targetRecordIdentifier;
    }
  }
  const hashes = hashesOf((await meta('key', MINIMAL.query, {}, MINIMAL.name)).body);
  return { rows, identifiers, seen, hashes };
};
let baseline = null; let state = null;
const isSame = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const versus = (from, to) => ({ rows: [...to].filter(([id, r]) => !isSame(r, from.get(id))).map(([, r]) => r), gone: [...from.keys()].filter((id) => !to.has(id)) });
const streams = {};
const settle = async (changed) => {
  // a write that changed something is announced to somebody; a refused one to nobody
  const from = Date.now(); let last = -1;
  while (Date.now() - from < (changed ? 1500 : 250)) {
    const n = USERS.reduce((s, u) => s + streams[u].frames.length, 0);
    if (changed && n !== last && last >= 0) { await sleep(400); break; }
    last = n; await sleep(100);
  }
};
const cases = [];
const run = async (id, title, who, operation, variables, note) => {
  guard(variables);
  if (operation === 'ResetNavigationMenuHomeToDefault' && !found && !['member', 'guest'].includes(who)) throw new Error(`refused by the tool: a reset by ${who} would run`);
  for (const x of variables.inputs ?? []) if (x && !x.update && typeof x.id === 'string' && !found?.has(x.id)) mine.add(x.id);
  const from = Object.fromEntries(USERS.map((u) => [u, streams[u].frames.length]));
  const r = await meta(who, DOCS[operation], variables, operation);
  const answer = r.body?.data?.[FIELD[operation]];
  if (Array.isArray(answer) && operation === 'CreateManyNavigationMenuItems') for (const x of answer) if (!found?.has(x.id)) mine.add(x.id);
  const before = state;
  state = await readState();
  await settle(!isSame([...before.rows], [...state.rows]));
  const frames = Object.fromEntries(USERS.map((u) => [u, navigationFrames(streams[u], from[u])]).filter(([, f]) => f.length));
  L.record(id, who, title, { operationName: operation, variables }, r, note, {
    run: RUN, before: versus(baseline.rows, before.rows), change: versus(before.rows, state.rows), hashes: movedHashes(before.hashes, state.hashes),
    identifiers: Object.fromEntries(Object.entries(state.identifiers).filter(([x]) => JSON.stringify(variables).includes(x))), frames, ...(LISTS ? { lists: state.seen } : {}) });
  cases.push({ id, who, operation, ...(({ status, code, sub, message, data: d }) => ({ status, code, sub, message, data: d }))(L.digest(r)), frames: Object.fromEntries(Object.entries(frames).map(([u, f]) => [u, f.map((e) => `${e.length} ${e[0].type}`)])), hashes: movedHashes(before.hashes, state.hashes) });
  return answer;
};
const create = (id, title, who, inputs, note) => run(id, title, who, 'CreateManyNavigationMenuItems', { inputs }, note);
const update = (id, title, who, inputs, note) => run(id, title, who, 'UpdateManyNavigationMenuItems', { inputs }, note);
const remove = (id, title, who, ids, note) => run(id, title, who, 'DeleteManyNavigationMenuItems', { ids }, note);
/** Takes away what this run made and still stands, without a recording. */
const sweep = async () => {
  const now = await readState();
  for (const who of ['admin', 'member', 'guest', 'demo']) {
    if (!sess[who]) continue;
    const own = [...now.rows.values()].filter((r) => mine.has(r.id) && (who === 'admin' ? !r.userWorkspaceId || r.userWorkspaceId === uw.admin : r.userWorkspaceId === uw[who])).map((r) => r.id);
    if (own.length) must(await meta(who, DOCS.DeleteManyNavigationMenuItems, { ids: own }, 'DeleteManyNavigationMenuItems'), 'deleteManyNavigationMenuItems');
  }
  await sleep(600);
  state = await readState();
};
const PLACED = ['position', 'parentId', 'name', 'icon', 'color', 'visibleItemLimit', 'link', 'conditionalAvailability', 'isActive'];
/** Puts the items the part `standard` found back: a deleted one made again under its id, a changed one updated. */
const putBack = async (id) => {
  state = await readState();
  const gone = [...found.values()].filter((r) => !state.rows.has(r.id));
  const keys = ['id', 'type', 'name', 'icon', 'color', 'link', 'viewId', 'pageLayoutId', 'targetObjectMetadataId', 'targetRecordId', 'nativePageKey', 'builtInSectionKey', 'visibleItemLimit', 'conditionalAvailability', 'parentId', 'position'];
  if (gone.length) await create(`${id}.create`, 'the deleted items made again', 'admin', gone.map((r) => Object.fromEntries(keys.filter((k) => r[k] !== null && r[k] !== undefined).map((k) => [k, r[k]]))));
  const changed = [...found.values()].filter((r) => state.rows.has(r.id)).map((r) => ({ id: r.id, update: Object.fromEntries(PLACED.filter((k) => !isSame(r[k], state.rows.get(r.id)[k])).map((k) => [k, r[k]])) })).filter((x) => Object.keys(x.update).length);
  if (changed.length) await update(`${id}.update`, 'the changed items as they were', 'admin', changed);
};

const uw = {}; // the user workspace of each user
let turned = null; // the user whose profile the part `locale` set to German, with what it was
const memberOf = async (who) => must(await data('key', `{ workspaceMembers(filter: { userEmail: { eq: "${L.CALLERS[who].email}" } }) { edges { node { id locale updatedAt } } } }`, {}), 'workspaceMembers').edges[0].node;
const setLocale = async (who, locale) => must(await meta(who, 'mutation UpdateWorkspaceMemberSettings($input: UpdateWorkspaceMemberSettingsInput!) { updateWorkspaceMemberSettings(input: $input) }',
  { input: { workspaceMemberId: (await memberOf(who)).id, update: { locale } } }, 'UpdateWorkspaceMemberSettings'), 'updateWorkspaceMemberSettings');
/** Sets the profile back and writes down what the change left behind. */
const turnBack = async () => {
  await setLocale(turned.who, turned.locale);
  await sleep(8000);
  const profile = must(await meta(turned.who, '{ currentUser { currentUserWorkspace { locale } } }', {}), 'currentUser').currentUserWorkspace.locale;
  const after = await memberOf(turned.who);
  const timeline = must(await data('key', `{ timelineActivities(first: 60, filter: { createdAt: { gte: "${turned.started}" } }) { edges { node { id name createdAt properties } } } }`, {}), 'timelineActivities').edges.map((e) => e.node);
  write('locale/profile.json', { run: RUN, ...turned, profileAfter: profile, after, timeline });
  if (profile !== turned.locale || after.locale !== turned.locale) throw new Error(`the profile of ${turned.who} is ${profile}, not ${turned.locale}`);
};
let world = {}; // objects, views, records

// ---- the parts ------------------------------------------------------------------------------------------------------------------------------
const objectId = (name) => world.objects.find((o) => o.nameSingular === name)?.id;
const parts = {
  // the gestures of the frontend, in the order a user makes them
  async gestures() {
    const [person, company] = [world.records.person[0], world.records.company[0]];
    const f = { person: uuid(), company: uuid(), view: uuid(), folder: uuid(), object: uuid() };
    const rec = (id, who, name, record, position) => ({ id, type: 'RECORD', targetRecordId: record, targetObjectMetadataId: objectId(name), userWorkspaceId: uw[who], position });
    await create('G.favorite.record', 'add a person to favorites (AddToFavoritesCommand)', 'admin', [rec(f.person, 'admin', 'person', person, 1)]);
    await create('G.favorite.record-company', 'add a company to favorites', 'admin', [rec(f.company, 'admin', 'company', company, 2)]);
    await create('G.favorite.view', 'add a view to favorites (ViewPickerOptionDropdown)', 'admin', [{ id: f.view, type: 'VIEW', viewId: world.view, userWorkspaceId: uw.admin, position: 3 }]);
    await create('G.favorite.object', 'add an object to favorites (useNavigationMenuItemEditController)', 'admin', [{ id: f.object, type: 'OBJECT', position: 4, targetObjectMetadataId: objectId('company'), color: 'blue', userWorkspaceId: uw.admin }]);
    await create('G.favorite.folder', 'a favorite folder', 'admin', [{ id: f.folder, type: 'FOLDER', position: 5, name: 'New folder', icon: null, userWorkspaceId: uw.admin }]);
    await update('G.favorite.folder-rename', 'rename the folder', 'admin', [{ id: f.folder, update: { name: 'Mine' } }]);
    await update('G.favorite.folder-icon', 'icon and colour of the folder', 'admin', [{ id: f.folder, update: { icon: 'IconStar', color: 'green' } }]);
    await update('G.favorite.reorder', 'drag a favorite between two others', 'admin', [{ id: f.view, update: { position: 1.5 } }]);
    await update('G.favorite.into-folder', 'drag a favorite into the folder', 'admin', [{ id: f.person, update: { position: 1, parentId: f.folder } }]);
    await update('G.favorite.into-folder-2', 'a second one into the folder', 'admin', [{ id: f.view, update: { position: 2, parentId: f.folder } }]);
    await update('G.favorite.out-of-folder', 'drag it out of the folder', 'admin', [{ id: f.view, update: { position: 6, parentId: null } }]);
    const many = [uuid(), uuid()];
    await create('G.favorite.records', 'two records at once', 'admin', many.map((id, i) => rec(id, 'admin', 'company', world.records.company[i + 1], 7 + i)));
    await remove('G.unfavorite.records', 'remove two favorites at once (RemoveFromFavoritesCommand)', 'admin', many);
    await remove('G.unfavorite.view', 'remove a favorite', 'admin', [f.view]);
    await remove('G.favorite.folder-delete', 'delete the folder with a favorite in it', 'admin', [f.folder]);
    await remove('G.unfavorite.rest', 'remove the others', 'admin', [f.company, f.object]);
    // the workspace menu: what saving the edited layout sends
    const w = { folder: uuid(), object: uuid(), view: uuid(), link: uuid(), record: uuid(), page: uuid(), section: uuid(), tab: uuid(), native: uuid() };
    await create('G.menu.create', 'saving the edited menu: a folder, an object, a view, a link, a record, a page', 'admin', [
      { id: w.folder, type: 'FOLDER', position: 20000, name: 'New folder', icon: null, parentId: world.workspaceSection },
      { id: w.object, type: 'OBJECT', position: 0, targetObjectMetadataId: objectId('company'), parentId: w.folder, color: 'blue' },
      { id: w.view, type: 'VIEW', position: 1, viewId: world.view, parentId: w.folder },
      { id: w.link, type: 'LINK', position: 2, name: 'Link', link: 'https://example.com/a', parentId: w.folder },
      { id: w.record, type: 'RECORD', position: 3, targetRecordId: person, targetObjectMetadataId: objectId('person'), parentId: w.folder },
      { id: w.page, type: 'PAGE_LAYOUT', position: 4, pageLayoutId: world.standalonePage, name: 'Page', icon: 'IconStar', parentId: w.folder }]);
    await create('G.menu.section', 'a section with a limit', 'admin', [{ id: w.section, type: 'SECTION', position: 20001, name: 'New section', icon: null, visibleItemLimit: 5 }]);
    await create('G.menu.tab', 'a tab', 'admin', [{ id: w.tab, type: 'TAB', position: 20002, name: 'New tab', icon: 'IconApps' }]);
    await create('G.menu.native', 'a native page', 'admin', [{ id: w.native, type: 'NATIVE_PAGE', position: 0, nativePageKey: 'workflows', parentId: w.tab }]);
    await update('G.menu.save', 'saving several changes: a move, a name, a link, an icon, a colour, a limit', 'admin', [
      { id: w.folder, update: { position: 19999, name: 'Folder', icon: 'IconFolder', color: 'red' } },
      { id: w.link, update: { name: 'Example', link: 'https://example.com/b' } },
      { id: w.section, update: { visibleItemLimit: 7, icon: 'IconApps' } },
      { id: w.object, update: { position: 5, parentId: w.section } }]);
    await update('G.menu.section-into-tab', 'a section moved into the tab', 'admin', [{ id: w.section, update: { position: 1, parentId: w.tab } }]);
    await update('G.menu.condition', 'a visibility restriction', 'admin', [{ id: w.section, update: { conditionalAvailability: CONDITION } }]);
    await update('G.menu.condition-off', 'the restriction taken away', 'admin', [{ id: w.section, update: { conditionalAvailability: null } }]);
    await remove('G.menu.delete-tab', 'the tab with the section and the item in it', 'admin', [w.tab]);
    await remove('G.menu.delete-folder', 'the folder with four items', 'admin', [w.folder]);
    await sweep();
  },

  // each check of the reference, one request each
  async probes() {
    const base = { folder: uuid(), section: uuid(), tab: uuid(), view: uuid(), userFolder: uuid(), userItem: uuid(), memberItem: uuid(), memberFolder: uuid() };
    await create('P.base.workspace', 'the items the probes need', 'admin', [
      { id: base.tab, type: 'TAB', name: 'T', position: 30000 }, { id: base.section, type: 'SECTION', name: 'S', position: 30001, parentId: base.tab },
      { id: base.folder, type: 'FOLDER', name: 'F', position: 30002, parentId: base.section }, { id: base.view, type: 'VIEW', viewId: world.view, position: 0, parentId: base.folder }]);
    await create('P.base.user', 'the favorites the probes need', 'admin', [{ id: base.userFolder, type: 'FOLDER', name: 'UF', position: 1, userWorkspaceId: uw.admin }, { id: base.userItem, type: 'VIEW', viewId: world.view, position: 2, userWorkspaceId: uw.admin }]);
    await create('P.base.member', "the Member's favorites", 'member', [{ id: base.memberFolder, type: 'FOLDER', name: 'MF', position: 1, userWorkspaceId: uw.member }, { id: base.memberItem, type: 'VIEW', viewId: world.view, position: 2, userWorkspaceId: uw.member }]);
    const c = async (name, input, note, who = 'admin') => { const list = Array.isArray(input) ? input : [input]; await create(`P.create.${name}`, name, who, list, note); };
    const F = (x = {}) => ({ id: uuid(), type: 'FOLDER', name: 'x', position: 40000, ...x });
    const V = (x = {}) => ({ id: uuid(), type: 'VIEW', viewId: world.view, position: 40000, ...x });
    const K = (x = {}) => ({ id: uuid(), type: 'LINK', name: 'l', link: 'https://example.com', position: 40000, ...x });
    const person = { targetRecordId: world.records.person[0], targetObjectMetadataId: objectId('person') };
    await c('empty', []);
    await c('folder-no-name', { id: uuid(), type: 'FOLDER', position: 1 });
    await c('folder-name-blank', F({ name: '   ' }));
    await c('folder-name-null', F({ name: null }));
    await c('tab-no-name', { id: uuid(), type: 'TAB', position: 1 });
    await c('section-no-name', { id: uuid(), type: 'SECTION', position: 1 });
    await c('record-no-record', { id: uuid(), type: 'RECORD', targetObjectMetadataId: objectId('person'), position: 1 });
    await c('record-no-object', { id: uuid(), type: 'RECORD', targetRecordId: person.targetRecordId, position: 1 });
    await c('record-nothing', { id: uuid(), type: 'RECORD', position: 1 });
    await c('record-unknown-record', { id: uuid(), type: 'RECORD', ...person, targetRecordId: uuid(), position: 1 });
    await c('record-of-another-object', { id: uuid(), type: 'RECORD', ...person, targetObjectMetadataId: objectId('company'), position: 1 });
    await c('record-unknown-object', { id: uuid(), type: 'RECORD', ...person, targetObjectMetadataId: uuid(), position: 1 });
    await c('object-no-object', { id: uuid(), type: 'OBJECT', position: 1 });
    await c('object-unknown', { id: uuid(), type: 'OBJECT', targetObjectMetadataId: uuid(), position: 1 });
    await c('view-no-view', { id: uuid(), type: 'VIEW', position: 1 });
    await c('view-unknown', V({ viewId: uuid() }));
    await c('view-null', V({ viewId: null }));
    await c('view-with-record', V({ ...person }), 'a VIEW that also names a record');
    await c('link-no-link', { id: uuid(), type: 'LINK', name: 'l', position: 1 });
    await c('link-empty', K({ link: '' }));
    await c('link-no-name', { id: uuid(), type: 'LINK', link: 'https://example.com', position: 1 });
    await c('link-internal', K({ link: '/objects/people' }));
    await c('link-hash', K({ link: '#top' }));
    await c('link-double-slash', K({ link: '//example.com' }));
    await c('link-no-protocol', K({ link: 'example.com' }));
    await c('link-javascript', K({ link: 'javascript:alert(1)' }));
    await c('link-words', K({ link: 'not a link' }));
    await c('link-number', K({ link: '12345' }));
    await c('link-mailto', K({ link: 'mailto:a@example.com' }));
    await c('link-localhost', K({ link: 'http://localhost:3000/x' }));
    await c('page-no-page', { id: uuid(), type: 'PAGE_LAYOUT', position: 1 });
    await c('page-unknown', { id: uuid(), type: 'PAGE_LAYOUT', pageLayoutId: uuid(), position: 1 });
    await c('page-not-standalone', { id: uuid(), type: 'PAGE_LAYOUT', pageLayoutId: world.otherPage, position: 1 });
    await c('native-no-key', { id: uuid(), type: 'NATIVE_PAGE', position: 1 });
    await c('native-bad-key', { id: uuid(), type: 'NATIVE_PAGE', nativePageKey: 'nope', position: 1 });
    await c('channel-none', { id: uuid(), type: 'INBOX_CHANNEL', position: 1 });
    await c('channel-mismatch', { id: uuid(), type: 'AGENT_CHAT_CHANNEL', inboxChannelId: uuid(), agentChatChannelId: uuid(), position: 1 });
    await c('workflow-none', { id: uuid(), type: 'WORKFLOW', position: 1 });
    await c('workflow-unknown', { id: uuid(), type: 'WORKFLOW', workflowId: uuid(), position: 1 });
    await c('agent-none', { id: uuid(), type: 'AGENT', position: 1 });
    await c('agent-unknown', { id: uuid(), type: 'AGENT', agentId: uuid(), position: 1 });
    await c('built-in-key-on-folder', F({ builtInSectionKey: 'favorites' }));
    await c('built-in-key-bad', { id: uuid(), type: 'SECTION', builtInSectionKey: 'nope', position: 1 });
    await c('built-in-section', { id: uuid(), type: 'SECTION', builtInSectionKey: 'aiAgents', position: 50000 });
    await c('limit-on-folder', F({ visibleItemLimit: 5 }));
    await c('limit-zero', { id: uuid(), type: 'SECTION', name: 's', visibleItemLimit: 0, position: 1 });
    await c('limit-101', { id: uuid(), type: 'SECTION', name: 's', visibleItemLimit: 101, position: 1 });
    await c('limit-float', { id: uuid(), type: 'SECTION', name: 's', visibleItemLimit: 2.5, position: 1 });
    await c('no-type', { id: uuid(), name: 'x', position: 1 });
    await c('bad-type', { id: uuid(), type: 'BOX', name: 'x', position: 1 });
    await c('unknown-key', F({ foo: 1 }));
    await c('id-not-uuid', F({ id: 'not-a-uuid' }));
    await c('name-number', F({ name: 5 }));
    await c('position-string', F({ position: 'first' }));
    await c('no-id', { type: 'FOLDER', name: 'no id', position: 40001 });
    await c('no-position', { id: uuid(), type: 'FOLDER', name: 'np' }, 'the workspace level: the highest position of the level plus one');
    await c('no-position-in-folder', { id: uuid(), type: 'VIEW', viewId: world.view, parentId: base.folder });
    await c('no-position-two', [{ id: uuid(), type: 'VIEW', viewId: world.view, userWorkspaceId: uw.admin }, { id: uuid(), type: 'VIEW', viewId: world.view, userWorkspaceId: uw.admin }], 'two of one request');
    await c('position-null', F({ position: null }));
    await c('position-taken-negative', F({ position: -12.25 }));
    await c('duplicate-id', F({ id: base.folder }), 'the id of an item that exists');
    { const id = uuid(); await c('duplicate-id-in-request', [F({ id }), F({ id })]); }
    await c('two-one-invalid', [F(), F({ name: '' })], 'all or nothing');
    await c('two-both-invalid', [K({ link: 'nope nope' }), F({ name: '' })]);
    await c('unknown-parent', V({ parentId: uuid() }));
    await c('parent-is-self', (() => { const id = uuid(); return F({ id, parentId: id }); })());
    await c('parent-is-a-view', V({ parentId: base.view }));
    await c('folder-in-folder', F({ parentId: base.folder }));
    await c('section-in-section', { id: uuid(), type: 'SECTION', name: 's', parentId: base.section, position: 1 });
    await c('section-in-folder', { id: uuid(), type: 'SECTION', name: 's', parentId: base.folder, position: 1 });
    await c('tab-in-tab', { id: uuid(), type: 'TAB', name: 't', parentId: base.tab, position: 1 });
    await c('in-home-tab', V({ parentId: world.homeTab }));
    await c('in-built-in-section', V({ parentId: world.builtInSection }));
    await c('folder-id-alias', V({ folderId: base.folder }));
    await c('folder-id-mismatch', V({ folderId: base.folder, parentId: base.section }));
    await c('child-before-parent', (() => { const id = uuid(); return [V({ parentId: id }), F({ id })]; })(), 'the parent is made by the same request, listed after its child');
    await c('user-item-in-workspace-folder', V({ userWorkspaceId: uw.admin, parentId: base.folder }));
    await c('workspace-item-in-user-folder', V({ parentId: base.userFolder }));
    await c('in-another-users-folder', V({ userWorkspaceId: uw.admin, parentId: base.memberFolder }));
    await c('for-another-user', V({ userWorkspaceId: uw.member }), "a favorite asked for another user's workspace membership");
    await c('user-null', V({ userWorkspaceId: null }));
    await c('condition', F({ conditionalAvailability: CONDITION }));
    await c('condition-unknown-name', F({ conditionalAvailability: { type: 'VARIABLE', path: 'nope' } }));
    await c('condition-not-a-tree', F({ conditionalAvailability: { a: 1 } }));
    await c('condition-string', F({ conditionalAvailability: 'true' }));
    await c('record-with-name', { id: uuid(), type: 'RECORD', ...person, name: 'given', icon: 'IconUser', color: 'red', position: 1 });
    const u = (name, id, up, note, who = 'admin') => update(`P.update.${name}`, name, who, [{ id, update: up }], note);
    await update('P.update.empty', 'empty', 'admin', []);
    await u('unknown', uuid(), { position: 1 });
    await u('not-uuid', 'not-a-uuid', { position: 1 });
    await u('nothing', base.folder, {});
    await u('same-values', base.folder, { name: 'F', position: 30002 });
    await u('name-null', base.folder, { name: null });
    await u('name-empty', base.folder, { name: '' });
    await u('name-of-a-view', base.view, { name: 'given' });
    await u('name-of-a-view-off', base.view, { name: null });
    await u('link-of-a-view', base.view, { link: 'not a link' }, 'a property the type does not use');
    await u('position-null', base.view, { position: null });
    await u('active-null', base.view, { isActive: null });
    await u('hide-own', base.view, { isActive: false }, "an item of the workspace's own application");
    await u('show-own', base.view, { isActive: true });
    await u('limit-on-folder', base.folder, { visibleItemLimit: 3 });
    await u('limit-of-section', base.section, { visibleItemLimit: 3 });
    await u('limit-off', base.section, { visibleItemLimit: null });
    await u('limit-101', base.section, { visibleItemLimit: 101 });
    await u('page-on-a-view', base.view, { pageLayoutId: world.standalonePage });
    await u('page-on-a-view-off', base.view, { pageLayoutId: null });
    await u('page-unknown', base.view, { pageLayoutId: uuid() });
    await u('type', base.view, { type: 'FOLDER' });
    await u('parent-self', base.folder, { parentId: base.folder });
    await u('parent-circular', base.section, { parentId: base.folder });
    await u('parent-unknown', base.view, { parentId: uuid() });
    await u('parent-a-view', base.folder, { parentId: base.view });
    await u('parent-home-tab', base.folder, { parentId: world.homeTab });
    await u('parent-built-in', base.view, { parentId: world.builtInSection });
    await u('parent-folder-id', base.view, { folderId: base.section });
    await u('parent-mismatch', base.view, { folderId: base.section, parentId: base.folder });
    await u('user-item-into-workspace-folder', base.userItem, { parentId: base.folder });
    await u('user-item-out-again', base.userItem, { parentId: null });
    await u('condition', base.view, { conditionalAvailability: CONDITION });
    await u('condition-same', base.view, { conditionalAvailability: CONDITION });
    await u('condition-bad', base.view, { conditionalAvailability: { type: 'VARIABLE', path: 'nope' } });
    await u('condition-off', base.view, { conditionalAvailability: null });
    await update('P.update.two', 'two items', 'admin', [{ id: base.folder, update: { name: 'F2' } }, { id: base.userFolder, update: { name: 'UF2' } }], 'a workspace item and a favorite in one request');
    await update('P.update.two-other-order', 'the same two, listed the other way round', 'admin', [{ id: base.userFolder, update: { name: 'UF3' } }, { id: base.folder, update: { name: 'F3' } }]);
    await update('P.update.one-of-two-unknown', 'all or nothing', 'admin', [{ id: base.folder, update: { name: 'F4' } }, { id: uuid(), update: { name: 'z' } }]);
    await update('P.update.one-of-two-invalid', 'all or nothing', 'admin', [{ id: base.folder, update: { name: 'F5' } }, { id: base.userFolder, update: { name: '' } }]);
    await update('P.update.one-of-two-the-same', 'one changes, one does not', 'admin', [{ id: base.folder, update: { name: 'F6' } }, { id: base.userFolder, update: { name: 'UF3' } }]);
    await update('P.update.twice-the-same-item', 'one item twice', 'admin', [{ id: base.folder, update: { name: 'F7' } }, { id: base.folder, update: { position: 30005 } }]);
    await u('of-another-user', base.memberItem, { position: 9 });
    const d = (name, ids, note, who = 'admin') => remove(`P.delete.${name}`, name, who, ids, note);
    await d('empty', []);
    await d('unknown', [uuid()]);
    await d('not-uuid', ['not-a-uuid']);
    await d('of-another-user', [base.memberItem]);
    await d('valid-and-unknown', [base.userItem, uuid()]);
    { const [a, b, x] = [uuid(), uuid(), uuid()];
      await create('P.delete.base', 'a folder with an item, and an item', 'admin', [F({ id: a }), V({ id: b, parentId: a }), V({ id: x })]);
      await d('twice-the-same', [x, x]);
      await d('child-and-parent', [b, a]); }
    { const [a, b, x] = [uuid(), uuid(), uuid()];
      await create('P.delete.base-mixed', 'a workspace folder holding a workspace item and a favorite', 'admin', [F({ id: a }), V({ id: b, parentId: a }), V({ id: x, parentId: a, userWorkspaceId: uw.admin })]);
      await d('folder-holding-a-favorite', [a]); }
    await d('tab-with-a-tree', [base.tab]);
    await remove('P.delete.member', "the Member's own", 'member', [base.memberFolder, base.memberItem]);
    await sweep();
  },

  // what the first probes left open: visibility rules, links, requests of several items
  async more() {
    const at = 41000; let n = 0;
    const F = (x = {}) => ({ id: uuid(), type: 'FOLDER', name: 'x', position: at + n++, ...x });
    const V = (x = {}) => ({ id: uuid(), type: 'VIEW', viewId: world.view, position: at + n++, ...x });
    const v = (path) => ({ type: 'VARIABLE', path }); const l = (value) => ({ type: 'LITERAL', value });
    const is = (left, right, operator = 'EQUAL') => ({ type: 'COMPARISON', operator, left, right });
    const conditions = {
      literal: l(true), variable: v('device'), 'variable-path': v('permissionFlags.LAYOUTS'), 'feature-flag': v('featureFlags.IS_X'), role: is(v('currentRole.label'), l('Admin')), member: is(v('currentWorkspaceMember.id'), l('x'), 'NOT_EQUAL'),
      group: { type: 'GROUP', logicalOperator: 'AND', children: [is(v('device'), l('MOBILE')), v('permissionFlags.X')] }, or: { type: 'GROUP', logicalOperator: 'OR', children: [l(false)] }, not: { type: 'NOT', child: v('device') },
      call: { type: 'FUNCTION_CALL', functionName: 'isDefined', arguments: [v('device')] }, less: is(l(1), l(2), 'LESS_THAN'), 'field-record': { type: 'FIELD', record: 'currentRole', fieldUniversalIdentifier: 'x' },
      'nested-unknown': { type: 'NOT', child: is(v('objectMetadataItem.id'), l(1)) }, 'two-unknown': { type: 'GROUP', logicalOperator: 'AND', children: [is(l(1), v('b')), v('a')] }, 'unknown-function': { type: 'FUNCTION_CALL', functionName: 'nope', arguments: [] },
      'field-no-record': { type: 'FIELD', fieldUniversalIdentifier: 'x' }, 'unknown-operator': is(l(1), l(2), 'LIKE'), 'extra-key': { ...l(1), note: 'x' }, 'empty-group': { type: 'GROUP', logicalOperator: 'AND', children: [] }, 'literal-null': l(null), 'bad-path': v('device..x'), list: [], number: 5 };
    for (const [k, x] of Object.entries(conditions)) await create(`N.condition.${k}`, k, 'admin', [F({ conditionalAvailability: x })]);
    const links = { spaces: ' https://example.com ', upper: 'HTTP://EXAMPLE.COM/A', ftp: 'ftp://example.com', word: 'example', underscore: 'https://a_b.example.com', idn: 'https://b\u00fccher.example', ip: '1.2.3.4', ipv6: 'https://[::1]/', port: 'https://example.com:99999', tel: 'tel:123456', dot: 'example.com.', dash: 'https://-a.example.com', user: 'https://u:p@example.com', backslash: '/a\\b', slash: '/', 'hash-only': '#', 'number-path': '123/abc', 'number-host': 'https://123', short: 'a.b', query: 'example.com?x=1', percent: 'https://ex%41mple.com' };
    for (const [k, x] of Object.entries(links)) await create(`N.link.${k}`, x, 'admin', [{ id: uuid(), type: 'LINK', name: 'l', link: x, position: at + n++ }]);
    const t = { tab: uuid(), section: uuid(), folder: uuid(), view: uuid(), folder2: uuid(), link: uuid() };
    await create('N.tree.create', 'a tree of four levels, the leaves first', 'admin', [V({ id: t.view, parentId: t.folder }), F({ id: t.folder, parentId: t.section }), { id: t.section, type: 'SECTION', name: 's', position: at + n++, parentId: t.tab }, { id: t.tab, type: 'TAB', name: 't', position: at + n++ }, F({ id: t.folder2 }), { id: t.link, type: 'LINK', name: 'l', link: 'example.com', position: at + n++ }]);
    const u = (name, id, up) => update(`N.update.${name}`, name, 'admin', [{ id, update: up }]);
    await u('same-parent', t.view, { parentId: t.folder, name: null });
    await u('link-null', t.link, { link: null });
    await u('link-empty-name', t.link, { name: '' });
    await u('name-spaces', t.folder2, { name: '  two  ' });
    await u('conditions-differ-by-key-order', t.folder2, { conditionalAvailability: { type: 'NOT', child: v('device') } });
    await u('conditions-same-in-another-order', t.folder2, { conditionalAvailability: { child: { path: 'device', type: 'VARIABLE' }, type: 'NOT' } });
    await u('folder-id-null', t.view, { folderId: null });
    await u('all-at-once', t.view, { parentId: t.folder2, position: 1.25, name: 'v', icon: 'I', color: 'c', link: 'z' });
    await u('hide-own-and-invalid', t.folder, { isActive: false, name: '' });
    await update('N.update.twice-without-a-change', 'one item twice, nothing changed', 'admin', [{ id: t.folder, update: {} }, { id: t.folder, update: {} }]);
    await update('N.update.swap', 'a folder into a tab and its old section away from it', 'admin', [{ id: t.folder, update: { parentId: t.tab } }, { id: t.section, update: { parentId: null } }]);
    await update('N.update.invalid-order', 'two invalid ones', 'admin', [{ id: t.view, update: { parentId: t.section, visibleItemLimit: 3 } }, { id: t.folder, update: { name: ' ', parentId: t.folder2 } }]);
    await create('N.create.invalid-and-unknown', 'an invalid one and one with an unknown view', 'admin', [F({ name: '' }), V({ viewId: uuid() })]);
    await create('N.create.two-unknown-relations', 'an unknown object and an unknown view', 'admin', [V({ viewId: uuid(), targetObjectMetadataId: uuid() })]);
    await create('N.create.unknown-view-and-parent', 'an unknown parent and an unknown view', 'admin', [V({ viewId: uuid(), parentId: uuid() })]);
    await create('N.create.upper-case-id', 'an id in capitals', 'admin', [F({ id: uuid().toUpperCase() })]).catch(() => {});
    await create('N.create.favorite-tab', 'a tab and a section of a user', 'admin', [{ id: uuid(), type: 'TAB', name: 'ut', position: 1, userWorkspaceId: uw.admin }, { id: uuid(), type: 'SECTION', name: 'us', position: 2, userWorkspaceId: uw.admin, visibleItemLimit: 100 }]);
    const m = [uuid(), uuid(), uuid(), uuid()];
    await create('N.mixed.create', 'a folder of the workspace', 'admin', [F({ id: m[0] })]);
    await create('N.mixed.member', "a folder of the Member in it, with a favorite", 'member', [{ id: m[1], type: 'FOLDER', name: 'mf', position: 1, parentId: m[0], userWorkspaceId: uw.member }, { id: m[2], type: 'VIEW', viewId: world.view, position: 1, parentId: m[1], userWorkspaceId: uw.member }]);
    await update('N.mixed.update', 'the folder renamed', 'admin', [{ id: m[0], update: { name: 'y' } }]);
    await remove('N.mixed.delete', 'the folder deleted', 'admin', [m[0]]);
    await remove('N.tree.delete', 'three of them, a child before its parent', 'admin', [t.folder, t.link, t.tab, t.folder2]);
    await sweep();
  },

  // each caller on an item of its own, on another's and on the workspace's
  async who() {
    const w = { a: uuid(), b: uuid() };
    await create('W.base', "the workspace's items", 'admin', [{ id: w.a, type: 'VIEW', viewId: world.view, position: 60000 }, { id: w.b, type: 'FOLDER', name: 'B', position: 60001 }]);
    const own = {}; const refusedMenu = new Set();
    for (const who of ['admin', 'member', 'guest', 'demo', 'key']) {
      own[who] = uuid();
      await create(`W.${who}.own.create`, 'a favorite of one\'s own', who, [{ id: own[who], type: 'VIEW', viewId: world.view, position: 1, userWorkspaceId: who === 'key' ? uw.admin : uw[who] }], who === 'key' ? 'the key names the membership of Admin' : undefined);
      await create(`W.${who}.workspace.create`, 'an item for everybody', who, [{ id: uuid(), type: 'VIEW', viewId: world.view, position: 60002 }]);
      if (cases.at(-1).sub === 'PERMISSION_DENIED' || cases.at(-1).code === 'FORBIDDEN') refusedMenu.add(who);
      await create(`W.${who}.both.create`, 'a favorite and an item for everybody in one request', who, [{ id: uuid(), type: 'VIEW', viewId: world.view, position: 2, userWorkspaceId: who === 'key' ? uw.admin : uw[who] }, { id: uuid(), type: 'VIEW', viewId: world.view, position: 60003 }]);
      if (who !== 'key') await update(`W.${who}.own.update`, 'moves its own', who, [{ id: own[who], update: { position: 5 } }]);
      await update(`W.${who}.workspace.update`, "moves the workspace's", who, [{ id: w.a, update: { position: 60000 + ['admin', 'member', 'guest', 'demo', 'key'].indexOf(who) + 0.5 } }]);
      await update(`W.${who}.unknown.update`, 'an item that does not exist', who, [{ id: uuid(), update: { position: 5 } }]);
      await remove(`W.${who}.unknown.delete`, 'an item that does not exist', who, [uuid()]);
      await remove(`W.${who}.workspace.delete`, "deletes the workspace's", who, [w.b]);
      if (!state.rows.has(w.b)) { w.b = uuid(); await create(`W.${who}.base-again`, 'the item again', 'admin', [{ id: w.b, type: 'FOLDER', name: 'B', position: 60001 }]); }
      if (refusedMenu.has(who)) await run(`W.${who}.reset`, 'the reset by a caller who may not', who, 'ResetNavigationMenuHomeToDefault', {});
    }
    for (const who of ['admin', 'member', 'guest', 'demo', 'key']) for (const other of ['admin', 'member']) if (who !== other) {
      await update(`W.${who}.of-${other}.update`, `moves a favorite of ${other}`, who, [{ id: own[other], update: { position: 7 } }]);
      await remove(`W.${who}.of-${other}.delete`, `deletes a favorite of ${other}`, who, [own[other]]);
      const one = await meta(who, GET_ONE, { id: own[other] }, 'GetNavigationMenuItem');
      L.record(`W.${who}.of-${other}.get`, who, `navigationMenuItem(id) of a favorite of ${other}`, { operationName: 'GetNavigationMenuItem', query: GET_ONE, variables: { id: own[other] } }, one);
    }
    for (const who of ['member', 'guest', 'demo']) await remove(`W.${who}.own.delete`, 'deletes its own', who, [own[who]]);
    await sweep();
  },

  // `targetRecordIdentifier`: one record of every object, read by every caller; then records made for it
  async identifiers() {
    const made = [];
    // the two whose identifier depends on the reader come last: ours refuses them by name, and the cases after would stand on other rows
    const late = ['calendarEvent', 'inboxThread'];
    const names = Object.keys(world.records);
    for (const name of [...names.filter((n) => !late.includes(n)), ...late.filter((n) => names.includes(n))]) {
      const ids = world.records[name];
      if (!ids.length) continue;
      if (name === late[0]) await remove('I.object.delete', 'all of them away', 'admin', made.splice(0).filter((x) => state.rows.has(x)));
      const id = uuid();
      await create(`I.object.${name}`, `a record of ${name}`, 'admin', [{ id, type: 'RECORD', targetRecordId: ids[0], targetObjectMetadataId: objectId(name), position: 70000 + made.length }]);
      made.push(id);
    }
    await remove('I.object.delete-late', 'the last ones away', 'admin', made.filter((id) => state.rows.has(id)));
    const make = async (object, input, name) => {
      const field = `create${object[0].toUpperCase()}${object.slice(1)}`;
      const row = must(await data('admin', `mutation M($d: ${object[0].toUpperCase()}${object.slice(1)}CreateInput!) { ${field}(data: $d) { id } }`, { d: input }), field);
      world.madeRecords.push([object, row.id]);
      const id = uuid();
      await create(`I.record.${name}`, `a ${object} ${JSON.stringify(input)}`, 'admin', [{ id, type: 'RECORD', targetRecordId: row.id, targetObjectMetadataId: objectId(object), position: 1, userWorkspaceId: uw.admin }], undefined);
      return [row.id, id];
    };
    await make('person', {}, 'person-no-name');
    await make('person', { name: { firstName: ' Ann ', lastName: '' } }, 'person-first-name-with-spaces');
    await make('person', { name: { firstName: '', lastName: 'Lee' } }, 'person-last-name');
    await make('company', { name: '' }, 'company-no-name');
    const domains = { www: 'https://www.example.com/a/b', upper: 'HTTPS://WWW.Example.COM', bare: 'example.org', words: 'not a domain', port: 'http://example.com:8080', spaces: '  example.net ', idn: 'https://bücher.example', user: 'https://u:p@example.com/', trailing: 'https://example.com/', ip: 'http://127.0.0.1/x', empty: '' };
    for (const [k, v] of Object.entries(domains)) await make('company', { name: `eck ${RUN} ${k}`, domainName: { primaryLinkUrl: v, primaryLinkLabel: '' } }, `company-domain-${k}`).catch((e) => cases.push({ id: `I.record.company-domain-${k}`, skipped: String(e.message).slice(0, 200) }));
    await make('task', { title: '' }, 'task-no-title');
    await sweep();
  },

  // a record or a view that an item points at goes away: what becomes of the item
  async cascade() {
    const doc = (field, object) => `mutation M($id: UUID!) { ${field}(id: $id) { id } }`.replace('M(', `${object}(`);
    const items = { admin: uuid(), member: uuid(), all: uuid() };
    const row = must(await data('admin', 'mutation M($d: PersonCreateInput!) { createPerson(data: $d) { id } }', { d: { name: { firstName: 'Eck', lastName: RUN } } }), 'createPerson');
    world.madeRecords.push(['person', row.id]);
    const target = { type: 'RECORD', targetRecordId: row.id, targetObjectMetadataId: objectId('person') };
    await create('C.record.admin', "Admin's favorite of the person", 'admin', [{ id: items.admin, ...target, position: 1, userWorkspaceId: uw.admin }]);
    await create('C.record.member', "the Member's favorite of it", 'member', [{ id: items.member, ...target, position: 1, userWorkspaceId: uw.member }]);
    await create('C.record.workspace', 'an item for everybody', 'admin', [{ id: items.all, ...target, position: 60000 }]);
    const effect = async (id, title, request) => {
      const from = Object.fromEntries(USERS.map((u) => [u, streams[u].frames.length]));
      const before = state;
      const t = Date.now();
      const r = await request();
      let first = null;
      for (let i = 0; i < 40; i++) { state = await readState(); if (first === null && !isSame([...before.rows], [...state.rows])) first = Date.now() - t; if (first !== null) break; await sleep(200); }
      await sleep(1500); state = await readState();
      const frames = Object.fromEntries(USERS.map((u) => [u, navigationFrames(streams[u], from[u])]).filter(([, f]) => f.length));
      L.record(id, 'admin', title, r.asked, r, undefined, { run: RUN, before: versus(baseline.rows, before.rows), change: versus(before.rows, state.rows), firstSeenAfterMs: first, hashes: movedHashes(before.hashes, state.hashes), identifiers: state.identifiers, frames, ...(LISTS ? { lists: state.seen } : {}) });
      cases.push({ id, gone: versus(before.rows, state.rows).gone.length, changed: versus(before.rows, state.rows).rows.length, firstSeenAfterMs: first, frames: Object.fromEntries(Object.entries(frames).map(([u, f]) => [u, f.map((e) => `${e.length} ${e[0].type}`)])) });
    };
    const send = (field, variables, token_ = data, query = null) => async () => { const q = query ?? doc(field, 'M'); const r = await token_('admin', q, variables); return { ...r, asked: { query: q, variables } }; };
    await effect('C.record.rename', 'the person is renamed', send('updatePerson', { id: row.id, data: { name: { firstName: 'Eck2', lastName: RUN } } }, data, 'mutation M($id: UUID!, $data: PersonUpdateInput!) { updatePerson(id: $id, data: $data) { id } }'));
    await effect('C.record.delete', 'the person is deleted (soft)', send('deletePerson', { id: row.id }));
    await effect('C.record.restore', 'the person is restored', send('restorePerson', { id: row.id }));
    const again = uuid();
    await create('C.record.again', 'a favorite of it again', 'admin', [{ id: again, ...target, position: 1, userWorkspaceId: uw.admin }]);
    await effect('C.record.destroy', 'the person is destroyed', send('destroyPerson', { id: row.id }));
    // a view
    const view = uuid(); const v = { admin: uuid(), all: uuid() };
    must(await meta('admin', 'mutation M($input: CreateViewInput!) { createView(input: $input) { id } }', { input: { id: view, name: `eck-wp075-${RUN}`, icon: 'IconList', objectMetadataId: objectId('person') } }), 'createView');
    world.madeViews.push(view);
    await sleep(500); state = await readState();
    await create('C.view.admin', "a favorite of a view", 'admin', [{ id: v.admin, type: 'VIEW', viewId: view, position: 1, userWorkspaceId: uw.admin }]);
    await create('C.view.workspace', 'an item for everybody', 'admin', [{ id: v.all, type: 'VIEW', viewId: view, position: 60001 }]);
    await effect('C.view.destroy', 'the view is destroyed', async () => { const query = 'mutation DestroyView($id: String!) { destroyView(id: $id) }'; const r = await meta('admin', query, { id: view }); return { ...r, asked: { query, variables: { id: view } } }; });
    await sweep();
  },


  // items of the standard application and of an installed one: hidden, shown, edited, deleted; the reset as a user presses it
  async standard() {
    const rows = [...state.rows.values()].filter((x) => !x.userWorkspaceId);
    const by = (u) => rows.find((x) => x.universalIdentifier === u);
    const item = by('20202020-b002-4b02-8b02-c0aba11c0002'); const folder = by('20202020-b00c-4b0c-8b0c-c0aba11c000c'); const child = by('20202020-b00b-4b0b-8b0b-c0aba11c000b');
    const other = by('20202020-b003-4b03-8b03-c0aba11c0003'); const foreign = rows.find((x) => x.name === 'Devices');
    if (![item, folder, child, other, foreign].every(Boolean)) throw new Error('the items the part needs are not there');
    found = new Map(rows.map((x) => [x.id, x]));
    write('state/standard-before.json', { run: RUN, rows, seen: state.seen });
    await run('S.reset.plain', 'the reset of the menu as it was found', 'admin', 'ResetNavigationMenuHomeToDefault', {});
    await run('S.reset.plain-again', 'and again', 'admin', 'ResetNavigationMenuHomeToDefault', {});
    await putBack('S.back.1');
    const one = (id, title, x, up) => update(id, title, 'admin', [{ id: x.id, update: up }]);
    await one('S.hide', 'hide a standard item', item, { isActive: false });
    await one('S.hide-again', 'hide it again', item, { isActive: false });
    await one('S.hidden-condition', 'a restriction on the hidden item', item, { conditionalAvailability: CONDITION });
    await one('S.show', 'show it again, the restriction stays', item, { isActive: true });
    await one('S.condition-off', 'the restriction away', item, { conditionalAvailability: null });
    await one('S.edit', 'name, icon, colour and position of a standard item', item, { name: 'Edited', icon: 'IconX', color: 'red', position: 5.5 });
    await one('S.edit-section', 'a standard folder renamed', folder, { name: 'Renamed' });
    await remove('S.delete', 'delete a standard item', 'admin', [item.id]);
    await remove('S.delete-again', 'delete it again', 'admin', [item.id]);
    await one('S.show-deleted', 'show the deleted one', item, { isActive: true });
    await one('S.foreign-hide', 'hide an item of an installed application', foreign, { isActive: false });
    await one('S.foreign-show', 'show it again', foreign, { isActive: true });
    await one('S.foreign-edit', 'its name and position', foreign, { name: 'Mine now', position: 0.5 });
    await remove('S.foreign-delete', 'delete it', 'admin', [foreign.id]);
    await remove('S.delete-folder', 'delete a standard folder with two standard items', 'admin', [folder.id]);
    await putBack('S.back.2');
    const f = uuid();
    await create('S.own-folder', 'a folder of the workspace', 'admin', [{ id: f, type: 'FOLDER', name: 'Around', position: 80000, parentId: world.workspaceSection }]);
    await one('S.into-own-folder', 'a standard item moved into it', child, { parentId: f, position: 0 });
    await remove('S.delete-own-folder', 'the folder deleted with the standard item in it', 'admin', [f]);
    await putBack('S.back.3');
    const own = { tab: uuid(), folder: uuid(), link: uuid(), view: uuid(), kept: uuid(), favorite: uuid() };
    await create('S.reset.items', 'items of the workspace in the Home menu, one in a tab, a favorite', 'admin', [
      { id: own.tab, type: 'TAB', name: 'Kept', position: 90000 }, { id: own.folder, type: 'FOLDER', name: 'Goes', position: 1, parentId: world.workspaceSection },
      { id: own.link, type: 'LINK', name: 'Goes too', link: 'https://example.com', position: 0, parentId: own.folder }, { id: own.view, type: 'VIEW', viewId: world.view, position: 2 },
      { id: own.kept, type: 'VIEW', viewId: world.view, position: 5, parentId: own.tab }, { id: own.favorite, type: 'VIEW', viewId: world.view, position: 5, userWorkspaceId: uw.admin }]);
    await update('S.reset.edits', 'standard items renamed, moved into our folder and into the tab, hidden, restricted; an installed one hidden', 'admin', [
      { id: folder.id, update: { name: 'Renamed', icon: 'IconX', color: 'red', position: 77 } }, { id: child.id, update: { parentId: own.folder } }, { id: item.id, update: { isActive: false, conditionalAvailability: CONDITION } },
      { id: other.id, update: { parentId: own.tab, position: 3 } }, { id: foreign.id, update: { isActive: false, name: 'Mine now' } }]);
    for (const who of ['guest', 'member']) await run(`S.reset.${who}`, `the reset asked by ${who}`, who, 'ResetNavigationMenuHomeToDefault', {});
    await run('S.reset.edited', 'the reset of the edited menu', 'admin', 'ResetNavigationMenuHomeToDefault', {});
    await sweep();
    await putBack('S.back.4');
  },

  // a folder whose name is a word of the catalog, by the language of the caller, of the reader and of the stream
  async locale() {
    L.setOutDir(path.join(OUT, 'locale/cases'));
    const german = opt('german', '');
    if (german && !USERS.slice(1).includes(german)) throw new Error('--german names member, guest or demo');
    const readers = [['key', 'de-DE'], ['key', 'fr-FR'], ['key', 'en'], ['admin', 'de-DE'], ['admin', 'en'], ['member', 'de-DE'], ['member', 'en'], ...(german ? [[german, 'en']] : [])];
    const listeners = [['admin', 'de-DE'], ['admin', 'en'], ['member', 'de-DE'], ['member', 'en'], ...USERS.filter((u) => !['admin', 'member'].includes(u)).map((u) => [u, 'en'])];
    const at = ([who, locale]) => `${who} ${locale}`;
    const profileOf = async (who) => must(await meta(who, '{ currentUser { currentUserWorkspace { locale } } }', {}), 'currentUser').currentUserWorkspace.locale;
    const profiles = {};
    for (const who of USERS) profiles[who] = await profileOf(who);
    if (german) {
      const found = { who: german, locale: profiles[german], started: new Date().toISOString(), before: await memberOf(german) };
      if (found.locale === 'de-DE') throw new Error(`the profile of ${german} is de-DE already: another run did not put it back`);
      turned = found;
      await setLocale(german, 'de-DE');
      profiles[german] = await profileOf(german);
      if (profiles[german] !== 'de-DE') throw new Error(`the profile of ${german} is ${profiles[german]}`);
    }
    const list = async ([who, locale]) => must(await meta(who, FIND_MANY, {}, 'FindManyNavigationMenuItems', locale), 'navigationMenuItems');
    const found = {};
    for (const r of readers) found[at(r)] = Object.fromEntries((await list(r)).filter((x) => x.name !== null).map((x) => [x.id, x.name]));
    const ofKey = await openStream(TARGET, KEY, 'de-DE').then((s) => { s.close(); return 'opened'; }, (e) => ({ status: e.status, frames: e.frames }));
    write('locale/names-found.json', { run: RUN, profiles, names: found, streamOfTheKey: ofKey });
    for (const l of listeners) streams[at(l)] = await openStream(TARGET, token(l[0]), l[1]);
    if (german) { listeners.push([german, 'opened before']); streams[`${german} opened before`] = streams[german]; }
    const ask = async (id, title, who, locale, operation, variables) => {
      guard(variables);
      for (const x of variables.inputs ?? []) if (!x.update) mine.add(x.id);
      const ids = variables.ids ?? variables.inputs.map((x) => x.id);
      const from = Object.fromEntries(listeners.map((l) => [at(l), streams[at(l)].frames.length]));
      const r = await meta(who, DOCS[operation], variables, operation, locale);
      const reads = {};
      for (const reader of readers) reads[at(reader)] = Object.fromEntries((await list(reader)).filter((x) => mine.has(x.id)).map((x) => [x.id, x.name]));
      await sleep(2500);
      const frames = Object.fromEntries(listeners.map((l) => [at(l), navigationFrames(streams[at(l)], from[at(l)])]).filter(([, f]) => f.length));
      L.record(id, who, title, { operationName: operation, variables, headers: { 'x-locale': locale } }, r, undefined, { run: RUN, profile: profiles[who] ?? null, reads, frames });
      const answer = r.body?.data?.[FIELD[operation]];
      const named = (e) => ['before', 'after'].map((k) => e.properties?.[k]?.name).map((n) => (n === undefined ? '-' : n)).join(' > ');
      cases.push({ id, who, locale, operation, ids, status: r.status, errors: r.body?.errors?.map((e) => e.message), answer: answer?.map((x) => x.name),
        reads: Object.fromEntries(Object.entries(reads).map(([k, v]) => [k, Object.values(v)])), frames: Object.fromEntries(Object.entries(frames).map(([k, f]) => [k, f.flat().map((e) => `${e.type} ${named(e)}${e.properties?.diff ? ` ${JSON.stringify(e.properties.diff)}` : ''}`)])) });
    };
    const series = async (name, who, locale, owner) => {
      const [home, open] = [uuid(), uuid()];
      const folder = (id, n, position) => ({ inputs: [{ id, type: 'FOLDER', name: n, position, ...owner }] });
      await ask(`L.${name}.create-home`, 'a folder named Home', who, locale, 'CreateManyNavigationMenuItems', folder(home, 'Home', 70001));
      await ask(`L.${name}.create-open`, 'a folder named Open', who, locale, 'CreateManyNavigationMenuItems', folder(open, 'Open', 70002));
      await ask(`L.${name}.rename-chats`, 'the second one renamed to Chats', who, locale, 'UpdateManyNavigationMenuItems', { inputs: [{ id: open, update: { name: 'Chats' } }] });
      await ask(`L.${name}.rename-automations`, 'the first one renamed to Automations, a word that differs in German', who, locale, 'UpdateManyNavigationMenuItems', { inputs: [{ id: home, update: { name: 'Automations' } }] });
      await ask(`L.${name}.delete`, 'both deleted', who, locale, 'DeleteManyNavigationMenuItems', { ids: [home, open] });
    };
    await series('key-de', 'key', 'de-DE', {});
    await series('admin-en', 'admin', 'en', {});
    await series('member-en', 'member', 'en', { userWorkspaceId: uw.member });
    if (german) await series(`${german}-profile-de`, german, 'en', { userWorkspaceId: uw[german] });
    for (const l of listeners) if (streams[at(l)].closed) problems.push(`the stream of ${at(l)} ended during the run`);
  },
};
const CONDITION = { type: 'COMPARISON', operator: 'EQUAL', left: { type: 'VARIABLE', path: 'device' }, right: { type: 'LITERAL', value: 'DESKTOP' } };

// ---- the run -----------------------------------------------------------------------------------------------------------------------------------
const snapshot = async (who) => { const out = {}; for (const r of START_UP_READS) out[r.slot] = (await meta(who, r.query, r.variables, r.name)).body; return out; };
const problems = [];
const main = async () => {
  L.setOutDir(path.join(OUT, 'cases'));
  try {
    for (const who of USERS) {
      sess[who] = await L.signIn(L.CALLERS[who].email);
      if (sess[who].error) throw new Error(`sign-in of ${who}: ${sess[who].error}`);
      uw[who] = must(await meta(who, '{ currentUser { currentUserWorkspace { id } } }', {}), 'currentUser').currentUserWorkspace.id;
    }
    const before = await snapshot('key');
    baseline = await readState(); state = baseline;
    // the world the items point at
    const objects = before[START_UP_READS.find((r) => r.name === 'ObjectMetadataItems').slot].data.objects.edges.map((e) => e.node);
    const views = before[MINIMAL.slot].data.minimalMetadata.views;
    const pages = must(await meta('key', '{ getPageLayouts { id type name } }', {}), 'getPageLayouts');
    const applications = must(await meta('key', '{ findManyApplications { id name universalIdentifier } }', {}), 'findManyApplications');
    const rows = [...baseline.rows.values()];
    world = {
      objects: objects.map(({ id, nameSingular, namePlural, isActive, isSystem, labelIdentifierFieldMetadataId, imageIdentifierFieldMetadataId, fieldsList }) => ({ id, nameSingular, namePlural, isActive, isSystem,
        label: fieldsList?.filter((f) => f.id === labelIdentifierFieldMetadataId).map((f) => `${f.name} ${f.type}`)[0] ?? null, image: fieldsList?.filter((f) => f.id === imageIdentifierFieldMetadataId).map((f) => `${f.name} ${f.type}`)[0] ?? null })),
      view: views.find((v) => v.key === 'INDEX' && v.objectMetadataId === objects.find((o) => o.nameSingular === 'person').id).id,
      standalonePage: pages.find((p) => p.type === 'STANDALONE_PAGE').id, otherPage: pages.find((p) => p.type !== 'STANDALONE_PAGE').id,
      homeTab: rows.find((r) => r.universalIdentifier === '20202020-b01b-4b1b-8b1b-c0aba11c001b').id, workspaceSection: rows.find((r) => r.universalIdentifier === '20202020-b00e-4b0e-8b0e-c0aba11c000e').id,
      builtInSection: rows.find((r) => r.builtInSectionKey === 'favorites').id, customApplication: rows.find((r) => r.type === 'OBJECT' && r.universalIdentifier === r.id).applicationId,
      records: {}, madeRecords: [], madeViews: [] };
    // the oldest: workflows of the reference go on making runs, which an import made earlier does not have
    for (const o of world.objects.filter((x) => x.isActive)) {
      const r = await data('key', `query { ${o.namePlural}(first: 3, orderBy: [{ createdAt: AscNullsFirst }]) { edges { node { id } } } }`, {});
      const ids = r.body?.data?.[o.namePlural]?.edges?.map((e) => e.node.id);
      if (ids) world.records[o.nameSingular] = ids;
    }
    if (!fs.existsSync(path.join(OUT, 'state/baseline.json')) || args.includes('--new-baseline')) {
      write('state/baseline.json', { run: RUN, rows, seen: baseline.seen });
      write('state/world.json', { userWorkspaces: uw, applications, views: views.map(({ id, universalIdentifier, isPrivate, objectMetadataId }) => ({ id, universalIdentifier, isPrivate, objectMetadataId })), pages: pages.map(({ id, type }) => ({ id, type })), ...world });
    } else {
      // the cases of every run are differences to the one baseline kept: the rows as they stand now go into each case
      baseline = { ...baseline, rows: new Map(JSON.parse(fs.readFileSync(path.join(OUT, 'state/baseline.json'), 'utf8')).rows.map((r) => [r.id, r])) };
    }
    for (const who of USERS) streams[who] = await openStream(TARGET, sess[who].token);
    console.log(`streams open after ${USERS.map((who) => `${who} ${streams[who].openedAfter}`).join(', ')} ms`);
    for (const [name, part] of Object.entries(parts)) if ((PARTS.includes('all') && !['standard', 'locale'].includes(name)) || PARTS.includes(name)) { const n = cases.length; await part(); console.log(`${name}: ${cases.length - n} cases, ${L.stats.requests} requests so far`); }
    for (const who of USERS) if (streams[who].closed) problems.push(`the stream of ${who} ended during the run`);
    await sweep();
    const after = await snapshot('key');
    const proof = {};
    for (const slot of Object.keys(before)) { const d = diffPaths(before[slot], after[slot], 200); if (d.n) proof[slot] = d.paths.map((p) => p.slice(0, 200)); }
    write(`${PARTS.includes('locale') ? 'locale' : 'state'}/${RUN}.proof.json`, { run: RUN, parts: PARTS, leftOfThisRun: [...state.rows.keys()].filter((id) => mine.has(id)), differences: proof });
  } catch (e) { problems.push(String(e.stack ?? e)); } finally {
    for (const s of Object.values(streams)) s.close?.();
    try { if (baseline) await sweep(); if (found) { await putBack('S.back.end'); write('state/standard-after.json', { run: RUN, rows: [...state.rows.values()].filter((x) => !x.userWorkspaceId), seen: state.seen }); } } catch (e) { problems.push(`clean-up: ${e.message}`); }
    if (turned) try { await turnBack(); } catch (e) { problems.push(`the profile of ${turned.who}: ${e.stack}`); }
    for (const [object, id] of world.madeRecords ?? []) { const n = object[0].toUpperCase() + object.slice(1); await data('admin', `mutation M($id: UUID!) { destroy${n}(id: $id) { id } }`, { id }); }
    for (const id of world.madeViews ?? []) await meta('admin', 'mutation M($id: String!) { destroyView(id: $id) }', { id });
    for (const [who, s] of Object.entries(sess)) if (s.token && !(await L.signOut(s))) problems.push(`sign-out of ${who}`);
  }
  write(PARTS.includes('locale') ? 'locale/summary.json' : `summary.${PARTS.join('-')}.json`, { run: RUN, reference: 'v2.74.0', cases, problems });
  console.log(JSON.stringify({ run: RUN, cases: cases.length, requests: L.stats.requests, retries: L.stats.retries, problems }, null, 1));
  process.exit(problems.length ? 1 : 0);
};
main();
