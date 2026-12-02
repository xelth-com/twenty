// WP-070 stage 3b item 2: the browser run's verdict on made-up reports.
//   node --test eck/corpus/tools/groupby-browser-verdict.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { judgeBrowserReport } from './groupby-browser-verdict.mjs';

const REFUSED = 'UpdateOneOpportunity 200 eck_unsupported: not served natively: `title` of `calendarEvent`';
const check = (what, ok, needsWrite = false) => ({ what, ok, ...(needsWrite ? { needsWrite: true } : {}) });
const report = ({ mutation = REFUSED, step4, step5 }) => ({
  mutations: { 'session 1': mutation ? [mutation] : [] },
  steps: [
    { step: '1 board', checks: [check('cards', true)] },
    { step: '4 drag', checks: step4 ?? [check('the card is in the new column', true), check('it is gone from the old', true), check('the write was answered', false, true), check('the figures', false, true), check('the store holds the stage', false, true)] },
    { step: '5 second session', checks: step5 ?? [check('the card is in the new column after asking again', false, true), check('its figures', false, true)] },
  ].map((s) => ({ ...s, ok: false })),
});

test('a refused write exempts only the checks that need a stored write: the rest of the step passes', () => {
  const r = report({});
  assert.equal(judgeBrowserReport(r), 0);
  assert.deepEqual(r.failed, []);
  assert.equal(r.exemptions.length, 5);
  assert.ok(r.exemptions.every((e) => e.refusal === REFUSED));
});

test('the card shown in its new column and gone from the old must pass: a failure there fails the step even when the write was refused', () => {
  for (const which of [0, 1]) {
    const step4 = [check('the card is in the new column', which !== 0), check('it is gone from the old', which !== 1), check('the write was answered', false, true)];
    const r = report({ step4 });
    assert.equal(judgeBrowserReport(r), 1);
    assert.deepEqual(r.failed, ['4 drag']);
  }
});

test('where the write was answered, no check is exempt: a failed figure fails the run', () => {
  for (const mutation of ['UpdateOneOpportunity 200 ok', 'UpdateOneOpportunity 200 error: something else', null]) {
    const r = report({ mutation });
    assert.equal(judgeBrowserReport(r), 1, String(mutation));
    assert.deepEqual(r.exemptions, []);
    assert.deepEqual(r.failed, ['4 drag', '5 second session']);
  }
});

test('a step that threw is failed whatever it checked, and so is a step with no check', () => {
  const r = report({});
  r.steps[2].error = 'step 4 moved no card';
  assert.equal(judgeBrowserReport(r), 1);
  assert.deepEqual(r.failed, ['5 second session']);
  const empty = report({ step5: [] });
  assert.equal(judgeBrowserReport(empty), 1);
});

test('a check that needs no write is never exempt, in any step', () => {
  const r = report({ step5: [check('a plain check', false), check('its figures', false, true)] });
  assert.equal(judgeBrowserReport(r), 1);
  assert.deepEqual(r.failed, ['5 second session']);
});

test('a fatal error fails the run', () => {
  const r = report({});
  r.fatal = 'the page did not load';
  assert.equal(judgeBrowserReport(r), 1);
});
