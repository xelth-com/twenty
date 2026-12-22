import { sleep } from '../lib.mjs';
import { GEAR, HOME, INBOX, nav } from '../ui.mjs';

export const title = 'Navigation: sign in, every item of the left navigation once, the settings home';

export default async ({ b, step }) => {
  await sleep(2000);
  await b.settle({ quiet: 1500 });

  // The left navigation, top to bottom. A folder (Workflows, Campaigns) opens on click, goes to its
  // first child, and shows its children; the second child is then clicked separately.
  const items = [
    ['Warehouse'], ['Companies'], ['All devices'], ['People'], ['Opportunities'], ['Tasks'], ['Notes'], ['Dashboards'],
    ['Workflows', 'folder: opens its first child, "Workflows", and shows the children'], ['Workflow Runs', 'second child of the folder'],
    ['Campaigns', 'folder: opens its first child, "Campaigns", and shows the children'], ['Lists', 'second child of the folder'],
    ['Pets'], ['Survey results'], ['Employment Histories'], ['Pet Care Agreements'], ['Star History'], ['Eck probes'], ['Eck probe reqs'],
  ];
  // a release may rename an item (v2.65.1 shows the folder "Workflows" as "Automations"): the label that is there is clicked, and the README says which
  const RENAMED = { Workflows: 'Automations' };
  for (const [label0, note] of items) {
    const label = !(await b.has(label0, { maxX: 220, minY: 90 })) && RENAMED[label0] ? RENAMED[label0] : label0;
    step(`Left navigation: ${label}${label !== label0 ? ` (shown as "${label0}" in v2.59.3)` : ''}${note ? ` (${note})` : ''}`);
    await nav(b, label);
    await sleep(800);
  }

  step(`Home (the button ${HOME ? 'below' : 'above'} the navigation)`);
  if (HOME) await b.clickAt(...HOME); else await b.click('Home', { maxX: 220, maxY: 90 });
  await sleep(800); await b.settle({ quiet: 1500 });

  step('The inbox icon next to Home');
  await b.clickAt(...INBOX);
  await sleep(800); await b.settle({ quiet: 1500 });

  step('The settings gear next to Home: the settings home');
  await b.clickAt(...GEAR);
  await sleep(1500); await b.settle({ quiet: 1500 });
  const path = await b.path();
  if (!path.startsWith('/settings')) throw new Error(`expected the settings, got ${path}`);
  step(`(settings home opened at ${path})`);
};
