// WP-064 stage 2b-4: what the browser run of view editing reads from the SCREEN and how it drives the stock frontend 2.59.3 (a 1500 x 950 window,
// the toolbar at the top: title and view picker on the left, Filter / Sort / Options on the right). Every reader returns what a user sees.
import { sleep } from './lib.mjs';

export const TOOLBAR = { minY: 50, maxY: 90, minX: 1300 };
const TITLE = { maxX: 440, minY: 50, maxY: 90 };

/** The visible text leaves inside a rectangle, left to right, top to bottom: [[x, y, text]]. */
export const leaves = (b, { x0, x1, y0, y1, maxHeight = 30 }) => b.evaluate(`(() => {
  const r = [];
  for (const e of document.querySelectorAll('*')) {
    const q = e.getBoundingClientRect();
    if (q.width === 0 || q.height === 0 || q.height > ${maxHeight} || q.x < ${x0} || q.x > ${x1} || q.y < ${y0} || q.y > ${y1}) continue;
    if (e.children.length > 0) continue;
    const t = (e.innerText || '').trim();
    if (t) r.push([Math.round(q.x), Math.round(q.y), t]);
  }
  return r.sort((p, s) => p[1] - s[1] || p[0] - s[0]);
})()`);

export const closePopups = async (b) => {
  await b.escape(); await sleep(250); await b.escape(); await sleep(250);
  // the "Create view" panel is not closed by Escape: its own x is
  if (await b.has('Create view', { maxX: 330, minY: 80, maxY: 120 })) { await b.clickAt(250, 105); await sleep(400); }
};

/** The name of the view in the toolbar. */
export const viewTitle = async (b) => (await leaves(b, { x0: 250, x1: 440, y0: 55, y1: 80 }))[0]?.[2] ?? null;

/** Opens the view picker (the toolbar's title) and returns the names it lists; leaves it open. */
export const openPicker = async (b) => {
  let items = [];
  for (let attempt = 0; attempt < 4; attempt++) { // a click that lands while the page is still settling opens nothing: try again
    await closePopups(b);
    await sleep(500 * attempt);
    const t = await viewTitle(b);
    if (t) { await b.click(t, TITLE); await sleep(900); }
    items = await pickerItems(b);
    if (items.includes('Add view')) return items;
  }
  return items;
};
export const pickerItems = async (b) => (await b.evaluate(`(() => [...document.querySelectorAll('button')].filter((e) => { const q = e.getBoundingClientRect(); return q.x > 230 && q.x < 250 && q.width > 150 && q.width < 260 && q.y > 85 && q.y < 700 && (e.innerText || '').trim(); }).map((e) => (e.innerText || '').trim()))()`));

/** The views a session lists in its picker (closed again). */
export const viewList = async (b) => { const l = await openPicker(b); await closePopups(b); return l.filter((x) => x !== 'Add view'); };

/** Picks a view in the open or closed picker by its name. */
export const selectView = async (b, name) => {
  const l = await openPicker(b);
  if (!l.includes(name)) throw new Error(`selectView: ${JSON.stringify(name)} is not in ${JSON.stringify(l)}`);
  const row = await b.find(`(e) => e.tagName === 'BUTTON' && (e.innerText || '').trim() === ${JSON.stringify(name)} && e.getBoundingClientRect().x < 250`, { maxX: 300, minY: 85 });
  await b.clickAt(row.x, row.y); await sleep(1500); await b.settle({ quiet: 1500, timeout: 30000 });
};

/** The columns of a table, in the order on the screen. A wide window is needed to render them all (see `wide`). */
export const columns = async (b) => (await leaves(b, { x0: 262, x1: 4000, y0: 92, y1: 116 })).map((l) => l[2]);

/** The groups of a board, in the order on the screen. */
// v2.74.0 puts the figure of a group ("16.4m", "0") beside its name
const isFigure = (t) => /^[\d.,]+[kmb]?$/i.test(t);
export const groupsOnScreen = async (b) => (await leaves(b, { x0: 230, x1: 4000, y0: 92, y1: 112 })).map((l) => l[2]).filter((t) => t !== '-' && t !== 'New group' && !isFigure(t));

/** The chips of the filter and sort bar (the row under the toolbar), left to right. */
export const chips = async (b) => (await leaves(b, { x0: 230, x1: 1500, y0: 90, y1: 120 })).map((l) => l[2]);
