// UI recipes shared by the sessions. Positions are those of Twenty v2.59 in a
// 1500 x 950 window; a recipe that cannot find what it clicks throws, so a
// re-recording after an upstream update fails loudly instead of recording the wrong thing.
import { sleep } from './lib.mjs';

/** Click an item of the left navigation (nth: which one, counted from the top, when a label occurs twice). */
export const nav = async (b, label, { nth = 0 } = {}) => {
  await b.click(label, { maxX: 220, minY: 90, byY: true, nth });
  await sleep(700);
  await b.settle({ quiet: 1200 });
};

/** Wait until the table or board has rows, then let the aggregates and event-stream calls finish. */
export const settled = async (b, ms = 800) => { await sleep(ms); await b.settle({ quiet: 1200 }); };

/** Scrolls the table's own scroll container with the mouse wheel, so that further pages are fetched. */
export const scrollDown = async (b, { steps = 16, deltaY = 500, pause = 350 } = {}) => {
  for (let i = 0; i < steps; i++) { await b.wheel(800, 500, deltaY); await sleep(pause); }
  await b.settle({ quiet: 1200 });
};
export const scrollUp = async (b, { steps = 16, deltaY = 500, pause = 150 } = {}) => {
  for (let i = 0; i < steps; i++) { await b.wheel(800, 500, -deltaY); await sleep(pause); }
  await b.settle({ quiet: 1200 });
};

/** The open dropdown: Twenty renders each one into a portal element directly under <body> whose id starts
 *  with "_r_" (a role=dialog for Sort, a role=listbox for Filter and Options); the last one is the top-most. */
export const DROP = { within: "[...document.body.children].filter((e) => /^_r_/.test(e.id) && e.querySelector('*')).pop()" };
export const TOOLBAR = { minY: 90, maxY: 130, minX: 1300 };
const CHIPS = { minY: 130, maxY: 160 };

/** Sort: pick a field in the Sort menu (ascending), then toggle the chip to descending, then back to the table's own order. */
export const sortAscThenDesc = async (b, field, onAsc, onDesc) => {
  await b.click('Sort', TOOLBAR); await sleep(600);
  await b.click(field, { ...DROP, minY: 200 });
  await settled(b);
  if (onAsc) await onAsc();
  await toggleChip(b); // a plain field: the chip toggles the direction
  await sleep(600);
  if (await b.has('Descending', { ...DROP })) {
    // a composite field (Name): the chip opens a menu with the direction and the sub-field
    await b.click('Descending', { ...DROP });
    await settled(b);
    if (await b.has('Last name', { ...DROP })) { await b.click('Last name', { ...DROP }); await settled(b); }
    await b.escape(); await sleep(400);
  }
  await settled(b);
  if (onDesc) await onDesc();
  await resetView(b);
};

/** The first chip of the chip bar (a sort or a filter): click its label, which for a sort toggles the direction. */
export const toggleChip = async (b) => {
  const x = await b.find("(e) => (e.getAttribute('data-testid') || '').startsWith('remove-icon-')", { ...CHIPS });
  if (!x) throw new Error('no chip in the chip bar');
  const chip = await b.evaluate(`(() => { const e = [...document.querySelectorAll('[data-testid^="remove-icon-"]')][0]; const r = e.parentElement.getBoundingClientRect(); return { x: r.x + 12, y: r.y + r.height / 2 }; })()`);
  await b.clickAt(chip.x, chip.y);
};

export const resetView = async (b) => {
  await b.click('Reset', CHIPS);
  await settled(b);
};

/** Options > Fields: the row's eye icon at its right edge appears on hover (its x moves when the list has a scrollbar). */
const clickRowEye = async (b, label) => {
  const row = await b.find(`(e) => e.children.length <= 3 && (e.innerText || '').trim() === ${JSON.stringify(label)}`, { ...DROP, minY: 160 });
  if (!row) throw new Error(`fields panel: no row ${label}`);
  await b.hover(row.x + 60, row.y); await sleep(400);
  const eye = await b.find(`(e) => e.tagName === 'svg' && Math.abs(e.getBoundingClientRect().y + e.getBoundingClientRect().height / 2 - ${row.y}) < 8 && e.getBoundingClientRect().x > ${row.x + 50}`, { ...DROP, byY: false, nth: 0 });
  if (!eye) throw new Error(`fields panel: no eye icon on the row ${label}`);
  await b.clickAt(eye.x, eye.y);
  await settled(b, 600);
};

export const openFieldsPanel = async (b) => {
  await b.click('Options', TOOLBAR); await sleep(600);
  await b.click('Fields', { ...DROP, minY: 200, maxY: 320 }); await sleep(700);
};
export const hideField = async (b, label) => clickRowEye(b, label); // in the visible list
export const openHiddenFields = async (b) => { await b.click('Hidden Fields', { ...DROP, minY: 300 }); await sleep(700); };
export const showField = async (b, label) => clickRowEye(b, label); // in the hidden list
export const back = async (b) => { await b.clickAt(1307, 145); await sleep(600); };
export const closePanels = async (b) => { await b.escape(); await sleep(300); await b.escape(); await sleep(300); };

/** The recipes of filters; `Filter` opens the field list, `Add filter` does the same once a chip exists. */
export const openFilterMenu = async (b) => {
  if (await b.has('Add filter', CHIPS)) await b.click('Add filter', CHIPS);
  else await b.click('Filter', TOOLBAR);
  await sleep(700);
};
export const filterText = async (b, field, text) => {
  await openFilterMenu(b);
  await b.click(field, { ...DROP, minY: 160 });
  await sleep(500);
  await b.typeSlowly(text);
  await settled(b, 800);
  await b.escape(); await sleep(400);
};

/** Options > Group > Group by > <field>: regroups a board (the choice closes the menu, so each call starts at Options). */
export const setGroupBy = async (b, field) => {
  await b.click('Options', TOOLBAR); await sleep(600);
  await b.click('Group', { ...DROP, minY: 200, maxY: 320 }); await sleep(700);
  await b.click('Group by', { ...DROP, minY: 160, maxY: 210 }); await sleep(700);
  await b.click(field, { ...DROP, minY: 200 });
  await settled(b, 2000);
  await b.escape(); await sleep(400);
  if (await b.has('Options', TOOLBAR) && await b.find("(e) => (e.getAttribute('role') || '') === 'listbox' || (e.getAttribute('role') || '') === 'dialog'")) { await b.escape(); await sleep(300); }
};
