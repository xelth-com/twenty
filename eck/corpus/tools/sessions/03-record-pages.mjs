import { sleep } from '../lib.mjs';
import { nav, settled } from '../ui.mjs';

export const title = 'Record pages: three people and three companies, every tab of each';

// Which rows of the list to open (0 = first row); spread out so the three pages differ.
const ROWS = [0, 7, 19];
const KINDS = [
  { label: 'People', object: 'person' },
  { label: 'Companies', object: 'company' },
];

export default async ({ b, step }) => {
  await b.settle({ quiet: 1500 });
  for (const kind of KINDS) {
    step(`Left navigation: ${kind.label}`);
    await nav(b, kind.label);
    await settled(b, 1500);
    const hrefs = JSON.parse(await b.evaluate(`JSON.stringify([...new Set([...document.querySelectorAll('a')].map((a) => a.getAttribute('href')).filter((h) => h && h.startsWith('/object/${kind.object}/')))])`));
    if (hrefs.length <= Math.max(...ROWS)) throw new Error(`${kind.label}: only ${hrefs.length} record links in the table`);
    for (const row of ROWS) {
      const href = hrefs[row];
      step(`${kind.label}: open the record in row ${row + 1} of the list (${href.split('?')[0]})`);
      // The row's own link, followed as a click on a link is: through the app's router, without a page load.
      await b.spaGoto(href);
      await settled(b, 1500);
      const tabs = await b.evaluate(`[...document.querySelectorAll('[data-testid^="tab-"]')].map((t) => (t.innerText || '').trim())`);
      if (tabs.length < 6) throw new Error(`${kind.label} row ${row + 1}: only the tabs ${JSON.stringify(tabs)}`);
      step(`  tabs of the page, left to right: ${tabs.join(', ')}`);
      for (const name of tabs) {
        await b.click(name, { minY: 90, maxY: 130, minX: 570 }); // the tab bar, right of the field column
        await sleep(700);
        await b.settle({ quiet: 1200 });
        await sleep(500);
      }
      step('  (every tab opened once)');
      // Back to the list through the navigation, as a user does.
      await nav(b, kind.label);
      await settled(b, 800);
    }
  }
};
