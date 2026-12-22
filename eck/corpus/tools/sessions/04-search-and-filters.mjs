import { sleep } from '../lib.mjs';
import { SEARCH, nav, settled, resetView, openFilterMenu, filterText, DROP, DY } from '../ui.mjs';

export const title = 'Search and filters: global search (three terms); People filters - text, date, relation, combined';

const SEARCH_TERMS = ['smith', 'google', 'enterprise'];

const yesterday = () => {
  const d = new Date(Date.now() - 24 * 3600 * 1000);
  const p = (n) => String(n).padStart(2, '0');
  return `${p(d.getMonth() + 1)}/${p(d.getDate())}/${d.getFullYear()}`;
};

export default async ({ b, step }) => {
  await b.settle({ quiet: 1500 });

  step('Open the search (at the top of the left navigation)');
  await b.clickAt(...SEARCH);
  await sleep(1000); await b.settle({ quiet: 1200 });
  if ((await b.evaluate('document.activeElement.tagName')) !== 'INPUT') throw new Error('the search panel did not open');
  for (const term of SEARCH_TERMS) {
    step(`Global search: type "${term}", wait for the results, clear the field`);
    await b.typeSlowly(term, 90);
    await sleep(1000); await b.settle({ quiet: 1500 });
    for (let i = 0; i < term.length + 2; i++) await b.press('Backspace', { vk: 8 });
    await sleep(500); await b.settle({ quiet: 1000 });
  }
  step('Close the search panel (Escape)');
  await b.escape(); await sleep(500);
  await b.settle({ quiet: 1000 });

  step('Left navigation: People');
  await nav(b, 'People');
  await settled(b, 1500);

  step('People: text filter - Filter > Name, type "Smith"; then Reset');
  await filterText(b, 'Name', 'Smith');
  await resetView(b);

  step("People: date filter - Filter > Creation date, type yesterday's date into the date field; then Reset");
  await openFilterMenu(b);
  await b.click('Creation date', { ...DROP, minY: 160 + DY });
  await sleep(800);
  const dateField = await b.find(`(e) => e.tagName === 'INPUT' && /\\d\\d\\/\\d\\d\\/\\d{4}/.test(e.value)`, { minX: 1000 });
  if (!dateField) throw new Error('date filter: no date input');
  await b.clickAt(dateField.x, dateField.y);
  for (let i = 0; i < 12; i++) await b.press('Backspace', { vk: 8 });
  await b.typeSlowly(yesterday(), 80);
  await b.enter();
  await settled(b, 1000);
  await b.escape(); await sleep(400);
  await resetView(b);

  step('People: relation filter - Filter > Company, search "Google", pick Google; then Reset');
  await openFilterMenu(b);
  await b.click('Company', { ...DROP, minY: 160 + DY });
  await sleep(900);
  await b.typeSlowly('Google', 80);
  await settled(b, 1200);
  await b.click('Google', { ...DROP, minY: 220 + DY });
  await settled(b, 1000);
  await b.escape(); await sleep(400);
  await resetView(b);

  step('People: combined filter - Name contains "an" and Job Title contains "engineer"; then Reset');
  await filterText(b, 'Name', 'an');
  await filterText(b, 'Job Title', 'engineer');
  await sleep(800); await b.settle({ quiet: 1200 });
  await resetView(b);
};
