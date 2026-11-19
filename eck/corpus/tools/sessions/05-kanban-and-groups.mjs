import { sleep } from '../lib.mjs';
import { nav, settled, setGroupBy } from '../ui.mjs';

export const title = 'Kanban and groups: Opportunities as a board, switch the grouping field, a view with footer aggregates';

export default async ({ b, step }) => {
  await b.settle({ quiet: 1500 });

  step('Left navigation: Opportunities (its default view, "By Stage", is a board)');
  await nav(b, 'Opportunities');
  await settled(b, 2000);

  step('Opportunities: scroll the first board column with the mouse wheel, and back');
  for (let i = 0; i < 8; i++) { await b.wheel(330, 600, 500); await sleep(400); }
  await b.settle({ quiet: 1500 });
  for (let i = 0; i < 8; i++) { await b.wheel(330, 600, -500); await sleep(200); }
  await b.settle({ quiet: 1000 });

  step('Opportunities: Options > Group > Group by > Owner (the board regroups)');
  await setGroupBy(b, 'Owner');

  step('Opportunities: Options > Group > Group by > Point of Contact');
  await setGroupBy(b, 'Point of Contact');

  step('Opportunities: Options > Group > Group by > Stage again (the view is left as found)');
  await setGroupBy(b, 'Stage');

  step('Left navigation: People - the "All People" table view carries aggregates in its footer (Unique of Emails, Empty of Phones, ...); nothing is added');
  await nav(b, 'People');
  await settled(b, 2500);
  step('Left navigation: Companies - its footer shows "Count all"');
  await nav(b, 'Companies');
  await settled(b, 2500);
};
