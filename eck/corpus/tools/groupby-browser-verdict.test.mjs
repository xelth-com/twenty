// WP-070 stage 3b item 2: the browser run's verdict on made-up reports.
//   node --test eck/corpus/tools/groupby-browser-verdict.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import { dragRefusal, isWriteRefusal, judgeBrowserReport } from './groupby-browser-verdict.mjs';

const REFUSED = 'UpdateOneOpportunity 200 eck_unsupported: not served natively: `title` of `calendarEvent`';
const check = (what, ok, needsWrite = false) => ({ what, ok, ...(needsWrite ? { needsWrite: true } : {}) });
// `mutation`: what the drag step itself sent (its `saw.mutations`); `session`: the whole session's list, where an earlier write may stand
const report = ({ mutation = REFUSED, dragSent, session, step4, step5 }) => {
  const sent = dragSent ?? (mutation ? [mutation] : []);
  return {
    mutations: { 'session 1': session ?? sent },
    steps: [
      { step: '1 board', checks: [check('cards', true)] },
      { step: '4 drag', saw: { mutations: sent }, checks: step4 ?? [check('the card is in the new column', true), check('it is gone from the old', true), check('the write was answered', false, true), check('the figures', false, true), check('the store holds the stage', false, true)] },
      { step: '5 second session', checks: step5 ?? [check('the card is in the new column after asking again', false, true), check('its figures', false, true)] },
    ].map((s) => ({ ...s, ok: false })),
  };
};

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

// ---- acceptance round 3 (F26-1, F27-2): only the drag step's own writes can exempt, never a refusal elsewhere in the session --------------

test('an earlier refusal in the session does not exempt a drag that sent no write, an answered write, or another error', () => {
  for (const dragSent of [[], ['UpdateOneOpportunity 200 ok'], ['UpdateOneOpportunity 200 error: something else'], [REFUSED, 'UpdateOneOpportunity 200 ok']]) {
    const r = report({ dragSent, session: [REFUSED, ...dragSent] });
    assert.equal(judgeBrowserReport(r), 1, JSON.stringify(dragSent));
    assert.deepEqual(r.exemptions, [], JSON.stringify(dragSent));
    assert.deepEqual(r.failed, ['4 drag', '5 second session'], JSON.stringify(dragSent));
  }
});

test('the exemption needs exactly one step that recorded its writes', () => {
  const r = report({});
  r.steps[2].saw = { mutations: [REFUSED] };
  assert.equal(dragRefusal(r), null);
  assert.equal(judgeBrowserReport(r), 1);
  const none = report({});
  delete none.steps[1].saw;
  assert.equal(judgeBrowserReport(none), 1);
});

test('the committed report of the browser run, judged again, fails no step and exempts only the six checks that need the refused write', () => {
  const committed = JSON.parse(fs.readFileSync(path.join(ECK, 'docs', 'notes', 'group-by-browser', 'groupby-browser.json'), 'utf8'));
  assert.equal(judgeBrowserReport(committed), 0);
  assert.deepEqual(committed.failed, []);
  assert.equal(committed.exemptions.length, 6);
  assert.ok(committed.exemptions.every((e) => /^[45] /.test(e.step) && isWriteRefusal(e.refusal)));
});
