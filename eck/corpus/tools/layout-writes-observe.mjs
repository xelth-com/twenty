// What stock Twenty does when page layouts, tabs and widgets are written (WP-099), observed on the clone on 3740.
//
//   bash eck/corpus/round/layout-writes.sh <part,part|all> <out name>     on the server, through `wt.sh runfree`
//   node layout-writes-observe.mjs --compare <dir> <dir>                   two runs, without ids and times
//
// Every part stands alone: it removes what an earlier run left (all of it is named `eck-lw ...`), makes what it needs, puts the layouts of the seed back
// and writes what is left different to `<part>/left.json`. Finished parts are marked in `<out>/.done` and skipped by `all`; naming a part runs it again.
import fs from 'node:fs';
import path from 'node:path';
import { Slow, as, ask, closeSessions, gql, registerSecret, setKey, writeJson } from './live-lib.mjs';
import {
  META, DOCS, PEOPLE_DOCS, uuid, setOut, setPart, setRows, nameId, load, object, field, options, listen, deaf, startState, snapshot, changesOf, kase, quietly, leftover, toInput, readLayout, writeMadeDocuments,
} from './layout-writes-lib.mjs';
import { dashboardParts } from './layout-writes-dashboards.mjs';

const PREFIX = 'eck-lw';
const args = process.argv.slice(2);
const flag = (n, d) => { const i = args.indexOf(`--${n}`); return i < 0 ? d : args[i + 1]; };
const PARTS = {};

// ---- fixtures ----------------------------------------------------------------------------------------------------------------------------

const grid = (row, column, rowSpan = 4, columnSpan = 4) => ({ layoutMode: 'GRID', row, column, rowSpan, columnSpan });
const at = (index, heightBehavior) => ({ layoutMode: 'VERTICAL_LIST', index, ...(heightBehavior ? { heightBehavior } : {}) });
const widget = (pageLayoutTabId, title, type, position, configuration, more = {}) => ({ id: uuid(), pageLayoutTabId, title, type, objectMetadataId: null, position, configuration, conditionalAvailability: null, ...more });
const iframe = (tab, title, position, url = 'https://example.com/a') => widget(tab, title, 'IFRAME', position, { configurationType: 'IFRAME', url });
const text = (tab, title, position, markdown = 'Some *text*') => widget(tab, title, 'STANDALONE_RICH_TEXT', position, { configurationType: 'STANDALONE_RICH_TEXT', body: { blocknote: null, markdown, tiptap: null } });
const count = (tab, title, position, more = {}) => widget(tab, title, 'GRAPH', position, { configurationType: 'AGGREGATE_CHART', aggregateFieldMetadataId: field('pet.id'), aggregateOperation: 'COUNT', displayDataLabel: false, timezone: 'UTC', firstDayOfTheWeek: 0, ...more }, { objectMetadataId: object('pet') });
const bar = (tab, title, position, more = {}) => widget(tab, title, 'GRAPH', position, { configurationType: 'BAR_CHART', aggregateFieldMetadataId: field('pet.id'), aggregateOperation: 'COUNT', primaryAxisGroupByFieldMetadataId: field('pet.species'), primaryAxisOrderBy: 'FIELD_ASC', layout: 'VERTICAL', displayDataLabel: false, axisNameDisplay: 'NONE', timezone: 'UTC', firstDayOfTheWeek: 0, ...more }, { objectMetadataId: object('pet') });
const tab = (title, position, widgets = () => [], more = {}) => { const id = uuid(); return { id, title, position, icon: null, layoutMode: 'GRID', conditionalAvailability: null, ...more, widgets: widgets(id) }; };
/** A layout of the workspace's own: made with `createPageLayout`, filled with one "Save", as the frontend's dashboards are. Answers what the page reads. */
const makeLayout = async (name, tabs, { type = 'DASHBOARD', objectMetadataId = null } = {}) => {
  const { createPageLayout: l } = await quietly('CreatePageLayout', { input: { name: `${PREFIX} ${name}`, type, objectMetadataId } });
  if (tabs) await quietly('UpdatePageLayoutWithTabsAndWidgets', { id: l.id, input: { name: `${PREFIX} ${name}`, type, objectMetadataId, tabs } });
  return readLayout(l.id);
};
const twoTabs = (name, more) => makeLayout(name, [
  tab('First', 0, (t) => [text(t, 'Text', grid(0, 0)), iframe(t, 'Frame', grid(0, 4)), count(t, 'Number', grid(0, 8))]),
  tab('Second', 1, (t) => [bar(t, 'Bars', grid(0, 0, 6, 6))]),
], more);
const tabOf = (l, title) => l.tabs.find((t) => t.title === title) ?? (() => { throw new Error(`no tab ${title}: ${l.tabs.map((t) => t.title)}`); })();
const widgetOf = (l, title) => l.tabs.flatMap((t) => t.widgets).find((w) => w.title === title) ?? (() => { throw new Error(`no widget ${title}`); })();
const saveDoc = 'UpdatePageLayoutWithTabsAndWidgets';
const layoutsOf = async (objectName, type = 'RECORD_PAGE') => (await quietly('query L($o: String, $t: PageLayoutType) { getPageLayouts(objectMetadataId: $o, pageLayoutType: $t) { id name } }', { o: object(objectName), t: type })).getPageLayouts;
const standard = async (objectName, type) => readLayout((await layoutsOf(objectName, type)).find((l) => !l.name.startsWith(PREFIX)).id);
const FIND = 'FindOnePageLayout';
const TABS = 'query Tabs($id: String!) { getPageLayoutTabs(pageLayoutId: $id) { id title position isActive isOverridden widgets { id title isActive } } }';
const WIDGETS = 'query Widgets($id: String!) { getPageLayoutWidgets(pageLayoutTabId: $id) { id title pageLayoutTabId isActive isOverridden } }';

/** Everything named after this tool is destroyed; the layouts of `reset` go back to their application's defaults. */
const purge = async (reset = []) => {
  const { getPageLayouts } = await quietly('query All { getPageLayouts { id name } }', {});
  for (const l of getPageLayouts.filter((x) => x.name.trim().startsWith(PREFIX))) await quietly('DestroyPageLayout', { id: l.id });
  const { getViews } = await quietly('query V { getViews(viewTypes: [TABLE, KANBAN, CALENDAR, FIELDS_WIDGET, TABLE_WIDGET, KANBAN_WIDGET, LIST_WIDGET, CALENDAR_WIDGET]) { id name } }', {});
  for (const v of getViews.filter((x) => x.name.startsWith(PREFIX))) await quietly('mutation D($id: String!) { destroyView(id: $id) }', { id: v.id });
  for (const id of reset) await quietly('ResetPageLayoutToDefault', { id });
};
/** After a reset: writes back what a reset leaves, the name of the layout and the settings of its widgets, as they stood in the database before. */
const putBack = async (layout, base) => {
  await quietly('ResetPageLayoutToDefault', { id: layout.id });
  if ((await readLayout(layout.id)).name !== layout.name) await quietly('UpdatePageLayout', { id: layout.id, input: { name: layout.name } });
  const rows = await snapshot(); const kept = (id) => base.get(`pageLayoutWidget:${id}`)?.row.configuration;
  const changed = layout.tabs.flatMap((t) => t.widgets).filter((w) => JSON.stringify(rows.get(`pageLayoutWidget:${w.id}`)?.row.configuration) !== JSON.stringify(kept(w.id)));
  if (changed.length) await quietly(saveDoc, { id: layout.id, input: toInput(await readLayout(layout.id), (x) => { for (const w of x.tabs.flatMap((t) => t.widgets)) w.configuration = kept(w.id) ?? w.configuration; return x; }) });
};

/** Not a part of `all`: takes the marks of a save (`__typename`, null) out of the settings of the seed's widgets, which an earlier run left there. */
PARTS.mend = async () => {
  const rows = await snapshot(); const marked = [...rows.values()].filter(({ kind, row }) => kind === 'pageLayoutWidget' && row.configuration?.__typename); const tabs = new Map([...rows.values()].filter((x) => x.kind === 'pageLayoutTab').map(({ row }) => [row.id, row.pageLayoutId]));
  for (const id of new Set(marked.map(({ row }) => tabs.get(row.pageLayoutTabId)))) { const l = await readLayout(id); await putBack(l, new Map([...rows].map(([k, { kind, row }]) => [k, { kind, row: kind === 'pageLayoutWidget' ? { ...row, configuration: Object.fromEntries(Object.entries(row.configuration).filter(([n, v]) => n !== '__typename' && v !== null)) } : row }]))); console.log(`  mended ${l.name}`); }
};

// ---- 1. the plain mutations, which the frontend does not send -------------------------------------------------------------------------------

/** createPageLayout, createPageLayoutTab, createPageLayoutWidget and their updates and destroys, on layouts of the workspace's own. */
PARTS.plain = async () => {
  await listen(); await startState();
  let l; let r; let t1; let t2; let w1;
  await kase('plain/layout', 'createPageLayout: what the server fills in; then the name, the type and the object changed one by one', async (c) => {
    l = (await c.write('only a name', 'admin', 'CreatePageLayout', { input: { name: `  ${PREFIX} smallest ` } })).data.createPageLayout;
    await c.write('a dashboard', 'admin', 'CreatePageLayout', { input: { name: `${PREFIX} dashboard`, type: 'DASHBOARD' } });
    r = (await c.write('a second record page of an object that has one', 'admin', 'CreatePageLayout', { input: { name: `${PREFIX} pets`, type: 'RECORD_PAGE', objectMetadataId: object('pet') } })).data.createPageLayout;
    await c.write('the name', 'admin', 'UpdatePageLayout', { id: l.id, input: { name: ` ${PREFIX} renamed ` } });
    await c.write('the same name again', 'admin', 'UpdatePageLayout', { id: l.id, input: { name: `${PREFIX} renamed` } });
    await c.write('the type', 'admin', 'UpdatePageLayout', { id: l.id, input: { type: 'DASHBOARD' } });
    await c.write('an object', 'admin', 'UpdatePageLayout', { id: l.id, input: { objectMetadataId: object('pet') } });
    await c.write('nothing', 'admin', 'UpdatePageLayout', { id: l.id, input: {} });
  });
  await kase('plain/tab', 'createPageLayoutTab and updatePageLayoutTab on a layout of the workspace', async (c) => {
    t1 = (await c.write('only a title', 'admin', 'CreatePageLayoutTab', { input: { title: ' One ', pageLayoutId: l.id } })).data.createPageLayoutTab;
    t2 = (await c.write('a second one, with no position either', 'admin', 'CreatePageLayoutTab', { input: { title: 'Two', pageLayoutId: l.id } })).data.createPageLayoutTab;
    await c.write('at a position between two', 'admin', 'CreatePageLayoutTab', { input: { title: 'Between', position: 0.5, pageLayoutId: l.id, layoutMode: 'GRID', conditionalAvailability: null } });
    await c.write('title, icon and position', 'admin', 'UpdatePageLayoutTab', { id: t1.id, input: { title: 'One, renamed', icon: 'IconHome', position: 3 } });
    await c.write('the same again', 'admin', 'UpdatePageLayoutTab', { id: t1.id, input: { title: 'One, renamed', icon: 'IconHome', position: 3 } });
    await c.write('the layout mode', 'admin', 'UpdatePageLayoutTab', { id: t2.id, input: { layoutMode: 'VERTICAL_LIST' } });
    await c.read('read back', 'admin', FIND, { id: l.id });
  });
  await kase('plain/widget', 'createPageLayoutWidget and updatePageLayoutWidget in a grid', async (c) => {
    const frame = iframe(t1.id, 'Frame', grid(0, 0)); delete frame.id;
    w1 = (await c.write('a frame', 'admin', 'CreatePageLayoutWidget', { input: frame })).data.createPageLayoutWidget;
    const words = text(t1.id, 'Text', grid(4, 0)); delete words.id;
    const w2 = (await c.write('a rich text given as markdown', 'admin', 'CreatePageLayoutWidget', { input: words })).data?.createPageLayoutWidget;
    if (w2) await c.write('the text given as the editor writes it', 'admin', 'UpdateWholePageLayoutWidget', { id: w2.id, input: { configuration: { configurationType: 'STANDALONE_RICH_TEXT', body: { blocknote: JSON.stringify([{ type: 'paragraph', content: [{ type: 'text', text: 'From blocknote', styles: {} }] }]), markdown: null, tiptap: null } } } });
    const noPlace = iframe(t1.id, 'No position', grid(0, 0)); delete noPlace.id; delete noPlace.position;
    await c.write('without a position', 'admin', 'CreatePageLayoutWidget', { input: noPlace });
    const over = iframe(t1.id, 'Over the first', grid(0, 0)); delete over.id;
    await c.write('on the place of the first', 'admin', 'CreatePageLayoutWidget', { input: over });
    const number = count(t1.id, 'Number', grid(0, 4)); delete number.id;
    await c.write('a number', 'admin', 'CreatePageLayoutWidget', { input: number });
    const bars = bar(t1.id, 'Bars', grid(0, 8)); delete bars.id;
    await c.write('a bar chart', 'admin', 'CreatePageLayoutWidget', { input: bars });
    await c.write('the title', 'admin', 'UpdateWholePageLayoutWidget', { id: w1.id, input: { title: 'Frame, renamed' } });
    await c.write('the position', 'admin', 'UpdateWholePageLayoutWidget', { id: w1.id, input: { position: grid(10, 2, 3, 5) } });
    await c.write('the address', 'admin', 'UpdateWholePageLayoutWidget', { id: w1.id, input: { configuration: { configurationType: 'IFRAME', url: 'https://example.com/b' } } });
    await c.write('switched off', 'admin', 'UpdateWholePageLayoutWidget', { id: w1.id, input: { isActive: false } });
    await c.read('what the page reads', 'admin', FIND, { id: l.id });
    await c.write('switched on', 'admin', 'UpdateWholePageLayoutWidget', { id: w1.id, input: { isActive: true } });
    await c.write('into another tab', 'admin', 'UpdateWholePageLayoutWidget', { id: w1.id, input: { pageLayoutTabId: t2.id, position: at(0) } });
  });
  await kase('plain/list', 'createPageLayoutWidget in a tab that is a vertical list, in front of what is there', async (c) => {
    const t = (await c.write('the tab', 'admin', 'CreatePageLayoutTab', { input: { title: 'List', position: 1, pageLayoutId: r.id, layoutMode: 'VERTICAL_LIST' } })).data.createPageLayoutTab;
    for (const [label, position] of [['the first', at(0)], ['the second behind it', at(1)], ['the third in front', at(0)], ['the fourth far behind', at(9)], ['the fifth without a position', undefined]]) {
      const w = iframe(t.id, label, position); delete w.id; if (!position) delete w.position;
      await c.write(label, 'admin', 'CreatePageLayoutWidget', { input: w });
    }
    await c.read('the list', 'admin', FIND, { id: r.id });
    const list = (await readLayout(r.id)).tabs[0].widgets;
    await c.write('the last to the front', 'admin', 'UpdateWholePageLayoutWidget', { id: list.find((w) => w.title === 'the fourth far behind').id, input: { position: at(0) } });
    await c.write('one of the middle destroyed', 'admin', 'DestroyPageLayoutWidget', { id: list.find((w) => w.title === 'the first').id });
    await c.read('the list then', 'admin', FIND, { id: r.id });
  });
  await kase('plain/destroy', 'destroyPageLayoutWidget, destroyPageLayoutTab, the last tab, destroyPageLayout, and each again', async (c) => {
    const x = await twoTabs('to be destroyed'); await c.fresh();
    for (const [label, doc, id] of [['a widget', 'DestroyPageLayoutWidget', widgetOf(x, 'Frame').id], ['the widget again', 'DestroyPageLayoutWidget', widgetOf(x, 'Frame').id], ['a tab with its widgets', 'DestroyPageLayoutTab', tabOf(x, 'First').id], ['the tab again', 'DestroyPageLayoutTab', tabOf(x, 'First').id],
      ['the last tab', 'DestroyPageLayoutTab', tabOf(x, 'Second').id]]) await c.write(label, 'admin', doc, { id });
    await c.read('a layout without tabs', 'admin', FIND, { id: x.id });
    await c.write('the layout', 'admin', 'DestroyPageLayout', { id: x.id }); await c.write('the layout again', 'admin', 'DestroyPageLayout', { id: x.id });
    await c.read('the layout read', 'admin', FIND, { id: x.id });
    const y = await twoTabs('with everything in it'); await c.fresh();
    await c.write('a layout with tabs and widgets', 'admin', 'DestroyPageLayout', { id: y.id });
  });
};

// ---- 2. "Save" on a layout of the workspace --------------------------------------------------------------------------------------------------

PARTS.save = async () => {
  await listen(); let l = await twoTabs('save'); await startState();
  /** One "Save" of the page as it stands, changed by `change`. */
  const save = async (c, label, change, { from = l, ...more } = {}) => { const r = await c.write(label, 'admin', saveDoc, { id: l.id, input: toInput(from, change) }, more); l = await readLayout(l.id); return r; };
  await kase('save/unchanged', 'The page saved as it was read, twice; then with only the times of the tool different', async (c) => {
    await save(c, 'as read'); await save(c, 'again');
    await c.write('without the keys that may be left out', 'admin', saveDoc, { id: l.id, input: (() => { const i = toInput(l); delete i.objectMetadataId; delete i.isFirstTabPinned; for (const t of i.tabs) { delete t.icon; delete t.conditionalAvailability; for (const w of t.widgets) { delete w.objectMetadataId; delete w.conditionalAvailability; } } return i; })() });
    l = await readLayout(l.id);
  });
  await kase('save/change', 'One thing changed at a time', async (c) => {
    await save(c, 'the title of a tab', (x) => { x.tabs[0].title = 'First, renamed'; return x; });
    await save(c, 'the icon of a tab', (x) => { x.tabs[0].icon = 'IconHome'; return x; });
    await save(c, 'the tabs in the other order', (x) => { x.tabs[0].position = 1; x.tabs[1].position = 0; return x; });
    await save(c, 'the title of a widget', (x) => { x.tabs.flatMap((t) => t.widgets).find((w) => w.title === 'Frame').title = 'Frame, renamed'; return x; });
    await save(c, 'the place and size of a widget', (x) => { x.tabs.flatMap((t) => t.widgets).find((w) => w.title === 'Text').position = { row: 4, column: 0, rowSpan: 2, columnSpan: 12 }; return x; });
    await save(c, 'the settings of a widget', (x) => { x.tabs.flatMap((t) => t.widgets).find((w) => w.title === 'Bars').configuration.primaryAxisOrderBy = 'VALUE_DESC'; return x; });
    await save(c, 'the name of the layout', (x) => { x.name = `  ${PREFIX} save, renamed  `; return x; });
    await save(c, 'the first tab not pinned', (x) => { x.isFirstTabPinned = false; return x; });
    await save(c, 'the tab in the input at another place, its position the same', (x) => { x.tabs.reverse(); return x; });
  });
  let before;
  await kase('save/new', 'A tab and widgets with ids of the page', async (c) => {
    before = l;
    await save(c, 'a new tab with an icon and two widgets', (x) => { x.tabs.push({ ...tab('Third', 2, (t) => [iframe(t, 'New frame', grid(0, 0)), count(t, 'New number', grid(0, 6))], { icon: 'IconPerspective' }), isActive: true }); return x; });
    await c.read('what the page reads', 'admin', FIND, { id: l.id });
    await save(c, 'the page saves the icon once more', (x) => { x.tabs.find((t) => t.title === 'Third').icon = 'IconPerspective'; return x; });
    await save(c, 'a new widget in a tab that exists', (x) => { const t = x.tabs.find((y) => y.title === 'Second'); t.widgets.push({ ...iframe(t.id, 'Late frame', grid(6, 6)) }); return x; });
    await save(c, 'a new empty tab', (x) => { x.tabs.push(tab('Empty', 3)); return x; });
  });
  await kase('save/move', 'Widgets moved from tab to tab', async (c) => {
    const move = (x, title, to, position) => { const from = x.tabs.find((t) => t.widgets.some((w) => w.title === title)); const w = from.widgets.find((y) => y.title === title); from.widgets = from.widgets.filter((y) => y !== w); const t = x.tabs.find((y) => y.title === to); w.pageLayoutTabId = t.id; w.position = position; t.widgets.push(w); return x; };
    await save(c, 'as the page does it: in the list of the other tab, with its id', (x) => move(x, 'New frame', 'Empty', grid(0, 0)));
    await save(c, 'in the list of the other tab, still with the id of the old one', (x) => { const from = x.tabs.find((t) => t.title === 'Empty'); const w = from.widgets.find((y) => y.title === 'New frame'); from.widgets = []; x.tabs.find((t) => t.title === 'Third').widgets.push(w); return x; });
    await save(c, 'left in the list of its tab, with the id of another', (x) => { const w = x.tabs.flatMap((t) => t.widgets).find((y) => y.title === 'New frame'); w.pageLayoutTabId = x.tabs.find((t) => t.title === 'Second').id; return x; });
    await save(c, 'out of a tab that is left out in the same save', (x) => { move(x, 'New number', 'Second', grid(12, 0)); x.tabs = x.tabs.filter((t) => t.title !== 'Third'); return x; });
    await save(c, 'into a tab made in the same save', (x) => { const n = tab('Fourth', 4); x.tabs.push(n); return move(x, 'New number', 'Fourth', grid(0, 0)); });
  });
  await kase('save/left-out', 'What is not named is taken away', async (c) => {
    await save(c, 'a widget', (x) => { for (const t of x.tabs) t.widgets = t.widgets.filter((w) => w.title !== 'New number'); return x; });
    await save(c, 'a tab with its widgets', (x) => { x.tabs = x.tabs.filter((t) => t.title !== 'Second'); return x; });
    await c.read('the page then', 'admin', FIND, { id: l.id });
    await c.write('no tab at all', 'admin', saveDoc, { id: l.id, input: { ...toInput(l), tabs: [] } });
    await save(c, 'every tab but a new one', (x) => { x.tabs = [tab('Alone', 0)]; return x; });
  });
  await kase('save/older', 'A page that was read before the changes of the others is saved: it wins as a whole', async (c) => {
    const old = await twoTabs('older'); let now = structuredClone(old);
    await quietly(saveDoc, { id: old.id, input: toInput(old, (x) => { x.tabs[0].title = 'Renamed by another'; x.tabs[1].widgets.push(iframe(x.tabs[1].id, 'Added by another', grid(8, 0))); x.tabs.push(tab('Tab of another', 2, (t) => [iframe(t, 'In the tab of another', grid(0, 0))])); x.tabs[0].widgets = x.tabs[0].widgets.filter((w) => w.title !== 'Frame'); return x; }) });
    await c.fresh();
    await c.write('the old page saved', 'admin', saveDoc, { id: old.id, input: toInput(old, (x) => { x.tabs[1].title = 'Second, renamed by the old page'; return x; }) });
    now = await readLayout(old.id);
    await c.read('the page then', 'admin', FIND, { id: old.id });
    await quietly(saveDoc, { id: old.id, input: toInput(now, (x) => { x.tabs = x.tabs.slice(0, 1); return x; }) }); await c.fresh();
    await c.write('the old page again, after another took a whole tab away', 'admin', saveDoc, { id: old.id, input: toInput(now) });
    await quietly('DestroyPageLayout', { id: old.id }); await c.fresh();
    await c.write('and after another destroyed the layout', 'admin', saveDoc, { id: old.id, input: toInput(now) });
  });
  await kase('save/foreign', 'Ids that belong to another layout, ids named twice', async (c) => {
    const other = await twoTabs('the other'); const mine = await twoTabs('mine'); await c.fresh();
    const send = (label, change) => c.write(label, 'admin', saveDoc, { id: mine.id, input: toInput(mine, change) });
    await send('a tab of another layout, empty', (x) => { x.tabs.push({ ...structuredClone(tabOf(other, 'Second')), widgets: [], position: 2 }); return x; });
    await send('a new tab holds a widget of another layout', (x) => { x.tabs[1].widgets.push({ ...structuredClone(widgetOf(other, 'Frame')), pageLayoutTabId: x.tabs[1].id, position: grid(10, 0) }); return x; });
    await c.read('the other layout then', 'admin', FIND, { id: other.id });
    await send('a widget points at a tab of the other layout', (x) => { x.tabs[1].widgets[0].pageLayoutTabId = tabOf(other, 'First').id; return x; });
    await c.read('this layout then', 'admin', FIND, { id: mine.id }); await c.read('the other layout then', 'admin', FIND, { id: other.id });
    await send('one id for two tabs', (x) => { const id = uuid(); x.tabs.push({ ...tab('Twin one', 2), id }, { ...tab('Twin two', 3), id }); return x; });
    await send('one id for two widgets of one tab', (x) => { const id = uuid(); x.tabs[1].widgets.push({ ...iframe(x.tabs[1].id, 'Twin one', grid(20, 0)), id }, { ...iframe(x.tabs[1].id, 'Twin two', grid(20, 4)), id }); return x; });
    await send('a widget points at a tab that is nowhere', (x) => { x.tabs[1].widgets.push(iframe(uuid(), 'Lost', grid(30, 0))); return x; });
  });
};

// ---- 3. layouts that come from an application ---------------------------------------------------------------------------------------------------

/** The gestures of the layout editor on the record page of the companies, which the Standard application brought; the tab Warehouse is of another application. */
PARTS.standard = async () => {
  const start = await standard('company'); let l = start; const own = {};
  await purge([start.id]); const base = await snapshot(); await listen(); l = await readLayout(start.id); await startState();
  const save = async (c, label, change, more = {}) => { const r = await c.write(label, 'admin', saveDoc, { id: l.id, input: toInput(l, change) }, more); l = await readLayout(l.id); return r; };
  const t = (x, title) => tabOf(x, title); const w = (x, title) => widgetOf(x, title);
  try {
    await kase('standard/unchanged', 'The page saved as it was read', async (c) => { await save(c, 'as read'); });
    await kase('standard/tab', 'Tabs of the application changed: what becomes an override', async (c) => {
      await save(c, 'the title', (x) => { t(x, 'Tasks').title = 'To do'; return x; });
      await save(c, 'the icon', (x) => { t(x, 'To do').icon = 'IconStar'; return x; });
      await save(c, 'the order, as the page numbers the tabs', (x) => { const order = ['Home', 'Notes', ...x.tabs.map((y) => y.title).filter((y) => !['Home', 'Notes'].includes(y))]; order.forEach((title, i) => { t(x, title).position = i; }); return x; });
      await c.read('what the page reads', 'admin', FIND, { id: l.id }); await c.read('the tabs alone', 'admin', TABS, { id: l.id });
      await save(c, 'the title as it was', (x) => { t(x, 'To do').title = 'Tasks'; return x; });
      await save(c, 'a condition', (x) => { t(x, 'Files').conditionalAvailability = { type: 'VARIABLE', path: 'featureFlags.IS_AI_CHAT_INBOX_ENABLED' }; return x; });
      await save(c, 'the tab of another application renamed', (x) => { t(x, 'Warehouse').title = 'Stock'; return x; });
      await c.write('the layout mode, one tab', 'admin', 'UpdatePageLayoutTab', { id: t(l, 'Files').id, input: { layoutMode: 'GRID' } }); await c.write('the layout mode back', 'admin', 'UpdatePageLayoutTab', { id: t(l, 'Files').id, input: { layoutMode: 'VERTICAL_LIST' } });
      await c.write('the title through updatePageLayoutTab', 'admin', 'UpdatePageLayoutTab', { id: t(l, 'Files').id, input: { title: 'Papers' } }); l = await readLayout(l.id);
    });
    await kase('standard/widget', 'Widgets of the application changed: what becomes an override and what is written into the row', async (c) => {
      await save(c, 'the title', (x) => { w(x, 'People').title = 'Staff'; return x; });
      await save(c, 'its place in the list', (x) => { w(x, 'Staff').position = { index: 2 }; w(x, 'Opportunities').position = { index: 1 }; return x; });
      await save(c, 'its settings', (x) => { w(x, 'Staff').configuration.fieldDisplayMode = 'FIELD'; return x; });
      await save(c, 'the settings of the fields widget', (x) => { w(x, 'Fields').configuration.newFieldDefaultVisibility = false; return x; });
      await save(c, 'into another tab of the application', (x) => { const home = t(x, 'Home'); const o = w(x, 'Opportunities'); home.widgets = home.widgets.filter((y) => y !== o); o.pageLayoutTabId = t(x, 'Timeline').id; o.position = { index: 1 }; t(x, 'Timeline').widgets.push(o); return x; });
      await save(c, 'the same, in front of what fills the page', (x) => { const home = t(x, 'Home'); const o = w(x, 'Opportunities'); home.widgets = home.widgets.filter((y) => y !== o); o.pageLayoutTabId = t(x, 'Timeline').id; o.position = { index: 0 }; w(x, 'Timeline').position = { index: 1 }; t(x, 'Timeline').widgets.push(o); return x; });
      await c.read('what the page reads', 'admin', FIND, { id: l.id }); await c.read('the widgets of the old tab', 'admin', WIDGETS, { id: t(l, 'Home').id }); await c.read('the widgets of the new tab', 'admin', WIDGETS, { id: t(l, 'Timeline').id });
      await save(c, 'back where it was', (x) => { const from = t(x, 'Timeline'); const o = w(x, 'Opportunities'); from.widgets = from.widgets.filter((y) => y !== o); o.pageLayoutTabId = t(x, 'Home').id; o.position = { index: 2 }; w(x, 'Timeline').position = { index: 0 }; t(x, 'Home').widgets.push(o); return x; });
    });
    await kase('standard/own', 'Something of the workspace in a layout of the application', async (c) => {
      own.tab = tab('Ours', 100, (id) => [iframe(id, 'Our frame', at(0))], { layoutMode: 'VERTICAL_LIST', icon: 'IconPerspective' });
      await save(c, 'a tab with a widget', (x) => { x.tabs.push(own.tab); return x; });
      own.widget = iframe(t(l, 'Home').id, 'Our frame at home', at(3));
      await save(c, 'a widget in a tab of the application', (x) => { t(x, 'Home').widgets.push(own.widget); return x; });
      await save(c, 'a widget of the application into our tab', (x) => { const n = w(x, 'Notes'); t(x, 'Notes').widgets = []; n.pageLayoutTabId = own.tab.id; n.position = { index: 1 }; t(x, 'Ours').widgets.push(n); return x; });
      await save(c, 'our tab renamed', (x) => { t(x, 'Ours').title = 'Ours, renamed'; return x; });
    });
    await kase('standard/left-out', 'What is not named: taken away or switched off', async (c) => {
      await save(c, 'a tab of the application', (x) => { x.tabs = x.tabs.filter((y) => y.title !== 'Timeline'); return x; });
      await c.read('what the page reads', 'admin', FIND, { id: l.id });
      await save(c, 'the page as it stands, which does not name it', undefined);
      await save(c, 'a widget of the application', (x) => { t(x, 'Home').widgets = t(x, 'Home').widgets.filter((y) => y.title !== 'Staff'); return x; });
      await save(c, 'the fields widget', (x) => { t(x, 'Home').widgets = t(x, 'Home').widgets.filter((y) => y.title !== 'Fields'); return x; });
      await save(c, 'the tab of another application', (x) => { x.tabs = x.tabs.filter((y) => y.title !== 'Stock'); return x; });
      await save(c, 'our tab, with the widget of the application in it', (x) => { x.tabs = x.tabs.filter((y) => y.title !== 'Ours, renamed'); return x; });
      await save(c, 'that widget back to its tab, our tab left out in the same save', (x) => { const n = w(x, 'Notes'); n.pageLayoutTabId = t(x, 'Notes').id; n.position = { index: 0 }; t(x, 'Notes').widgets.push(n); x.tabs = x.tabs.filter((y) => y.title !== 'Ours, renamed'); return x; });
      await c.read('what the page reads then', 'admin', FIND, { id: l.id });
      const back = start.tabs.find((y) => y.title === 'Timeline');
      await save(c, 'the switched off tab named again, as "New tab" offers it', (x) => { x.tabs.push({ ...structuredClone(back), position: 50 }); return x; });
      await save(c, 'a switched off widget named again', (x) => { t(x, 'Home').widgets.push(structuredClone(w(start, 'Fields'))); return x; });
    });
    await kase('standard/layout', 'The layout itself: its name and the pinned tab', async (c) => {
      await save(c, 'the name', (x) => { x.name = 'Companies, renamed'; return x; });
      await save(c, 'the first tab not pinned', (x) => { x.isFirstTabPinned = false; return x; });
    });
    await kase('standard/reset', 'resetPageLayoutToDefault after all of it, and again; then what a reset does not bring back', async (c) => {
      await c.write('the reset', 'admin', 'ResetPageLayoutToDefault', { id: l.id }); await c.read('what the page reads', 'admin', FIND, { id: l.id });
      await c.write('again', 'admin', 'ResetPageLayoutToDefault', { id: l.id });
      const left = changesOf(base, await snapshot(), { times: false }); c.say('stillDifferentFromTheSeed', left);
    });
  } finally { await putBack(start, base); await purge(); }
};

/** The record page of the pets: an object of the workspace, so its layout is of the workspace's application, made by the server beside the object. */
PARTS.companion = async () => {
  const start = await standard('pet'); await purge([start.id]); const base = await snapshot(); await listen(); let l = await readLayout(start.id); await startState();
  const save = async (c, label, change, more = {}) => { const r = await c.write(label, 'admin', saveDoc, { id: l.id, input: toInput(l, change) }, more); l = await readLayout(l.id); return r; };
  try {
    await kase('companion/save', 'A tab renamed, a widget moved, a tab and a widget left out, a tab added', async (c) => {
      await save(c, 'a tab renamed', (x) => { tabOf(x, 'Tasks').title = 'To do'; return x; });
      await save(c, 'a widget renamed and its settings', (x) => { const f = widgetOf(x, 'Fields'); f.title = 'Everything'; f.configuration.newFieldDefaultVisibility = false; return x; });
      await save(c, 'a tab left out', (x) => { x.tabs = x.tabs.filter((t) => t.title !== 'Notes'); return x; });
      await save(c, 'the fields widget left out', (x) => { tabOf(x, 'Home').widgets = []; return x; });
      await save(c, 'a tab added', (x) => { x.tabs.push(tab('Ours', 90, (id) => [iframe(id, 'Our frame', at(0))], { layoutMode: 'VERTICAL_LIST' })); return x; });
    });
    await kase('companion/reset', 'The three resets, from the small to the large', async (c) => {
      await c.write('the fields widget', 'admin', 'ResetPageLayoutWidgetToDefault', { id: widgetOf(start, 'Fields').id });
      await c.write('the renamed tab', 'admin', 'ResetPageLayoutTabToDefault', { id: tabOf(start, 'Tasks').id });
      await c.write('the tab that was left out', 'admin', 'ResetPageLayoutTabToDefault', { id: tabOf(start, 'Notes').id });
      await c.write('the layout', 'admin', 'ResetPageLayoutToDefault', { id: l.id });
      c.say('stillDifferentFromTheSeed', changesOf(base, await snapshot(), { times: false }));
    });
  } finally { await putBack(start, base); await purge(); }
};

/** The layout an object brings with it, on an object made for it: what the plain destroys, which the page never sends, do to it, and what of that a reset brings back. */
PARTS.thing = async () => {
  const NAME = 'eckLwThing'; const objects = async () => (await quietly('query O { objects(paging: { first: 300 }) { edges { node { id nameSingular } } } }', {})).objects.edges.map((e) => e.node);
  const drop = async () => { const o = (await objects()).find((x) => x.nameSingular === NAME); if (o) await quietly('DeleteOneObjectMetadataItem', { idToDelete: o.id }); };
  await drop(); await purge(); await listen(); await startState();
  try {
    const made = await kase('thing/create', 'An object is made: the layouts and the fields view it brings', async (c) => (await c.write('the object', 'admin', 'CreateOneObjectMetadataItem', { input: { object: { nameSingular: NAME, namePlural: `${NAME}s`, labelSingular: 'eck lw thing', labelPlural: 'eck lw things', icon: 'IconListNumbers', color: 'gray', isLabelSyncedWithName: false } } })).data.createOneObject);
    await load(); const start = await standard(NAME); let l = start; const read = async () => { l = await readLayout(start.id); return l; };
    await kase('thing/shared-view', 'A fields widget of ours that shows the table view of the object, left out by the next Save', async (c) => {
      const { getViews } = await quietly('query V($o: String) { getViews(objectMetadataId: $o, viewTypes: [TABLE]) { id key } }', { o: made.id }); const id = getViews[0].id; nameId(id, 'the table of the object'); const views = 'query V($o: String) { getViews(objectMetadataId: $o, viewTypes: [TABLE]) { id name type key isActive } }';
      await c.write('the widget made', 'admin', saveDoc, { id: l.id, input: toInput(l, (x) => { x.tabs[0].widgets.push(widget(x.tabs[0].id, 'Shows the table', 'FIELDS', at(1), { configurationType: 'FIELDS', viewId: id })); return x; }) }); await read();
      await c.read('the views of the object', 'admin', views, { o: made.id });
      await c.write('the widget left out', 'admin', saveDoc, { id: l.id, input: toInput(l, (x) => { x.tabs[0].widgets = x.tabs[0].widgets.filter((w) => w.title !== 'Shows the table'); return x; }) }); await read();
      await c.read('the views of the object', 'admin', views, { o: made.id }); await c.read('the view', 'admin', 'query V($id: String!) { getView(id: $id) { id name isActive } }', { id });
      await c.write('the layout reset', 'admin', 'ResetPageLayoutToDefault', { id: l.id }); await read();
      await c.write('the view renamed', 'admin', 'mutation U($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id name isActive } }', { id, input: { name: 'Renamed' } });
      await c.read('the views of the object', 'admin', views, { o: made.id });
    });
    await kase('thing/destroy', 'Its widgets, a tab and the layout itself destroyed, the layout reset after each', async (c) => {
      await c.read('as it came', 'admin', FIND, { id: start.id });
      await c.write('a widget destroyed', 'admin', 'DestroyPageLayoutWidget', { id: tabOf(l, 'Notes').widgets[0].id }); await read();
      await c.write('the fields widget destroyed', 'admin', 'DestroyPageLayoutWidget', { id: widgetOf(l, 'Fields').id }); await read();
      await c.write('a tab destroyed', 'admin', 'DestroyPageLayoutTab', { id: tabOf(l, 'Files').id }); await read();
      await c.write('the layout reset', 'admin', 'ResetPageLayoutToDefault', { id: l.id }); await read();
      await c.write('a widget put into the empty tab with a save', 'admin', saveDoc, { id: l.id, input: toInput(l, (x) => { const t = tabOf(x, 'Notes'); t.widgets.push(widget(t.id, 'Notes', 'NOTES', at(0), { configurationType: 'NOTES' })); return x; }) }); await read();
      await c.write('the layout destroyed', 'admin', 'DestroyPageLayout', { id: l.id });
      await c.read('the layouts of the object', 'admin', 'query L($o: String) { getPageLayouts(objectMetadataId: $o) { id name type } }', { o: made.id });
      await c.write('a record page made in its place', 'admin', 'CreatePageLayout', { input: { name: `${PREFIX} instead`, type: 'RECORD_PAGE', objectMetadataId: made.id } });
      await c.write('a second one', 'admin', 'CreatePageLayout', { input: { name: `${PREFIX} second`, type: 'RECORD_PAGE', objectMetadataId: made.id } });
    });
    await kase('thing/delete', 'The object deleted, its layouts with it', async (c) => { await c.write('the object', 'admin', 'DeleteOneObjectMetadataItem', { idToDelete: made.id }); });
  } finally { await drop(); await purge(); await load(); }
};

/** The same writes over REST, once each: the page never sends them either. */
PARTS.rest = async () => {
  await purge(); await listen(); await startState();
  await kase('rest/writes', 'Layouts, tabs and widgets over /rest/metadata, asked with an API key', async (c) => {
    const rest = async (method, where, body) => { const r = await c.write(`${method} ${where.replace(/[0-9a-f-]{36}/, '<id>')}`, 'key', null, body, { method, route: `/rest/metadata/${where}` }); return r?.data ?? r; };
    const l = await rest('POST', 'pageLayouts', { name: `${PREFIX} rest`, type: 'DASHBOARD' }); if (!l?.id) return;
    const t = await rest('POST', 'pageLayoutTabs', { title: 'One', pageLayoutId: l.id }); const w = await rest('POST', 'pageLayoutWidgets', { pageLayoutTabId: t.id, title: 'Frame', type: 'IFRAME', position: grid(0, 0), configuration: { configurationType: 'IFRAME', url: 'https://example.com/a' } });
    await rest('PATCH', `pageLayouts/${l.id}`, { name: `${PREFIX} rest renamed` }); await rest('PATCH', `pageLayoutTabs/${t.id}`, { title: 'Two' }); if (w?.id) await rest('PATCH', `pageLayoutWidgets/${w.id}`, { title: 'Window' });
    await rest('POST', 'pageLayoutTabs', { title: '', pageLayoutId: l.id }); await rest('POST', 'pageLayoutWidgets', { pageLayoutTabId: t.id, title: 'Frame', type: 'IFRAME', position: grid(-1, 0), configuration: { configurationType: 'IFRAME', url: 'https://example.com/a' } });
    await rest('GET', `pageLayouts/${l.id}`); await rest('GET', `pageLayouts/${uuid()}`);
    if (w?.id) await rest('DELETE', `pageLayoutWidgets/${w.id}`); await rest('DELETE', `pageLayoutTabs/${t.id}`); await rest('DELETE', `pageLayouts/${l.id}`); await rest('DELETE', `pageLayouts/${l.id}`);
  });
  await purge();
};

// ---- 4. the resets ------------------------------------------------------------------------------------------------------------------------------

PARTS.resets = async () => {
  const start = await standard('person'); await purge([start.id]); const base = await snapshot(); await listen(); let l = await readLayout(start.id); await startState();
  const outside = async (change) => { await quietly(saveDoc, { id: l.id, input: toInput(l, change) }); l = await readLayout(l.id); };
  const move = (x, title, to) => { const from = x.tabs.find((t) => t.widgets.some((w) => w.title === title)); const w = widgetOf(x, title); from.widgets = from.widgets.filter((y) => y !== w); const t = tabOf(x, to); for (const y of t.widgets) y.position = { index: y.position.index + 1 }; w.pageLayoutTabId = t.id; w.position = { index: 0 }; t.widgets.push(w); return x; };
  const reset = async (c, label, doc, id) => { await c.fresh(); await c.write(label, 'admin', doc, { id }); l = await readLayout(l.id); };
  const [widgetDoc, tabDoc, layoutDoc] = ['ResetPageLayoutWidgetToDefault', 'ResetPageLayoutTabToDefault', 'ResetPageLayoutToDefault'];
  try {
    await kase('resets/untouched', 'A widget, a tab and a layout nobody changed', async (c) => {
      await reset(c, 'the fields widget', widgetDoc, widgetOf(start, 'Fields').id); await reset(c, 'the tab', tabDoc, tabOf(start, 'Home').id); await reset(c, 'the layout', layoutDoc, l.id);
    });
    await kase('resets/widget', 'resetPageLayoutWidgetToDefault', async (c) => {
      await outside((x) => { const f = widgetOf(x, 'Fields'); f.title = 'All fields'; f.configuration.newFieldDefaultVisibility = false; return move(x, 'All fields', 'Timeline'); });
      await reset(c, 'a fields widget renamed, set otherwise and moved to another tab', widgetDoc, widgetOf(start, 'Fields').id);
      await outside((x) => { tabOf(x, 'Home').widgets = tabOf(x, 'Home').widgets.filter((w) => w.type !== 'FIELDS'); return x; });
      await reset(c, 'a fields widget that was left out', widgetDoc, widgetOf(start, 'Fields').id);
      await outside((x) => { widgetOf(x, 'Company').title = 'Employer'; return x; });
      await reset(c, 'a widget of another type', widgetDoc, widgetOf(start, 'Company').id);
      await outside((x) => { const t = tabOf(x, 'Home'); t.widgets.push(iframe(t.id, 'Our frame', at(5))); return x; });
      await reset(c, 'a widget of the workspace', widgetDoc, widgetOf(l, 'Our frame').id);
    });
    await quietly(layoutDoc, { id: l.id }); l = await readLayout(l.id);
    await kase('resets/tab', 'resetPageLayoutTabToDefault: a widget added, moved in, moved out, left out', async (c) => {
      await outside((x) => { const t = tabOf(x, 'Home'); t.title = 'Start'; t.widgets.push(iframe(t.id, 'Added', at(5))); return x; });
      await reset(c, 'renamed, with a widget of ours in it', tabDoc, tabOf(start, 'Home').id);
      await outside((x) => move(x, 'Lists', 'Timeline'));
      await reset(c, 'the tab a widget was moved out of', tabDoc, tabOf(start, 'Home').id);
      await outside((x) => move(x, 'Lists', 'Timeline'));
      await reset(c, 'the tab a widget was moved into', tabDoc, tabOf(start, 'Timeline').id);
      await outside((x) => { tabOf(x, 'Home').widgets = tabOf(x, 'Home').widgets.filter((w) => w.title !== 'Company'); return x; });
      await reset(c, 'the tab a widget was left out of', tabDoc, tabOf(start, 'Home').id);
      await outside((x) => { x.tabs = x.tabs.filter((t) => t.title !== 'Files'); return x; });
      await reset(c, 'a tab that was left out', tabDoc, tabOf(start, 'Files').id);
      await outside((x) => { const n = tab('Ours', 90, (id) => [iframe(id, 'In ours', at(0))], { layoutMode: 'VERTICAL_LIST' }); x.tabs.push(n); return move(x, 'Lists', 'Ours'); });
      await reset(c, 'a tab of the workspace', tabDoc, tabOf(l, 'Ours').id);
    });
    await kase('resets/layout', 'resetPageLayoutToDefault with a widget of the application in a tab of ours, and one of ours in a tab of the application', async (c) => {
      await outside((x) => { const t = tabOf(x, 'Home'); t.widgets.push(iframe(t.id, 'Ours at home', at(5))); return x; });
      await reset(c, 'the layout', layoutDoc, l.id); await c.read('what the page reads', 'admin', FIND, { id: l.id });
      const mine = await twoTabs('own'); await reset(c, 'a layout of the workspace', layoutDoc, mine.id);
      for (const [doc, what] of [[widgetDoc, 'widget'], [tabDoc, 'tab'], [layoutDoc, 'layout']]) await reset(c, `a ${what} that does not exist`, doc, uuid());
    });
  } finally { await putBack(start, base); await purge(); }
};

// ---- 5. refusals ----------------------------------------------------------------------------------------------------------------------------------

const EVERY = (id) => [
  ['updatePageLayout', 'UpdatePageLayout', { id, input: { name: `${PREFIX} x` } }], ['destroyPageLayout', 'DestroyPageLayout', { id }],
  ['updatePageLayoutWithTabsAndWidgets', saveDoc, { id, input: { name: `${PREFIX} x`, type: 'DASHBOARD', objectMetadataId: null, tabs: [tab('x', 0)] } }],
  ['resetPageLayoutToDefault', 'ResetPageLayoutToDefault', { id }], ['resetPageLayoutTabToDefault', 'ResetPageLayoutTabToDefault', { id }], ['resetPageLayoutWidgetToDefault', 'ResetPageLayoutWidgetToDefault', { id }],
  ['createPageLayoutTab', 'CreatePageLayoutTab', { input: { title: 'x', pageLayoutId: id } }], ['updatePageLayoutTab', 'UpdatePageLayoutTab', { id, input: { title: 'x' } }], ['destroyPageLayoutTab', 'DestroyPageLayoutTab', { id }],
  ['createPageLayoutWidget', 'CreatePageLayoutWidget', { input: { pageLayoutTabId: id, title: 'x', type: 'IFRAME', position: grid(0, 0), configuration: { configurationType: 'IFRAME', url: 'https://example.com' } } }],
  ['updatePageLayoutWidget', 'UpdateWholePageLayoutWidget', { id, input: { title: 'x' } }], ['destroyPageLayoutWidget', 'DestroyPageLayoutWidget', { id }],
  ['upsertFieldsWidget', 'UpsertFieldsWidget', { input: { widgetId: id, fields: [] } }], ['upsertViewWidget', 'UpsertViewWidget', { input: { widgetId: id } }],
];

PARTS.refusals = async () => {
  await listen(); const l = await twoTabs('refusals'); const page = await makeLayout('refusals, a record page', [tab('List', 0, (t) => [iframe(t, 'Frame', at(0))], { layoutMode: 'VERTICAL_LIST' })], { type: 'RECORD_PAGE', objectMetadataId: object('pet') }); await startState();
  const save = (c, label, change, from = l) => c.write(label, 'admin', saveDoc, { id: from.id, input: change ? change(toInput(from)) : toInput(from) }, { quiet: 1 });
  const withWidget = (make) => (x) => { x.tabs[1].widgets.push(make(x.tabs[1].id)); return x; };
  const inList = (list) => (x) => { x.tabs[0].widgets = list.map(([title, position]) => ({ ...iframe(x.tabs[0].id, title, null), position })); return x; };
  const direct = (c, label, tabId, title, type, position, configuration, more = {}) => c.write(label, 'admin', 'CreatePageLayoutWidget', { input: { pageLayoutTabId: tabId, title, type, position, configuration, ...more } }, { quiet: 1 });
  const free = grid(40, 0);

  await kase('refusals/unknown', 'Every mutation with an id that names nothing, and one that is no id', async (c) => {
    for (const [name, doc, variables] of EVERY(uuid())) await c.write(name, 'admin', doc, variables);
    for (const [name, doc, variables] of EVERY('not-an-id')) await c.write(`${name}, no id`, 'admin', doc, variables, { quiet: 1 });
  });
  await kase('refusals/shape', 'Inputs that are not complete, texts that are empty', async (c) => {
    await save(c, 'no name', (x) => ({ ...x, name: '' })); await save(c, 'a name of blanks', (x) => ({ ...x, name: '   ' })); await save(c, 'an empty title of a tab', (x) => { x.tabs[0].title = ''; return x; }); await save(c, 'an empty title of a widget', (x) => { x.tabs[0].widgets[0].title = ''; return x; });
    await save(c, 'no key for the widgets', (x) => { delete x.tabs[0].widgets; return x; }); await save(c, 'an unknown key', (x) => ({ ...x, width: 'FULL' })); await save(c, 'an unknown type', (x) => ({ ...x, type: 'PAGE' }));
    await save(c, 'another type', (x) => ({ ...x, type: 'RECORD_PAGE' })); await save(c, 'an object that does not exist', (x) => ({ ...x, objectMetadataId: uuid() }));
    await save(c, 'two tabs at one position', (x) => { x.tabs[1].position = x.tabs[0].position; return x; }); await save(c, 'a tab in another mode than its widgets', (x) => { x.tabs[1].layoutMode = 'VERTICAL_LIST'; return x; }); await save(c, 'the mode CANVAS', (x) => { x.tabs.push(tab('Canvas', 5, () => [], { layoutMode: 'CANVAS' })); return x; });
    await c.write('createPageLayout without a name', 'admin', 'CreatePageLayout', { input: { name: '' } }); await c.write('createPageLayout of an unknown object', 'admin', 'CreatePageLayout', { input: { name: `${PREFIX} nowhere`, objectMetadataId: uuid() } }); await c.write('createPageLayoutTab without a title', 'admin', 'CreatePageLayoutTab', { input: { title: '', pageLayoutId: l.id } });
    await save(c, 'as it was');
  });
  const places = [['row below 0', { row: -1 }], ['column below 0', { column: -1 }], ['column 12', { column: 12, columnSpan: 1 }], ['beyond the right edge', { column: 9, columnSpan: 4 }], ['no height', { rowSpan: 0 }], ['no width', { columnSpan: 0 }], ['beyond row 100', { row: 98, rowSpan: 3 }], ['up to row 100', { row: 97, rowSpan: 3 }], ['a broken number', { row: 1.5 }], ['a text', { row: '1' }],
    ['another layout mode', { layoutMode: 'VERTICAL_LIST', index: 0 }]];
  await kase('refusals/grid', 'Places in a grid of twelve columns, through "Save"', async (c) => {
    for (const [label, more] of places) await save(c, label, withWidget((t) => iframe(t, 'New', { ...free, ...more })));
    await save(c, 'no row', withWidget((t) => { const w = iframe(t, 'New', { ...free }); delete w.position.row; return w; })); await save(c, 'no mode', withWidget((t) => { const w = iframe(t, 'New', { ...free }); delete w.position.layoutMode; return w; })); await save(c, 'an unknown key', withWidget((t) => iframe(t, 'New', { ...free, z: 1 })));
    await save(c, 'no position', withWidget((t) => iframe(t, 'New', null))); await save(c, 'on top of another', withWidget((t) => iframe(t, 'New', grid(0, 0)))); await save(c, 'several faults at once', (x) => { x.tabs[1].widgets.push(iframe(x.tabs[1].id, 'New', { ...free, row: -1, columnSpan: 0 }), iframe(x.tabs[1].id, 'New 2', { ...free, column: 12 })); return x; });
    await save(c, 'as it was');
  });
  await kase('refusals/grid-plain', 'The same through createPageLayoutWidget and updatePageLayoutWidget', async (c) => {
    const t = tabOf(l, 'Second').id;
    for (const [label, more] of places.slice(0, 7)) await direct(c, label, t, 'New', 'IFRAME', { ...free, ...more }, { configurationType: 'IFRAME', url: 'https://example.com' });
    await c.write('updated to a place below 0', 'admin', 'UpdateWholePageLayoutWidget', { id: widgetOf(l, 'Bars').id, input: { position: { ...free, row: -1 } } }); await c.write('updated to a list position', 'admin', 'UpdateWholePageLayoutWidget', { id: widgetOf(l, 'Bars').id, input: { position: at(0) } });
    await save(c, 'as it was');
  });
  await kase('refusals/list', 'Places in a vertical list, through "Save"', async (c) => {
    const go = (label, list) => save(c, label, inList(list), page);
    await go('an index below 0', [['a', at(-1)]]); await go('a broken index', [['a', at(0.5)]]); await go('two at one index', [['a', at(0)], ['b', at(0)]]); await go('indexes with a hole', [['a', at(0)], ['b', at(7)]]);
    await go('an unknown height', [['a', at(0, 'TALL')]]); await go('a grid position', [['a', grid(0, 0)]]); await go('no position', [['a', null]]);
    await go('one that fills the page behind others', [['a', at(0)], ['b', at(1, 'TAB_VIEWPORT')]]); await go('one that fills the page in front of others', [['a', at(0, 'TAB_VIEWPORT')], ['b', at(1)]]); await go('two that fill the page', [['a', at(0, 'TAB_VIEWPORT')], ['b', at(1, 'TAB_VIEWPORT')]]);
  });
  await kase('refusals/configuration', 'Types and their settings, through "Save"', async (c) => {
    const go = (label, type, configuration, more) => save(c, label, withWidget((t) => widget(t, 'New', type, free, configuration, more)));
    const chart = { aggregateFieldMetadataId: field('pet.id'), aggregateOperation: 'COUNT' }; const ofPets = { objectMetadataId: object('pet') };
    await go('no settings', 'IFRAME', null); await go('empty settings', 'IFRAME', {}); await go('settings of another type', 'IFRAME', { configurationType: 'STANDALONE_RICH_TEXT', body: { markdown: 'x', blocknote: null } }); await go('a type of settings that does not exist', 'IFRAME', { configurationType: 'FRAME', url: 'https://example.com' });
    await go('a frame without an address', 'IFRAME', { configurationType: 'IFRAME' }); await go('a frame with an empty address', 'IFRAME', { configurationType: 'IFRAME', url: '' }); await go('an address that is none', 'IFRAME', { configurationType: 'IFRAME', url: 'nowhere' }); await go('an address of a script', 'IFRAME', { configurationType: 'IFRAME', url: 'javascript:alert(1)' });
    await go('an unknown key', 'IFRAME', { configurationType: 'IFRAME', url: 'https://example.com', height: 3 }); await go('the type name of GraphQL in it, as the page sends it', 'IFRAME', { __typename: 'IframeConfiguration', configurationType: 'IFRAME', url: 'https://example.com' });
    await go('a text without a body', 'STANDALONE_RICH_TEXT', { configurationType: 'STANDALONE_RICH_TEXT' }); await go('a text whose body is a text', 'STANDALONE_RICH_TEXT', { configurationType: 'STANDALONE_RICH_TEXT', body: 'x' });
    await go('a number without anything', 'GRAPH', { configurationType: 'AGGREGATE_CHART' }, ofPets); await go('a number without an object', 'GRAPH', { configurationType: 'AGGREGATE_CHART', ...chart }); await go('a number of a field that does not exist', 'GRAPH', { configurationType: 'AGGREGATE_CHART', ...chart, aggregateFieldMetadataId: uuid() }, ofPets);
    await go('a number of a field of another object', 'GRAPH', { configurationType: 'AGGREGATE_CHART', ...chart, aggregateFieldMetadataId: field('company.employees') }, ofPets); await go('a sum of a text', 'GRAPH', { configurationType: 'AGGREGATE_CHART', aggregateFieldMetadataId: field('pet.name'), aggregateOperation: 'SUM' }, ofPets); await go('an unknown aggregate', 'GRAPH', { configurationType: 'AGGREGATE_CHART', ...chart, aggregateOperation: 'MEDIAN' }, ofPets); await c.read('the layout with it', 'admin', FIND, { id: l.id });
    await go('bars without an axis', 'GRAPH', { configurationType: 'BAR_CHART', ...chart, layout: 'VERTICAL' }, ofPets); await go('bars without a direction', 'GRAPH', { configurationType: 'BAR_CHART', ...chart, primaryAxisGroupByFieldMetadataId: field('pet.species') }, ofPets); await go('a line without an axis', 'GRAPH', { configurationType: 'LINE_CHART', ...chart }, ofPets); await go('a pie without a group', 'GRAPH', { configurationType: 'PIE_CHART', ...chart }, ofPets);
    await go('a sub field of a text', 'GRAPH', { configurationType: 'PIE_CHART', ...chart, groupByFieldMetadataId: field('pet.name'), groupBySubFieldName: 'city' }, ofPets); await go('a gauge', 'GRAPH', { configurationType: 'GAUGE_CHART', ...chart }, ofPets);
    await go('the type VIEW', 'VIEW', { configurationType: 'VIEW' }); await go('the timeline on a dashboard', 'TIMELINE', { configurationType: 'TIMELINE' }); await go('a field on a dashboard', 'FIELD', { configurationType: 'FIELD', fieldMetadataId: field('pet.name'), fieldDisplayMode: 'FIELD' }); await go('the fields on a dashboard', 'FIELDS', { configurationType: 'FIELDS', viewId: null }); await go('a form field on a dashboard', 'FORM_FIELD', { configurationType: 'FORM_FIELD', fieldMetadataId: field('pet.name') });
    await go('a table without a view', 'RECORD_TABLE', { configurationType: 'RECORD_TABLE' }, ofPets); await go('a table with a view that does not exist', 'RECORD_TABLE', { configurationType: 'RECORD_TABLE', viewId: uuid() }, ofPets); await go('a component that does not exist', 'FRONT_COMPONENT', { configurationType: 'FRONT_COMPONENT', frontComponentId: uuid() });
    await save(c, 'as it was');
  });
  await kase('refusals/configuration-plain', 'The same through createPageLayoutWidget, which asks for more', async (c) => {
    const t = tabOf(l, 'Second').id; const chart = { aggregateFieldMetadataId: field('pet.id'), aggregateOperation: 'COUNT' }; const ofPets = { objectMetadataId: object('pet') };
    const list = [['empty settings', 'IFRAME', {}], ['settings of another type', 'IFRAME', { configurationType: 'STANDALONE_RICH_TEXT', body: { markdown: 'x', blocknote: null } }], ['an address that is none', 'IFRAME', { configurationType: 'IFRAME', url: 'nowhere' }], ['an unknown key', 'IFRAME', { configurationType: 'IFRAME', url: 'https://example.com', height: 3 }],
      ['a number without anything', 'GRAPH', { configurationType: 'AGGREGATE_CHART' }, ofPets], ['a number of a field of another object', 'GRAPH', { configurationType: 'AGGREGATE_CHART', ...chart, aggregateFieldMetadataId: field('company.employees') }, ofPets], ['bars without a direction', 'GRAPH', { configurationType: 'BAR_CHART', ...chart, primaryAxisGroupByFieldMetadataId: field('pet.species') }, ofPets],
      ['a text whose body is a text', 'STANDALONE_RICH_TEXT', { configurationType: 'STANDALONE_RICH_TEXT', body: 'x' }],
      ...['TIMELINE', 'NOTES', 'TASKS', 'FILES', 'EMAILS', 'CALENDAR', 'FIELD_RICH_TEXT', 'WORKFLOW', 'WORKFLOW_VERSION', 'WORKFLOW_RUN', 'VIEW', 'CHAT', 'CHAT_THREADS', 'EMAIL_THREAD', 'CALL_RECORDING_SUMMARY'].map((x) => [`the type ${x}`, x, { configurationType: x }])];
    for (const [label, type, configuration, more] of list) await direct(c, label, t, 'New', type, free, configuration, more);
    await c.write('updated to settings of another type', 'admin', 'UpdateWholePageLayoutWidget', { id: widgetOf(l, 'Frame').id, input: { configuration: { configurationType: 'STANDALONE_RICH_TEXT', body: { markdown: 'x', blocknote: null } } } }); await c.write('updated to another type alone', 'admin', 'UpdateWholePageLayoutWidget', { id: widgetOf(l, 'Frame').id, input: { type: 'STANDALONE_RICH_TEXT' } });
    await save(c, 'as it was');
  });
  await kase('refusals/record-page', 'Widgets of a record page that do not fit it', async (c) => {
    const go = (label, type, configuration, more = {}) => save(c, label, (x) => { x.tabs[0].widgets.push(widget(x.tabs[0].id, 'New', type, at(1), configuration, more)); return x; }, page);
    const views = (await quietly('query V($o: String) { getViews(objectMetadataId: $o, viewTypes: [FIELDS_WIDGET, TABLE]) { id type } }', { o: object('company') })).getViews; const pets = (await quietly('CreateView', { input: { id: uuid(), name: `${PREFIX} All Pets`, icon: 'IconTable', type: 'TABLE', objectMetadataId: object('pet') } })).createView; await c.fresh();
    await go('the fields without a view', 'FIELDS', { configurationType: 'FIELDS', viewId: null }); await go('the fields with a view that does not exist', 'FIELDS', { configurationType: 'FIELDS', viewId: uuid() }); await go('the fields with the view of another object', 'FIELDS', { configurationType: 'FIELDS', viewId: views.find((v) => v.type === 'FIELDS_WIDGET').id }); await go('the fields with a table view of the object', 'FIELDS', { configurationType: 'FIELDS', viewId: pets.id });
    await go('a field without one', 'FIELD', { configurationType: 'FIELD', fieldDisplayMode: 'FIELD' }); await go('a field of another object', 'FIELD', { configurationType: 'FIELD', fieldMetadataId: field('company.name'), fieldDisplayMode: 'FIELD' }); await go('a field that does not exist', 'FIELD', { configurationType: 'FIELD', fieldMetadataId: uuid(), fieldDisplayMode: 'FIELD' }); await go('an unknown display', 'FIELD', { configurationType: 'FIELD', fieldMetadataId: field('pet.name'), fieldDisplayMode: 'BANNER' });
    await go('a field of the object', 'FIELD', { configurationType: 'FIELD', fieldMetadataId: field('pet.name'), fieldDisplayMode: 'FIELD' }); await go('the timeline', 'TIMELINE', { configurationType: 'TIMELINE' }); await go('a chart', 'GRAPH', { configurationType: 'AGGREGATE_CHART', aggregateFieldMetadataId: field('pet.id'), aggregateOperation: 'COUNT' }, { objectMetadataId: object('pet') }); await go('a form field', 'FORM_FIELD', { configurationType: 'FORM_FIELD', fieldMetadataId: field('pet.name') });
    await save(c, 'as it was', undefined, page);
  });
  await kase('refusals/condition', 'conditionalAvailability of a tab and of a widget', async (c) => {
    const rule = (more) => ({ type: 'RULE', ...more }); const go = (label, value, where = 'tab') => save(c, `${label}, of a ${where}`, (x) => { (where === 'tab' ? x.tabs[0] : x.tabs[0].widgets[0]).conditionalAvailability = value; return x; }, page);
    for (const where of ['tab', 'widget']) {
      await go('a text', 'featureFlags.X', where); await go('an empty object', {}, where); await go('an unknown type', { type: 'NEVER' }, where); await go('a variable', { type: 'VARIABLE', path: 'featureFlags.IS_AI_CHAT_INBOX_ENABLED' }, where); await go('a variable that does not exist', { type: 'VARIABLE', path: 'nothing.there' }, where);
    }
    await go('something of our own making', rule({ operand: 'IS' })); await save(c, 'taken away', undefined, page);
  });
  await kase('refusals/filters', 'Filters of a dashboard while their feature flag is off', async (c) => {
    const filter = { id: uuid(), label: 'Species', position: 0, type: 'SELECT', icon: null, fieldMetadataId: field('pet.species'), targetObjectMetadataId: null, defaultValue: null, bindings: [{ pageLayoutWidgetId: widgetOf(l, 'Bars').id, fieldMetadataId: field('pet.species') }] };
    await save(c, 'an empty list', (x) => ({ ...x, filters: [] })); await save(c, 'one filter', (x) => ({ ...x, filters: [filter] })); await save(c, 'null', (x) => ({ ...x, filters: null }));
  });
};

// ---- 6. the two upserts -----------------------------------------------------------------------------------------------------------------------------

const VIEW = 'query OneView($id: String!) { getView(id: $id) { id name type isActive viewFieldGroups { id name position isVisible isCollapsedByDefault isActive } viewFields { id fieldMetadataId viewFieldGroupId position isVisible isActive conditionalAvailability } viewFilters { id } viewFilterGroups { id } viewSorts { id } viewGroups { id fieldValue position isVisible } } }';
const viewOf = async (id) => (await quietly(VIEW, { id })).getView;
const nameAll = (v) => { for (const f of v.viewFields ?? []) nameId(f.id, `viewField ${f.fieldMetadataId}`); return v; };

PARTS['fields-widget'] = async () => {
  const start = await standard('company'); await purge([start.id]); const base = await snapshot(); await listen();
  const F = (n, position, more = {}) => ({ fieldMetadataId: field(`pet.${n}`), isVisible: true, position, ...more });
  const upsert = 'UpsertFieldsWidget'; let page; let w; const viewId = uuid(); const [g1, g2] = [uuid(), uuid()];
  const byField = async (id = viewId) => Object.fromEntries((await viewOf(id)).viewFields.map((f) => [f.fieldMetadataId, f.id]));
  try {
    page = await makeLayout('fields', [tab('Home', 0, (t) => [iframe(t, 'Frame', at(0))], { layoutMode: 'VERTICAL_LIST' })], { type: 'RECORD_PAGE', objectMetadataId: object('pet') }); await startState();
    await kase('fields-widget/own', 'A fields widget of the workspace, made as the editor makes it: the view, then the widget, then its groups', async (c) => {
      await c.write('the view', 'admin', 'CreateView', { input: { id: viewId, name: `${PREFIX} Pet Fields`, icon: 'IconListDetails', objectMetadataId: object('pet'), type: 'FIELDS_WIDGET' } });
      w = widget(page.tabs[0].id, 'Fields', 'FIELDS', at(1), { configurationType: 'FIELDS', viewId, newFieldDefaultVisibility: true });
      await c.write('the widget', 'admin', saveDoc, { id: page.id, input: toInput(page, (x) => { x.tabs[0].widgets.push(w); return x; }) });
      await c.write('two groups', 'admin', upsert, { input: { widgetId: w.id, groups: [{ id: g1, name: 'General', position: 0, isVisible: true, isCollapsedByDefault: false, fields: [F('species', 0), F('age', 1), F('bio', 2, { isVisible: false })] }, { id: g2, name: 'Care', position: 1, isVisible: true, isCollapsedByDefault: true, fields: [F('vetPhone', 0), F('vetEmail', 1)] }] } });
      await c.read('the view', 'admin', VIEW, { id: viewId });
      const ids = await byField(); const V = (n, position, more = {}) => ({ viewFieldId: ids[field(`pet.${n}`)], isVisible: true, position, ...more });
      const again = { widgetId: w.id, groups: [{ id: g1, name: 'General', position: 0, isVisible: true, isCollapsedByDefault: false, fields: [V('age', 0), V('species', 1), V('bio', 2, { isVisible: false })] }, { id: g2, name: 'Vet', position: 1, isVisible: false, isCollapsedByDefault: false, fields: [V('vetPhone', 0), V('vetEmail', 1)] }] };
      await c.write('two fields change places, a group is renamed, hidden and open', 'admin', upsert, { input: again }); await c.write('the same again', 'admin', upsert, { input: again });
      await c.write('a field goes to the other group and gets a condition', 'admin', upsert, { input: { widgetId: w.id, groups: [{ ...again.groups[0], fields: [V('age', 0), V('species', 1)] }, { ...again.groups[1], fields: [V('vetPhone', 0), V('vetEmail', 1), V('bio', 2, { conditionalAvailability: { type: 'VARIABLE', path: 'featureFlags.IS_AI_CHAT_INBOX_ENABLED' } })] }] } });
      await c.write('a group is left out, its fields are not named', 'admin', upsert, { input: { widgetId: w.id, groups: [{ ...again.groups[0], fields: [V('age', 0), V('species', 1)] }] } }); await c.read('the view', 'admin', VIEW, { id: viewId });
      await c.write('no groups any more: a flat list', 'admin', upsert, { input: { widgetId: w.id, fields: [V('species', 0), V('age', 1), V('bio', 2)] } }); await c.read('the view', 'admin', VIEW, { id: viewId });
      await c.write('an empty flat list', 'admin', upsert, { input: { widgetId: w.id, fields: [] } }); await c.write('an empty list of groups', 'admin', upsert, { input: { widgetId: w.id, groups: [] } });
      await c.write('a flat list with a new field', 'admin', upsert, { input: { widgetId: w.id, fields: [V('species', 0), F('birthday', 1)] } });
      page = await readLayout(page.id); await c.write('the widget is left out of a save', 'admin', saveDoc, { id: page.id, input: toInput(page, (x) => { x.tabs[0].widgets = x.tabs[0].widgets.filter((y) => y.type !== 'FIELDS'); return x; }) }); await c.read('the view then', 'admin', VIEW, { id: viewId });
    });
    await kase('fields-widget/refusals', 'Inputs that do not fit', async (c) => {
      const v2 = uuid(); await quietly('CreateView', { input: { id: v2, name: `${PREFIX} Pet Fields 2`, icon: 'IconListDetails', objectMetadataId: object('pet'), type: 'FIELDS_WIDGET' } }); page = await readLayout(page.id);
      w = widget(page.tabs[0].id, 'Fields', 'FIELDS', at(1), { configurationType: 'FIELDS', viewId: v2, newFieldDefaultVisibility: true }); await quietly(saveDoc, { id: page.id, input: toInput(page, (x) => { x.tabs[0].widgets.push(w); return x; }) }); await c.fresh();
      const go = (label, input) => c.write(label, 'admin', upsert, { input: { widgetId: w.id, ...input } }); const G = (fields, more = {}) => ({ id: uuid(), name: 'G', position: 0, isVisible: true, fields, ...more });
      await go('neither groups nor fields', {}); await go('both', { groups: [], fields: [] }); await c.write('a widget of another type', 'admin', upsert, { input: { widgetId: widgetOf(page, 'Frame').id, fields: [] } });
      await go('a field of another object', { fields: [{ fieldMetadataId: field('company.name'), isVisible: true, position: 0 }] }); await go('a field that does not exist', { fields: [{ fieldMetadataId: uuid(), isVisible: true, position: 0 }] }); await go('a view field that does not exist', { fields: [{ viewFieldId: uuid(), isVisible: true, position: 0 }] });
      await go('neither of the two ids', { fields: [{ isVisible: true, position: 0 }] }); await go('system fields, a relation, the name', { fields: ['id', 'createdAt', 'position', 'searchVector', 'name', 'caretakers', 'timelineActivities'].map((n, i) => F(n, i)) }); await go('one field twice', { fields: [F('age', 0), F('age', 1)] }); await go('one field in two groups', { groups: [G([F('species', 0)]), G([F('species', 0)], { position: 1 })] });
      await go('an empty name', { groups: [G([], { name: '' })] }); const id = uuid(); await go('one id for two groups', { groups: [G([], { id }), G([], { id, name: 'H' })] });
      const foreign = nameAll(await viewOf(widgetOf(start, 'Fields').configuration.viewId)); await go('a view field of another view', { fields: [{ viewFieldId: foreign.viewFields[0].id, isVisible: false, position: 0 }] });
      if (foreign.viewFieldGroups[0]) await go('the group of another view', { groups: [G([], { id: foreign.viewFieldGroups[0].id })] });
    });
    await kase('fields-widget/standard', 'The fields widget of the companies, brought by the Standard application', async (c) => {
      await quietly('ResetPageLayoutToDefault', { id: start.id }); await c.fresh(); const f = widgetOf(start, 'Fields'); const v = f.configuration.viewId; const read = async () => (await c.read('the view', 'admin', VIEW, { id: v })).data.getView;
      const first = nameAll(await read()); const flat = (x) => x.viewFields.map((y) => ({ viewFieldId: y.id, isVisible: y.isVisible, position: y.position })); const groups = (x) => x.viewFieldGroups.filter((g) => g.isActive).sort((a, b) => a.position - b.position).map((g) => ({ id: g.id, name: g.name, position: g.position, isVisible: g.isVisible, isCollapsedByDefault: g.isCollapsedByDefault, fields: x.viewFields.filter((y) => y.viewFieldGroupId === g.id).sort((a, b) => a.position - b.position).map((y) => ({ viewFieldId: y.id, isVisible: y.isVisible, position: y.position })) }));
      const as1 = groups(first); if (as1.length) {
        await c.write('as it stands', 'admin', upsert, { input: { widgetId: f.id, groups: as1 } });
        await c.write('a group renamed, its first field hidden', 'admin', upsert, { input: { widgetId: f.id, groups: as1.map((g, i) => (i ? g : { ...g, name: 'Renamed', fields: g.fields.map((y, k) => (k ? y : { ...y, isVisible: false })) })) } }); await read();
        await c.write('the last group left out', 'admin', upsert, { input: { widgetId: f.id, groups: as1.slice(0, -1) } }); await read();
      }
      await c.write('a flat list, the first two change places', 'admin', upsert, { input: { widgetId: f.id, fields: flat(first).sort((a, b) => a.position - b.position).map((y, i) => ({ ...y, position: i === 0 ? 1 : i === 1 ? 0 : i })) } }); await read();
      const g = uuid(); await c.write('one group of ours with three fields of the application', 'admin', upsert, { input: { widgetId: f.id, groups: [{ id: g, name: 'Ours', position: 0, isVisible: true, isCollapsedByDefault: false, fields: flat(first).slice(0, 3).map((y, i) => ({ ...y, position: i })) }] } }); await read();
      await c.write('the widget reset', 'admin', 'ResetPageLayoutWidgetToDefault', { id: f.id }); await read(); c.say('stillDifferentFromTheSeed', changesOf(base, await snapshot(), { times: false })?.updated?.filter((x) => /^view/.test(x.kind)) ?? 'nothing');
    });
  } finally { await purge([start.id]); }
};

PARTS['table-widget'] = async () => {
  await listen(); let l = await twoTabs('table'); const viewId = uuid(); const second = tabOf(l, 'Second').id; const upsert = 'UpsertViewWidget';
  const w = widget(second, 'All Pets', 'RECORD_TABLE', grid(6, 0, 6, 12), { configurationType: 'RECORD_TABLE', viewId }, { objectMetadataId: object('pet') }); const V = (n, position, more = {}) => ({ fieldMetadataId: field(`pet.${n}`), isVisible: true, position, size: 150, aggregateOperation: null, ...more });
  await startState();
  await kase('table-widget/own', 'A table on a dashboard, made as the editor makes it: the view, the widget, then the settings of the view', async (c) => {
    await c.write('the view', 'admin', 'CreateView', { input: { id: viewId, name: `${PREFIX} All Pets`, icon: 'IconTable', objectMetadataId: object('pet'), type: 'TABLE_WIDGET', isCompact: false, position: 0, isPrivate: false, shouldHideEmptyGroups: false } });
    await c.write('the widget', 'admin', saveDoc, { id: l.id, input: toInput(l, (x) => { x.tabs[1].widgets.push(w); return x; }) });
    const [gid, f1, f2, s1] = [uuid(), uuid(), uuid(), uuid()]; const cat = JSON.stringify([options['pet.species'][0].value]);
    const whole = { widgetId: w.id, viewFields: [V('name', 0), V('species', 1), V('age', 2, { aggregateOperation: 'AVG' })],
      viewFilterGroups: [{ id: gid, parentViewFilterGroupId: null, logicalOperator: 'OR', positionInViewFilterGroup: null }], viewFilters: [{ id: f1, fieldMetadataId: field('pet.species'), operand: 'IS', value: cat, viewFilterGroupId: gid, positionInViewFilterGroup: 0, subFieldName: null, relationTargetFieldMetadataId: null }, { id: f2, fieldMetadataId: field('pet.age'), operand: 'GREATER_THAN_OR_EQUAL', value: '3', viewFilterGroupId: gid, positionInViewFilterGroup: 1, subFieldName: null, relationTargetFieldMetadataId: null }],
      viewSorts: [{ id: s1, fieldMetadataId: field('pet.age'), direction: 'DESC' }] };
    await c.write('fields, filters, a sort', 'admin', upsert, { input: whole }); await c.write('the same again', 'admin', upsert, { input: whole }); await c.read('the view', 'admin', VIEW, { id: viewId });
    await c.write('a column hidden, wider and elsewhere; one not named', 'admin', upsert, { input: { widgetId: w.id, viewFields: [V('name', 0, { size: 240 }), V('species', 2, { isVisible: false })] } });
    await c.write('one filter left, changed; no groups; no sorts', 'admin', upsert, { input: { widgetId: w.id, viewFilterGroups: [], viewFilters: [{ ...whole.viewFilters[1], value: '5', viewFilterGroupId: null, positionInViewFilterGroup: null }], viewSorts: [] } }); await c.read('the view', 'admin', VIEW, { id: viewId });
    await c.write('only the settings: a board by species', 'admin', upsert, { input: { widgetId: w.id, view: { type: 'KANBAN_WIDGET', mainGroupByFieldMetadataId: field('pet.species'), shouldHideEmptyGroups: true, kanbanColumnWidth: 220 } } }); await c.read('the view', 'admin', VIEW, { id: viewId });
    await c.write('back to a table', 'admin', upsert, { input: { widgetId: w.id, view: { type: 'TABLE_WIDGET', mainGroupByFieldMetadataId: null, shouldHideEmptyGroups: false } } });
    await c.write('a calendar by birthday', 'admin', upsert, { input: { widgetId: w.id, view: { type: 'CALENDAR_WIDGET', calendarLayout: 'MONTH', calendarFieldMetadataId: field('pet.birthday') } } }); await c.write('nothing', 'admin', upsert, { input: { widgetId: w.id } });
    await c.write('the name of the widget', 'admin', saveDoc, { id: l.id, input: toInput(await readLayout(l.id), (x) => { widgetOf(x, 'All Pets').title = 'Our pets'; return x; }) });
  });
  await kase('table-widget/refusals', 'Inputs that do not fit', async (c) => {
    const go = (label, input) => c.write(label, 'admin', upsert, { input: { widgetId: w.id, ...input } });
    await c.write('a widget of another type', 'admin', upsert, { input: { widgetId: widgetOf(l, 'Bars').id, viewFields: [] } }); await go('the type of a page view', { view: { type: 'TABLE' } }); await go('grouped by a text', { view: { type: 'KANBAN_WIDGET', mainGroupByFieldMetadataId: field('pet.name') } }); await go('a board without a group', { view: { type: 'KANBAN_WIDGET', mainGroupByFieldMetadataId: null } }); await go('a calendar without a date', { view: { type: 'CALENDAR_WIDGET', calendarFieldMetadataId: null } });
    await go('a field of another object', { viewFields: [{ fieldMetadataId: field('company.name'), isVisible: true, position: 0 }] }); await go('no field', { viewFields: [{ isVisible: true, position: 0 }] }); await go('the name hidden', { viewFields: [V('name', 0, { isVisible: false })] }); await go('another in front of the name', { viewFields: [V('species', -1)] });
    await go('a filter without a value', { viewFilters: [{ fieldMetadataId: field('pet.age'), operand: 'IS', value: '' }] }); await go('a filter in a group that does not exist', { viewFilters: [{ fieldMetadataId: field('pet.age'), operand: 'IS_EMPTY', value: '', viewFilterGroupId: uuid() }] }); await go('a filter of another object', { viewFilters: [{ fieldMetadataId: field('company.name'), operand: 'IS_EMPTY', value: '' }] }); await go('two sorts of one field', { viewSorts: [{ fieldMetadataId: field('pet.age') }, { fieldMetadataId: field('pet.age'), direction: 'DESC' }] });
  });
  await kase('table-widget/gone', 'The widget is left out: the view stays or goes', async (c) => {
    l = await readLayout(l.id); await c.write('left out of a save', 'admin', saveDoc, { id: l.id, input: toInput(l, (x) => { x.tabs[1].widgets = x.tabs[1].widgets.filter((y) => y.type !== 'RECORD_TABLE'); return x; }) }); await c.read('the view then', 'admin', VIEW, { id: viewId });
    l = await readLayout(l.id); await quietly(saveDoc, { id: l.id, input: toInput(l, (x) => { x.tabs[1].widgets.push({ ...w, id: uuid() }); return x; }) }); await c.fresh(); l = await readLayout(l.id);
    await c.write('the view destroyed first, as the editor does', 'admin', 'DestroyView', { id: viewId }); await c.read('the widget then', 'admin', FIND, { id: l.id }); await c.write('and the widget left out', 'admin', saveDoc, { id: l.id, input: toInput(await readLayout(l.id), (x) => { x.tabs[1].widgets = x.tabs[1].widgets.filter((y) => y.type !== 'RECORD_TABLE'); return x; }) });
  });
  await purge();
};

// ---- 7. the creation form -----------------------------------------------------------------------------------------------------------------------------

/** The settings of the creation form send `updatePageLayoutWidget`, one request a widget, side by side. */
PARTS.form = async () => {
  const start = await standard('company', 'RECORD_FORM'); await purge([start.id]); const base = await snapshot(); await listen(); await startState(); const doc = 'UpdatePageLayoutWidget';
  const list = [...start.tabs[0].widgets].sort((a, b) => a.position.index - b.position.index); const place = (w, index) => ({ position: { layoutMode: 'VERTICAL_LIST', index } });
  for (const w of list) nameId(w.id, `the form field of ${w.configuration.fieldMetadataId}`);
  await kase('form/settings', 'A field of the form hidden, shown again, two fields change places', async (c) => {
    await c.write('hidden', 'admin', doc, { id: list[2].id, input: { isActive: false } }); await c.write('hidden again', 'admin', doc, { id: list[2].id, input: { isActive: false } }); await c.write('shown', 'admin', doc, { id: list[2].id, input: { isActive: true } });
    await c.write('one place down', 'admin', doc, { id: list[1].id, input: place(list[1], 2) }); await c.write('the other one up', 'admin', doc, { id: list[2].id, input: place(list[2], 1) }); await c.write('and back', 'admin', doc, { id: list[1].id, input: place(list[1], 1) });
    await c.write('hidden and moved at once', 'admin', doc, { id: list[3].id, input: { isActive: false, ...place(list[3], 9) } }); await c.read('what the page reads', 'admin', FIND, { id: start.id }); await c.write('the form reset', 'admin', 'ResetPageLayoutToDefault', { id: start.id });
  });
  await kase('form/side-by-side', 'Five requests sent at once, as the page sends them', async (c) => {
    const session = await as('admin'); const answers = await Promise.all([0, 1, 2, 3, 4].map((i) => ask(session, DOCS[doc].query, { id: list[i].id, input: place(list[i], 4 - i) }, META).then((d) => d.updatePageLayoutWidget.position, (e) => e.message)));
    c.say('answers', answers); await c.read('what the page reads', 'admin', FIND, { id: start.id }); c.say('rows', changesOf(base, await snapshot())); await c.fresh(); await c.write('the form reset', 'admin', 'ResetPageLayoutToDefault', { id: start.id });
  });
 
};

// ---- 8. who may -----------------------------------------------------------------------------------------------------------------------------------------

/** What does not write when it is let through: names nothing, or is refused for its text. */
const harmless = (id) => [['createPageLayout', 'CreatePageLayout', { input: { name: '' } }], ...EVERY(id),
  ['duplicateDashboard', 'DuplicateDashboard', { id }], ['createCommandMenuItem', 'mutation C($input: CreateCommandMenuItemInput!) { createCommandMenuItem(input: $input) { id } }', { input: { engineComponentKey: 'NAVIGATION', label: 'x', availabilityObjectMetadataId: id, frontComponentId: id } }],
  ['updateCommandMenuItem', 'UpdateCommandMenuItem', { input: { id, label: 'x' } }], ['resetCommandMenuItem', 'ResetCommandMenuItem', { id }], ['deleteCommandMenuItem', 'mutation D($id: UUID!) { deleteCommandMenuItem(id: $id) { id } }', { id }],
  ['getPageLayout', 'FindOnePageLayout', { id }], ['getPageLayouts', 'query P { getPageLayouts(pageLayoutType: STANDALONE_PAGE) { id } }', {}]];

PARTS.callers = async () => {
  await listen(); await startState();
  for (const caller of ['member', 'guest', 'demo', 'impersonate', null]) await kase(`callers/${caller ?? 'nobody'}`, `Every mutation asked by ${caller ?? 'nobody'}`, async (c) => { for (const [name, doc, variables] of harmless(uuid())) await c.write(name, caller, doc, variables, { quiet: 0 }); });
  await kase('callers/key', 'A layout made, saved, changed, reset and destroyed by an API key', async (c) => {
    const l = (await c.write('createPageLayout', 'key', 'CreatePageLayout', { input: { name: `${PREFIX} of the key`, type: 'DASHBOARD' } })).data?.createPageLayout; if (!l) return;
    const t = (await c.write('createPageLayoutTab', 'key', 'CreatePageLayoutTab', { input: { title: 'One', pageLayoutId: l.id } })).data.createPageLayoutTab; const frame = iframe(t.id, 'Frame', grid(0, 0)); delete frame.id;
    const w = (await c.write('createPageLayoutWidget', 'key', 'CreatePageLayoutWidget', { input: frame })).data.createPageLayoutWidget; await c.write('updatePageLayoutWidget', 'key', 'UpdatePageLayoutWidget', { id: w.id, input: { position: grid(1, 1) } });
    await c.write('updatePageLayoutWithTabsAndWidgets', 'key', saveDoc, { id: l.id, input: toInput(await readLayout(l.id), (x) => { x.tabs[0].title = 'Two'; return x; }) }); await c.write('resetPageLayoutToDefault', 'key', 'ResetPageLayoutToDefault', { id: l.id }); await c.write('destroyPageLayout', 'key', 'DestroyPageLayout', { id: l.id });
  });
  await purge();
};

/** One right at a time: a role without any, given one permission flag after the other, asked with a key of that role. */
PARTS.rights = async () => {
  const people = (name, variables) => quietly(PEOPLE_DOCS[name].query, variables); const label = `${PREFIX} rights`;
  for (const k of (await quietly('query K { apiKeys { id name revokedAt } }', {})).apiKeys.filter((x) => x.name === label && !x.revokedAt)) await people('RevokeApiKey', { input: { id: k.id } });
  for (const r of (await quietly('query R { getRoles { id label } }', {})).getRoles.filter((x) => x.label === label)) await people('DeleteOneRole', { roleId: r.id });
  const no = { canUpdateAllSettings: false, canAccessAllTools: false, canReadAllObjectRecords: false, canUpdateAllObjectRecords: false, canSoftDeleteAllObjectRecords: false, canDestroyAllObjectRecords: false, canBeAssignedToUsers: true, canBeAssignedToAgents: false, canBeAssignedToApiKeys: true };
  const role = (await people('CreateOneRole', { createRoleInput: { label, description: 'Made by eck/corpus/tools/layout-writes-observe.mjs', icon: 'IconEye', ...no } })).createOneRole.id; const expiresAt = new Date(Date.now() + 86400000).toISOString();
  const key = (await people('CreateApiKey', { input: { name: label, expiresAt, roleId: role } })).createApiKey.id;
  try {
    const { token } = (await people('GenerateApiKeyToken', { apiKeyId: key, expiresAt })).generateApiKeyToken; registerSecret(token); const session = { bearer: token };
    const flags = (await quietly('query F { getPermissionFlags { key permissionType } }', {})).getPermissionFlags; const probes = harmless(uuid()); const opened = Object.fromEntries(probes.map(([n]) => [n, []])); const refusals = {}; const answersWith = {};
    const round = async (name) => { for (const [n, doc, variables] of probes) {
      const r = await fetchOnce(session, doc, variables); const e = r.errors?.[0]; if (e?.extensions?.subCode === 'PERMISSION_DENIED') refusals[JSON.stringify({ message: e.message, extensions: e.extensions })] = [...new Set([...(refusals[JSON.stringify({ message: e.message, extensions: e.extensions })] ?? []), n])]; else { opened[n].push(name); answersWith[n] ??= e ? `${e.extensions?.code}: ${e.message}` : 'data'; } } };
    await round('(none)');
    for (const f of flags) { await people('UpsertPermissionFlags', { upsertPermissionFlagsInput: { roleId: role, permissionFlagKeys: [f.key] } }); await round(f.key); }
    await people('UpsertPermissionFlags', { upsertPermissionFlagsInput: { roleId: role, permissionFlagKeys: [] } });
    const update = (more) => people('UpdateOneRole', { updateRoleInput: { id: role, update: { ...no, ...more } } });
    await update({ canUpdateAllSettings: true }); await round('(canUpdateAllSettings)'); await update({ canAccessAllTools: true }); await round('(canAccessAllTools)'); await update({ canReadAllObjectRecords: true, canUpdateAllObjectRecords: true, canSoftDeleteAllObjectRecords: true, canDestroyAllObjectRecords: true }); await round('(every record)');
    writeJson('flags', { about: 'One role, its rights varied: what opens each root to a key of that role. The requests name nothing that exists, so what is let through is refused for that.', askedWith: ['(none)', ...flags.map((f) => f.key), '(canUpdateAllSettings)', '(canAccessAllTools)', '(every record)'], openedBy: opened, whatThenIsAnswered: answersWith, refusals });
    for (const [n, o] of Object.entries(opened)) console.log(`  ${n}\t${o.length > 25 ? 'everybody' : o.join(',') || 'nothing'}`);
  } finally { await people('RevokeApiKey', { input: { id: key } }); await people('DeleteOneRole', { roleId: role }); }
};
const fetchOnce = async (session, doc, variables) => {
  for (let attempt = 0; ; attempt++) { try { return (await gql(session, DOCS[doc]?.query ?? doc, variables, META)).json; } catch (e) { if (!(e instanceof Slow) || attempt >= 6) throw e; await new Promise((r) => { setTimeout(r, 15000); }); } }
};

Object.assign(PARTS, dashboardParts({ PREFIX, grid, at, iframe, text, count, bar, tab, widget, tabOf, widgetOf, standard, purge, putBack, customApplication: 'c2a8c66c-6085-41e3-a809-38b0d6dc515a' }));

// ---- two runs side by side --------------------------------------------------------------------------------------------------------------------------------

const compareRuns = (a, b) => {
  const plain = (s) => s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, '<id>').replace(/\d{4}-\d\d-\d\d[T ][\d:.]+(Z|\+00(:00)?)?/g, '<time>');
  const rows = (r) => (r && typeof r === 'object' ? Object.fromEntries(Object.entries(r).map(([k, v]) => [k, v.map((x) => plain(typeof x === 'string' ? x : JSON.stringify([x.kind, x.name, x.changes ?? Object.keys(x.row ?? {}).length]))).sort()])) : r);
  // the rows of one frame, and frames of different collections that left together, come in any order
  const events = (f) => (f && typeof f === 'object' ? Object.fromEntries(Object.entries(f).filter(([k]) => k !== 'late' && k !== 'atFirst').map(([k, v]) => [k, v.sameAs ? 'the same' : v.frames.flat().map((e) => plain(`${e.type} ${e.metadataName} ${e.properties?.updatedFields ?? ''}`)).sort()])) : f && 'none');
  const digest = (s) => ({ status: s.response?.status, errors: s.response?.body?.errors && plain(JSON.stringify(s.response.body.errors.map((e) => [e.message, e.extensions?.code, e.extensions?.subCode]))), rows: rows(s.rows), hashes: s.hashesMoved, events: events(s.frames) });
  const list = (d) => fs.readdirSync(d, { withFileTypes: true }).filter((e) => e.isDirectory() && !e.name.startsWith('.')).flatMap((e) => fs.readdirSync(path.join(d, e.name)).filter((f) => f.endsWith('.json') && f !== 'left.json').map((f) => `${e.name}/${f}`));
  const [la, lb] = [list(a), new Set(list(b))]; const both = la.filter((x) => lb.has(x)); let differ = 0;
  for (const f of both) {
    const [x, y] = [a, b].map((d) => new Map((JSON.parse(fs.readFileSync(path.join(d, f), 'utf8')).steps ?? []).map((s, i, all) => [`${s.step}${all.slice(0, i).some((o) => o.step === s.step) ? ` #${i}` : ''}`, digest(s)])));
    for (const step of new Set([...x.keys(), ...y.keys()])) {
      if (!x.has(step) || !y.has(step)) { differ += 1; console.log(`${f} [${step}] only in the ${x.has(step) ? 'first' : 'second'}`); continue; }
      for (const k of Object.keys(x.get(step))) { const [p, q] = [x, y].map((m) => JSON.stringify(m.get(step)[k])); if (p !== q) { differ += 1; console.log(`${f} [${step}] ${k}\n  - ${p?.slice(0, 300)}\n  + ${q?.slice(0, 300)}`); } }
    }
  }
  console.log(`${both.length} cases in both, ${differ} differences; only in one: ${[...la.filter((x) => !lb.has(x)), ...[...lb].filter((x) => !la.includes(x))].join(', ') || 'none'}`);
};

if (args[0] === '--compare') compareRuns(args[1], args[2]);
else {
  const dir = flag('out', '/out'); const wanted = flag('part', ''); setOut(dir); setKey(flag('key-file')); setRows(flag('rows', 'yes') !== 'no');
  const all = wanted === 'all'; const list = all ? Object.keys(PARTS).filter((p) => p !== 'mend') : wanted.split(',');
  for (const p of list) if (!PARTS[p]) throw new Error(`no part ${p}: ${Object.keys(PARTS).join(', ')}`);
  process.on('SIGTERM', async () => { setTimeout(() => process.exit(143), 8000); deaf(); await closeSessions(); process.exit(143); });
  fs.mkdirSync(path.join(dir, '.done'), { recursive: true }); writeMadeDocuments(dir); await load(); let failed = 0;
  for (const p of list) {
    const mark = path.join(dir, '.done', p); if (all && fs.existsSync(mark)) { console.log(`${p}: done before`); continue; }
    fs.rmSync(mark, { force: true }); console.log(`${p} (${new Date().toISOString()})`); setPart(p); await purge(); const base = await snapshot();
    try { await PARTS[p](); fs.writeFileSync(mark, ''); } catch (e) { failed += 1; console.log(`  FAILED ${p}: ${e.stack}${e.cause ? `\n  ${e.cause.stack}` : ''}`); }
    deaf(); await purge(); await leftover(base); await closeSessions();
  }
  process.exit(failed > 0 ? 1 : 0);
}
