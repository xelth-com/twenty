import { sleep } from '../lib.mjs';
import { nav, settled, scrollDown, scrollUp, sortAscThenDesc, openFieldsPanel, hideField, openHiddenFields, showField, back, closePanels } from '../ui.mjs';

export const title = 'Table views: People and Companies - second page, two sort columns both ways, show and hide a column';

// For each table: the sort fields (two different columns), the column to hide, the hidden column to show.
const TABLES = [
  { label: 'People', sorts: ['Name', 'Linkedin'], hide: 'Linkedin', show: 'Intro' },
  { label: 'Companies', sorts: ['Name', 'Domain Name'], hide: 'Address', show: 'Employees' },
];

export default async ({ b, step }) => {
  await b.settle({ quiet: 1500 });
  for (const t of TABLES) {
    step(`Left navigation: ${t.label}`);
    await nav(b, t.label);
    await settled(b, 1500);

    step(`${t.label}: scroll the table down with the mouse wheel until further pages have loaded, then back to the top`);
    await scrollDown(b);
    await scrollUp(b);

    for (const field of t.sorts) {
      step(`${t.label}: Sort > ${field} (ascending), then click the sort chip (descending), then Reset`);
      await sortAscThenDesc(b, field);
    }

    step(`${t.label}: Options > Fields > hide "${t.hide}"`);
    await openFieldsPanel(b);
    await hideField(b, t.hide);
    step(`${t.label}: Hidden Fields > show "${t.show}"`);
    await openHiddenFields(b);
    await showField(b, t.show);
    // Put the view back as it was: hide what was shown, show what was hidden.
    step(`${t.label}: undo - hide "${t.show}" again, show "${t.hide}" again (the view is left as found)`);
    await back(b);
    await hideField(b, t.show);
    await openHiddenFields(b);
    await showField(b, t.hide);
    await closePanels(b);
    await sleep(800); await b.settle({ quiet: 1500 });
  }
};
