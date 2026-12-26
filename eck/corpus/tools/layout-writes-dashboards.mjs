// The second half of `layout-writes-observe.mjs` (WP-099): dashboards, the command menu, and the names a member who speaks German writes.
import { META, changesOf, field, kase, listen, load, nameId, object, quietly, readLayout, snapshot, startState, toInput, uuid } from './layout-writes-lib.mjs';
import { ask, as } from './live-lib.mjs';

const RECORDS = { route: '/graphql' };
const sleep = (ms) => new Promise((r) => { setTimeout(r, ms); });
const D = '{ id title position pageLayoutId createdAt updatedAt deletedAt createdBy { source name } }';
const CREATE = `mutation CreateOneDashboard($input: DashboardCreateInput!) { createDashboard(data: $input) ${D} }`;
const CREATE_MANY = `mutation CreateManyDashboards($data: [DashboardCreateInput!]!) { createDashboards(data: $data) ${D} }`;
const UPDATE = `mutation UpdateOneDashboard($idToUpdate: UUID!, $input: DashboardUpdateInput!) { updateDashboard(id: $idToUpdate, data: $input) ${D} }`;
const DELETE = 'mutation DeleteOneDashboard($idToDelete: UUID!) { deleteDashboard(id: $idToDelete) { id deletedAt } }';
const RESTORE = 'mutation RestoreOneDashboard($idToRestore: UUID!) { restoreDashboard(id: $idToRestore) { id deletedAt } }';
const DESTROY = 'mutation DestroyOneDashboard($idToDestroy: UUID!) { destroyDashboard(id: $idToDestroy) { id } }';
const ONE = `query OneDashboard($id: UUID!) { dashboard(filter: { id: { eq: $id } }) ${D} }`;
const FIND = 'FindOnePageLayout'; const SAVE = 'UpdatePageLayoutWithTabsAndWidgets';
const ITEM = '{ id label shortLabel icon position isPinned isActive engineComponentKey availabilityType availabilityObjectMetadataId hotKeys applicationId conditionalAvailabilityExpression navigationTargetObjectMetadataId pageLayoutId }';
const ONE_ITEM = `query OneItem($id: UUID!) { commandMenuItem(id: $id) ${ITEM} }`;
const CREATE_ITEM = `mutation CreateCommandMenuItem($input: CreateCommandMenuItemInput!) { createCommandMenuItem(input: $input) ${ITEM} }`;
const DELETE_ITEM = `mutation DeleteCommandMenuItem($id: UUID!) { deleteCommandMenuItem(id: $id) ${ITEM} }`;
const CREATE_MENU = 'mutation CreateManyNavigationMenuItems($inputs: [CreateNavigationMenuItemInput!]!) { createManyNavigationMenuItems(inputs: $inputs) { id name type targetRecordId pageLayoutId userWorkspaceId } }';
const DELETE_MENU = 'mutation DeleteManyNavigationMenuItems($ids: [UUID!]!) { deleteManyNavigationMenuItems(ids: $ids) { id } }';

/** What becomes of the rows after the answer: waits until they change (`seconds` at most) and for them to be at rest, and records it as a step of its own. */
const later = async (label, before, seconds = 60) => {
  const from = Date.now(); let last = JSON.stringify(changesOf(before, await snapshot())); let at = 0; let still = Date.now();
  while (Date.now() - from < seconds * 1000 && !(at && Date.now() - still > 6000)) {
    await sleep(1500); const now = JSON.stringify(changesOf(before, await snapshot())); if (now !== last) { at ||= Date.now() - from; still = Date.now(); last = now; }
  }
  return { step: label, waitedMs: Date.now() - from, ...(at ? { firstSeenAfterMs: at } : {}), sinceTheWrite: JSON.parse(last) ?? 'nothing changed' };
};

export const dashboardParts = (kit) => {
  const { PREFIX, grid, at, iframe, text, count, bar, tab, widget, tabOf, widgetOf, purge } = kit;
  const parts = {};
  const record = (query, variables, caller = 'admin') => quietly(query, variables, caller, RECORDS);
  const drop = async () => {
    const { dashboards } = await record(`query All { dashboards(first: 100, filter: { and: [{ title: { like: "${PREFIX}%" } }, { or: [{ deletedAt: { is: NULL } }, { deletedAt: { is: NOT_NULL } }] }] }) { edges { node { id } } } }`, {});
    for (const e of dashboards.edges) await record(DESTROY, { idToDestroy: e.node.id });
    return dashboards.edges.length;
  };
  /** The layouts of the dashboards go by a job; what a case left without a dashboard is destroyed by hand. */
  const clean = async (base) => {
    if (await drop()) await sleep(12000);
    const now = await snapshot(); const used = new Set([...now.values()].filter((x) => x.kind === 'dashboard').map((x) => x.row.pageLayoutId));
    // a refused create leaves its layout behind; the job may take one while we look
    for (const { kind, row } of now.values()) if (kind === 'pageLayout' && row.type === 'DASHBOARD' && !used.has(row.id) && (base ? !base.has(`pageLayout:${row.id}`) : row.name === 'Dashboard Layout')) await quietly('DestroyPageLayout', { id: row.id }).catch((e) => { if (!/not found|not find/.test(e.message)) throw e; });
    await purge();
  };
  const make = async (title, more = {}) => { const { createDashboard: d } = await record(CREATE, { input: { id: uuid(), title: `${PREFIX} ${title}`, ...more } }); nameId(d.id, `the dashboard "${title}"`); return d; };
  /** A dashboard with everything the editor can put on it, in two tabs. */
  const rich = async (title, { list = true } = {}) => {
    const d = await make(title); const l = await readLayout(d.pageLayoutId);
    const view = (await quietly('CreateView', { input: { id: uuid(), name: `${PREFIX} All Pets`, icon: 'IconTable', type: 'TABLE_WIDGET', objectMetadataId: object('pet') } })).createView; nameId(view.id, 'the view of the table');
    await quietly(SAVE, { id: l.id, input: toInput(l, (x) => {
      const t = x.tabs[0]; t.title = 'Figures'; t.icon = 'IconChartBar';
      t.widgets = [text(t.id, 'Text', grid(0, 0)), iframe(t.id, 'Frame', grid(0, 4)), count(t.id, 'Number', grid(0, 8)), bar(t.id, 'Bars', grid(4, 0, 6, 6)), widget(t.id, 'Table', 'RECORD_TABLE', grid(4, 6, 6, 6), { configurationType: 'RECORD_TABLE', viewId: view.id }, { objectMetadataId: object('pet') }),
        { ...iframe(t.id, 'Hidden by a condition', grid(10, 0)), conditionalAvailability: { type: 'VARIABLE', path: 'featureFlags.IS_AI_CHAT_INBOX_ENABLED' } }, iframe(t.id, 'Switched off', grid(10, 4))];
      if (list) x.tabs.push(tab('List', 1, (id) => [iframe(id, 'First of the list', at(0)), iframe(id, 'Second of the list', at(1))], { layoutMode: 'VERTICAL_LIST', icon: 'IconList' })); return x;
    }) });
    const now = await readLayout(l.id); if (list) await quietly('UpdatePageLayoutTab', { id: tabOf(now, 'List').id, input: { icon: 'IconList' } }); await quietly('UpdatePageLayoutWidget', { id: widgetOf(now, 'Switched off').id, input: { isActive: false } });
    return { d, l: await readLayout(l.id), view };
  };

  // ---- 6. dashboards ----------------------------------------------------------------------------------------------------------------------

  parts.dashboards = async () => {
    await clean(); const base = await snapshot(); await listen(); await startState(); let first;
    try {
      await kase('dashboards/create', 'The record and its layout: who makes which', async (c) => {
        first = (await c.write('as the page does: an id of the page, no title', 'admin', CREATE, { input: { id: uuid(), position: 'first' } }, RECORDS)).data.createDashboard;
        await c.read('the layout made with it', 'admin', FIND, { id: first.pageLayoutId });
        await c.write('its title edited', 'admin', UPDATE, { idToUpdate: first.id, input: { title: `${PREFIX} first` } }, RECORDS);
        const second = (await c.write('a second one, for the layout of the first', 'admin', CREATE, { input: { id: uuid(), title: `${PREFIX} shares`, pageLayoutId: first.pageLayoutId } }, RECORDS)).data?.createDashboard;
        await c.write('with a layout that does not exist', 'admin', CREATE, { input: { id: uuid(), title: `${PREFIX} nowhere`, pageLayoutId: uuid() } }, RECORDS);
        await c.write('two at once', 'admin', CREATE_MANY, { data: [{ title: `${PREFIX} one of two` }, { title: `${PREFIX} two of two` }] }, RECORDS);
        const same = await c.write('one with an id that is taken', 'admin', CREATE, { input: { id: first.id, title: `${PREFIX} taken` } }, RECORDS); if (same.errors) c.note('A refused create may leave the layout made for it: see the rows of the last step.');
        await c.write('the layout taken from a dashboard', 'admin', UPDATE, { idToUpdate: second.id, input: { pageLayoutId: null } }, RECORDS);
        await c.write('and then duplicated', 'admin', 'DuplicateDashboard', { id: second.id });
      });
    } finally { await clean(base); }
  };

  parts['dashboard-life'] = async () => {
    await clean(); const base = await snapshot(); await listen();
    try {
      await kase('dashboard-life/life', 'Deleted, restored, destroyed: what becomes of the layout', async (c) => {
        const { d, l } = await rich('to be deleted'); await c.fresh(); let before = await snapshot(); const extra = [];
        await c.write('deleted', 'admin', DELETE, { idToDelete: d.id }, RECORDS); extra.push(await later('some time after the delete', before, 15));
        await c.read('its layout', 'admin', FIND, { id: l.id }); await c.write('duplicated while deleted', 'admin', 'DuplicateDashboard', { id: d.id });
        await c.write('its layout saved while deleted', 'admin', SAVE, { id: l.id, input: toInput(l, (x) => { x.tabs[0].title = 'Figures, saved'; return x; }) });
        await c.write('restored', 'admin', RESTORE, { idToRestore: d.id }, RECORDS);
        await c.fresh(); before = await snapshot(); await c.write('destroyed', 'admin', DESTROY, { idToDestroy: d.id }, RECORDS); extra.push(await later('some time after the destroy', before, 60));
        await c.fresh(); await c.read('its layout then', 'admin', FIND, { id: l.id }); c.say('later', extra);
      });
      await kase('dashboard-life/shared', 'Two dashboards with one layout, one of them destroyed, then the other', async (c) => {
        const a = await make('shares a'); const b = await make('shares b', { pageLayoutId: a.pageLayoutId }); await c.fresh(); let before = await snapshot(); const extra = [];
        await c.write('the first destroyed', 'admin', DESTROY, { idToDestroy: a.id }, RECORDS); extra.push(await later('some time after it', before, 25)); await c.fresh(); before = await snapshot();
        await c.write('the second destroyed', 'admin', DESTROY, { idToDestroy: b.id }, RECORDS); extra.push(await later('some time after it', before, 60)); c.say('later', extra);
      });
      await kase('dashboard-life/layout-first', 'The layout destroyed: what becomes of the records', async (c) => {
        const a = await make('layout goes'); await make('shares it', { pageLayoutId: a.pageLayoutId }); await c.fresh(); const before = await snapshot();
        await c.write('the layout destroyed', 'admin', 'DestroyPageLayout', { id: a.pageLayoutId }); c.say('later', [await later('some time after it', before, 25)]);
        await c.read('the record', 'admin', ONE, { id: a.id }, RECORDS);
      });
      await kase('dashboard-life/links', 'A favorite and an item of the menu on a dashboard; the dashboard deleted, restored, destroyed', async (c) => {
        const d = await make('linked'); const me = (await ask(await as('admin'), '{ currentUser { currentUserWorkspace { id } } }', {}, META)).currentUser.currentUserWorkspace.id; await c.fresh();
        const item = (more) => ({ id: uuid(), type: 'RECORD', targetRecordId: d.id, targetObjectMetadataId: object('dashboard'), position: 90000, ...more });
        const r = await c.write('a favorite and an item of the workspace', 'admin', CREATE_MENU, { inputs: [item({ userWorkspaceId: me }), item({})] }); const ids = r.data?.createManyNavigationMenuItems.map((x) => x.id) ?? [];
        const page = await c.write('an item that points at its layout', 'admin', CREATE_MENU, { inputs: [{ id: uuid(), type: 'PAGE_LAYOUT', name: `${PREFIX} page`, pageLayoutId: d.pageLayoutId, position: 90001 }] }); ids.push(...(page.data?.createManyNavigationMenuItems.map((x) => x.id) ?? []));
        await c.fresh(); let before = await snapshot(); const extra = [];
        await c.write('the dashboard deleted', 'admin', DELETE, { idToDelete: d.id }, RECORDS); extra.push(await later('some time after the delete', before, 40)); await c.fresh(); before = await snapshot();
        await c.write('restored', 'admin', RESTORE, { idToRestore: d.id }, RECORDS); extra.push(await later('some time after the restore', before, 15)); await c.fresh(); before = await snapshot();
        await c.write('destroyed', 'admin', DESTROY, { idToDestroy: d.id }, RECORDS); extra.push(await later('some time after the destroy', before, 60)); c.say('later', extra); await c.fresh();
        const left = [...(await snapshot()).values()].filter((x) => x.kind === 'navigationMenuItem' && ids.includes(x.row.id)).map((x) => x.row.id); if (left.length) await quietly(DELETE_MENU, { ids: left });
      });
    } finally { await clean(base); }
  };

  parts.duplicate = async () => {
    await clean(); const base = await snapshot(); await listen();
    try {
      await kase('duplicate/own', 'A dashboard with every kind of widget, duplicated; the copy duplicated; the table of the copy changed', async (c) => {
        const { d, l, view } = await rich('everything', { list: false }); await c.fresh();
        const copy = (await c.write('the dashboard', 'admin', 'DuplicateDashboard', { id: d.id })).data?.duplicateDashboard; await c.read('the original', 'admin', FIND, { id: l.id }); if (!copy) return; nameId(copy.id, 'the copy');
        const { data } = await c.read('the copy', 'admin', FIND, { id: copy.pageLayoutId }); await c.write('the copy of the copy', 'admin', 'DuplicateDashboard', { id: copy.id });
        const table = data.getPageLayout.tabs.flatMap((t) => t.widgets).find((w) => w.type === 'RECORD_TABLE');
        c.say('tableOfTheCopy', { viewId: table?.configuration.viewId, theSameAsTheOriginal: table?.configuration.viewId === view.id });
        if (table) await c.write('a column for the table of the copy', 'admin', 'UpsertViewWidget', { input: { widgetId: table.id, viewFields: [{ fieldMetadataId: field('pet.name'), isVisible: true, position: 0, size: 150 }] } });
        await c.write('the table left out of the copy, its view destroyed first, as the editor does', 'admin', 'DestroyView', { id: table?.configuration.viewId }); await c.read('the original then', 'admin', FIND, { id: l.id });
        await c.write('one that does not exist', 'admin', 'DuplicateDashboard', { id: uuid() });
      });
      await kase('duplicate/list', 'A dashboard with a tab that is a list, duplicated', async (c) => { const { d } = await rich('with a list'); await c.fresh(); await c.write('the dashboard', 'admin', 'DuplicateDashboard', { id: d.id }); });
      await kase('duplicate/standard', 'A dashboard of the application whose tab was renamed, duplicated', async (c) => {
        const { dashboards } = await record('query T { dashboards(first: 50) { edges { node { id title pageLayoutId } } } }', {}); const list = dashboards.edges.map((e) => e.node); let of;
        for (const x of list) { const l = await readLayout(x.pageLayoutId); if (!l.name.startsWith(PREFIX) && base.get(`pageLayout:${l.id}`)?.row.applicationId !== kit.customApplication) { of = { x, l }; break; } } if (!of) { c.note('No dashboard of an application here.'); return; }
        const t = of.l.tabs[0]; await quietly('UpdatePageLayoutTab', { id: t.id, input: { title: 'Renamed here' } }); await quietly('UpdatePageLayoutWidget', { id: t.widgets[0].id, input: { title: 'Widget renamed here' } }); await c.fresh();
        const copy = (await c.write('the dashboard', 'admin', 'DuplicateDashboard', { id: of.x.id })).data?.duplicateDashboard; await c.read('the original', 'admin', FIND, { id: of.l.id }); if (copy) await c.read('the copy', 'admin', FIND, { id: copy.pageLayoutId });
        await quietly('UpdatePageLayoutTab', { id: t.id, input: { title: t.title } }); await quietly('UpdatePageLayoutWidget', { id: t.widgets[0].id, input: { title: t.widgets[0].title } }); if (copy) await record(DESTROY, { idToDestroy: copy.id });
      });
      await kase('duplicate/rest', 'The same through REST', async (c) => {
        const d = await make('by REST'); await c.fresh(); const post = (id) => ({ method: 'POST', route: `/rest/dashboards/${id}/duplicate` });
        await c.write('the dashboard', 'admin', '', {}, post(d.id)); await c.write('one that does not exist', 'admin', '', {}, post(uuid())); await c.write('by a Guest', 'guest', '', {}, post(d.id));
      });
      await kase('duplicate/callers', 'A dashboard made and duplicated by others', async (c) => {
        const d = await make('asked by others'); await c.fresh();
        for (const caller of ['member', 'guest', 'demo', 'impersonate', 'key', null]) { const by = caller ?? 'nobody'; await c.write(`${by}: a dashboard made`, caller, CREATE, { input: { id: uuid(), title: `${PREFIX} by ${by}` } }, RECORDS); await c.write(`${by}: a dashboard duplicated`, caller, 'DuplicateDashboard', { id: d.id }); }
      });
    } finally { await clean(base); }
  };

  // ---- 7. the command menu ------------------------------------------------------------------------------------------------------------------

  const items = async () => (await quietly('FindManyCommandMenuItems', {})).commandMenuItems;
  const itemRows = async (ids) => { const s = await snapshot(); return Object.fromEntries(ids.map((id) => [id, s.get(`commandMenuItem:${id}`)?.row ?? 'gone'])); };
  parts.commands = async () => {
    const all = await items(); const standard = (key) => all.find((i) => i.engineComponentKey === key); await listen(); await startState();
    const pinned = standard('DUPLICATE_DASHBOARD'); const other = standard('EXPORT_RECORDS') ?? all.find((i) => !i.isPinned && i.id !== pinned.id && i.shortLabel); const touched = [pinned, other];
    try {
      await kase('commands/edit', 'An item of the application pinned, moved, its label hidden, and back, as the edit mode sends it', async (c) => {
        const send = (label, i, change) => c.write(label, 'admin', 'UpdateCommandMenuItem', { input: { id: i.id, isPinned: i.isPinned, position: i.position, shortLabel: i.shortLabel, ...change } });
        await send('pinned', pinned, { isPinned: true }); await send('pinned again', pinned, { isPinned: true }); await send('moved between two', pinned, { isPinned: true, position: 1.5 }); await send('its label hidden', pinned, { isPinned: true, position: 1.5, shortLabel: null });
        await c.read('what the page reads', 'admin', ONE_ITEM, { id: pinned.id }); await send('all as it was', pinned, {});
        await c.write('an empty update', 'admin', 'UpdateCommandMenuItem', { input: { id: pinned.id } }); await c.write('an empty short label', 'admin', 'UpdateCommandMenuItem', { input: { id: pinned.id, shortLabel: '' } }); await c.read('then', 'admin', ONE_ITEM, { id: pinned.id });
        await c.write('label, icon, keys', 'admin', 'UpdateCommandMenuItem', { input: { id: other.id, label: 'Take them out', icon: 'IconStar', hotKeys: ['X', 'Y'] } });
        await c.write('for one object', 'admin', 'UpdateCommandMenuItem', { input: { id: other.id, availabilityType: 'RECORD_SELECTION', availabilityObjectMetadataId: object('pet') } });
        await c.write('for an object that does not exist', 'admin', 'UpdateCommandMenuItem', { input: { id: other.id, availabilityObjectMetadataId: uuid() } }); await c.write('for a page of the frontend instead', 'admin', 'UpdateCommandMenuItem', { input: { id: other.id, availabilityNativePageKey: 'workflow' } });
        await c.write('another component', 'admin', 'UpdateCommandMenuItem', { input: { id: other.id, engineComponentKey: 'DUPLICATE_DASHBOARD' } }); await c.write('an empty label', 'admin', 'UpdateCommandMenuItem', { input: { id: other.id, label: '' } });
        await c.write('the component as it was', 'admin', 'UpdateCommandMenuItem', { input: { id: other.id, engineComponentKey: other.engineComponentKey } }); await c.read('then', 'admin', ONE_ITEM, { id: other.id });
      });
      await kase('commands/reset', 'The resets, and an item of the application deleted', async (c) => {
        await c.write('the item with everything changed', 'admin', 'ResetCommandMenuItem', { id: other.id }); await c.write('again', 'admin', 'ResetCommandMenuItem', { id: other.id }); await c.write('the other', 'admin', 'ResetCommandMenuItem', { id: pinned.id });
        await c.write('an item of the application deleted', 'admin', DELETE_ITEM, { id: pinned.id }); await c.read('is it still listed', 'admin', 'query L { commandMenuItems { id isActive } }', {}); await c.write('deleted again', 'admin', DELETE_ITEM, { id: pinned.id }); await c.write('changed while deleted', 'admin', 'UpdateCommandMenuItem', { input: { id: pinned.id, isPinned: true } });
        await c.write('and reset', 'admin', 'ResetCommandMenuItem', { id: pinned.id });
      });
      await kase('commands/own', 'Items of the workspace', async (c) => {
        const made = async (label, input) => { const r = await c.write(label, 'admin', CREATE_ITEM, { input }); const i = r.data?.createCommandMenuItem; if (i) nameId(i.id, `the item "${label}"`); return i; };
        const a = await made('the smallest', { engineComponentKey: 'EXPORT_RECORDS', label: `${PREFIX} smallest` });
        const b = await made('for one object, with a condition', { engineComponentKey: 'EXPORT_RECORDS', label: `${PREFIX} pets`, shortLabel: 'Pets', icon: 'IconPaw', isPinned: true, position: 3.5, availabilityType: 'RECORD_SELECTION', availabilityObjectMetadataId: object('pet'), conditionalAvailabilityExpression: 'numberOfSelectedRecords >= 2', hotKeys: ['P'] });
        await made('a condition that cannot be read', { engineComponentKey: 'EXPORT_RECORDS', label: `${PREFIX} broken`, conditionalAvailabilityExpression: 'numberOfSelectedRecords >=' }); await made('a condition with an unknown name', { engineComponentKey: 'EXPORT_RECORDS', label: `${PREFIX} unknown`, conditionalAvailabilityExpression: 'nothing == 1' });
        const n = await made('to an object', { engineComponentKey: 'NAVIGATION', label: `${PREFIX} to pets`, navigationTargetObjectMetadataId: object('pet') }); const p = await made('to a path', { engineComponentKey: 'NAVIGATION', label: `${PREFIX} to a path`, payload: { path: '/settings/profile' } });
        const x = await made('to nowhere', { engineComponentKey: 'NAVIGATION', label: `${PREFIX} nowhere` }); await made('a component of the frontend without one', { engineComponentKey: 'FRONT_COMPONENT_RENDERER', label: `${PREFIX} no component` }); await made('without a label', { engineComponentKey: 'EXPORT_RECORDS', label: '' }); await made('for an unknown object', { engineComponentKey: 'EXPORT_RECORDS', label: `${PREFIX} o`, availabilityObjectMetadataId: uuid() });
        await c.write('one changed', 'admin', 'UpdateCommandMenuItem', { input: { id: b.id, isPinned: false, position: 7, shortLabel: 'All pets' } }); await c.write('the same again', 'admin', 'UpdateCommandMenuItem', { input: { id: b.id, isPinned: false, position: 7, shortLabel: 'All pets' } });
        await c.write('one reset', 'admin', 'ResetCommandMenuItem', { id: b.id }); await c.read('one of them', 'member', ONE_ITEM, { id: b.id });
        await c.write('one deleted', 'admin', DELETE_ITEM, { id: a.id }); await c.write('deleted again', 'admin', DELETE_ITEM, { id: a.id }); for (const i of [b, n, p, x]) if (i) await quietly(DELETE_ITEM, { id: i.id });
      });
    } finally {
      for (const i of touched) await quietly('ResetCommandMenuItem', { id: i.id }); for (const i of (await items()).filter((x) => x.label?.startsWith(PREFIX))) await quietly(DELETE_ITEM, { id: i.id });
    }
  };

  // the indexes of a new object are made by a job, and until then the data model takes no change; under load that took eight minutes
  const settled = async (act) => { for (let i = 0; ; i++) { try { return await act(); } catch (e) { if (i === 100 || !/deferred schema operation/.test(e.message)) throw e; await sleep(8000); } } };
  /** An object made for it: its item in the menu and one of ours on it, while it is switched off, on, and gone. */
  parts['commands-object'] = async () => {
    const NAME = 'eckLwThing'; const gone = async () => { const o = (await quietly('query O { objects(paging: { first: 300 }) { edges { node { id nameSingular } } } }', {})).objects.edges.map((e) => e.node).find((x) => x.nameSingular === NAME); if (o) await settled(() => quietly('DeleteOneObjectMetadataItem', { idToDelete: o.id })); };
    await gone(); await listen(); await startState();
    try {
      await kase('commands-object/life', 'An object, the items that name it, and the object switched off, on and deleted', async (c) => {
        const o = (await quietly('CreateOneObjectMetadataItem', { input: { object: { nameSingular: NAME, namePlural: `${NAME}s`, labelSingular: 'eck lw thing', labelPlural: 'eck lw things', icon: 'IconListNumbers', color: 'gray', isLabelSyncedWithName: false } } })).createOneObject; await load();
        await settled(() => quietly('UpdateOneObjectMetadataItem', { idToUpdate: o.id, updatePayload: { description: 'ready' } }));
        await c.fresh();
        const own = (await c.write('an item for its records', 'admin', CREATE_ITEM, { input: { engineComponentKey: 'EXPORT_RECORDS', label: `${PREFIX} things`, availabilityType: 'RECORD_SELECTION', availabilityObjectMetadataId: o.id } })).data.createCommandMenuItem;
        const ids = [...(await snapshot()).values()].filter((x) => x.kind === 'commandMenuItem' && (x.row.navigationTargetObjectMetadataId === o.id || x.row.id === own.id)).map((x) => x.row.id); c.say('itemsBefore', await itemRows(ids));
        await c.write('the object switched off', 'admin', 'UpdateOneObjectMetadataItem', { idToUpdate: o.id, updatePayload: { isActive: false } }); await c.read('its items', 'admin', 'query L { commandMenuItems { id label isActive availabilityObjectMetadataId navigationTargetObjectMetadataId } }', {}); c.say('itemsWhileOff', await itemRows(ids));
        await c.write('switched on', 'admin', 'UpdateOneObjectMetadataItem', { idToUpdate: o.id, updatePayload: { isActive: true } }); c.say('itemsOnAgain', await itemRows(ids));
        await c.write('deleted', 'admin', 'DeleteOneObjectMetadataItem', { idToDelete: o.id }); c.say('itemsAfterIt', await itemRows(ids));
      });
    } finally { await gone(); await load(); }
  };

  // ---- 10. names by language ------------------------------------------------------------------------------------------------------------------

  parts.language = async () => {
    const start = await kit.standard('person'); await purge([start.id]); const base = await snapshot(); const de = { headers: { 'x-locale': 'de-DE' } }; const member = async () => (await ask(await as('admin'), '{ currentWorkspaceMember: currentUser { workspaceMember { id locale } currentUserWorkspace { locale } } }', {}, META)).currentWorkspaceMember;
    const setLocale = async (locale) => quietly('mutation UpdateWorkspaceMemberSettings($input: UpdateWorkspaceMemberSettingsInput!) { updateWorkspaceMemberSettings(input: $input) }', { input: { workspaceMemberId: (await member()).workspaceMember.id, update: { locale } } });
    const was = (await member()).currentUserWorkspace.locale; const item = (await items()).find((i) => i.engineComponentKey === 'DUPLICATE_DASHBOARD');
    const show = async (c, label) => { for (const [who, caller, more] of [['the writer', 'admin'], ['a key in English', 'key'], ['a key in German', 'key', de]]) await c.read(`${label}: ${who}`, caller, 'query Names($id: String!, $item: UUID!) { getPageLayout(id: $id) { name tabs { title widgets { title } } } commandMenuItem(id: $item) { label shortLabel } }', { id: start.id, item: item.id }, more); };
    try {
      await setLocale('de-DE'); await sleep(1500); await listen(); await startState();
      await kase('language/german', 'The administrator speaks German: the page saved as it is read, tabs and widgets named, an item pinned', async (c) => {
        await show(c, 'before'); c.say('profile', await member());
        let l = await readLayout(start.id); const save = async (label, change) => { await c.write(label, 'admin', SAVE, { id: l.id, input: toInput(l, change) }); l = await readLayout(l.id); };
        await save('the page saved as read', (x) => x); await show(c, 'then');
        await save('a tab named in German, a tab of ours with a widget', (x) => { x.tabs[0].title = 'Startseite der Person'; x.tabs.push(tab('Unsere', 90, (id) => [iframe(id, 'Dateien', at(0))], { layoutMode: 'VERTICAL_LIST' }), tab('Notes', 91, (id) => [iframe(id, 'Files', at(0))], { layoutMode: 'VERTICAL_LIST' })); return x; }); await show(c, 'then');
        const g = (await quietly('FindManyCommandMenuItems', {})).commandMenuItems.find((i) => i.id === item.id); await c.write('an item pinned', 'admin', 'UpdateCommandMenuItem', { input: { id: g.id, isPinned: true, position: g.position, shortLabel: g.shortLabel } }); await show(c, 'then');
        const made = (await c.write('a dashboard made', 'admin', CREATE, { input: { id: uuid(), title: `${PREFIX} deutsch` } }, RECORDS)).data.createDashboard; await c.read('its layout, in German', 'admin', FIND, { id: made.pageLayoutId }); await c.read('its layout, in English', 'key', FIND, { id: made.pageLayoutId }); await c.write('and duplicated', 'admin', 'DuplicateDashboard', { id: made.id });
        await c.write('the reset', 'admin', 'ResetPageLayoutToDefault', { id: l.id }); await c.write('the item reset', 'admin', 'ResetCommandMenuItem', { id: item.id }); await c.write('a refusal', 'admin', SAVE, { id: l.id, input: { ...toInput(l), name: '' } });
        await c.write('a refusal of the validation', 'admin', SAVE, { id: l.id, input: toInput(l, (x) => { x.tabs[0].widgets[0].position = { layoutMode: 'VERTICAL_LIST', index: -1 }; return x; }) }); await c.write('an unknown item', 'admin', 'ResetCommandMenuItem', { id: uuid() });
      });
    } finally { await setLocale(was); await quietly('ResetCommandMenuItem', { id: item.id }); await clean(base); await kit.putBack(start, base); await purge(); }
  };

  return parts;
};
