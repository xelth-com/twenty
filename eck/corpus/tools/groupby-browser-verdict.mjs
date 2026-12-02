// WP-070 stage 3b item 2: what the browser run counts as a failed step. Kept apart from `groupby-browser.mjs` (which drives a real browser) so
// that the rule is tested on made-up reports.
//
// The one exemption: a CHECK that needs a stored write (the write's answer, the figures after it, the stored stage, the second session's
// view of the move: `needsWrite: true` on the check) does not fail its step - and only while the write the page sent was REFUSED BY NAME
// (`UpdateOneOpportunity` answered `eck_unsupported`, outside group-by: the write path, WP-072). Every other check of the step - the card is
// shown in its new column and is gone from the old one - must pass, whatever happened to the write; a step that threw is failed; a check
// that needs a write fails when the write was answered in any other way (a wrong answer must never hide behind the exemption).

/** Whether a mutation line (`<op> <status> <outcome>`) is the refusal by name of the write of a dragged card. */
export const isWriteRefusal = (line) => /^UpdateOneOpportunity 200 eck_unsupported/.test(String(line));

/**
 * The refusal that may exempt checks: taken only from the drag step's own writes (`saw.mutations` of the one step that recorded them), and
 * only when it sent at least one write and every write it sent was refused by name. A refusal elsewhere in the session never counts.
 */
export const dragRefusal = (report) => {
  const drags = report.steps.filter((s) => Array.isArray(s.saw?.mutations));
  if (drags.length !== 1) return null;
  const sent = drags[0].saw.mutations;
  return sent.length > 0 && sent.every(isWriteRefusal) ? sent[0] : null;
};

/**
 * Judges `report` in place: sets `ok` and the `exempt` marks of its steps and checks, `report.exemptions` (what was exempted and why) and
 * `report.failed`. Returns the exit code.
 */
export const judgeBrowserReport = (report) => {
  const refusal = dragRefusal(report);
  report.exemptions = [];
  for (const step of report.steps) {
    const failing = step.checks.filter((c) => !c.ok);
    const exempted = failing.filter((c) => c.needsWrite && refusal);
    step.ok = !step.error && step.checks.length > 0 && failing.length === exempted.length;
    for (const c of exempted) {
      c.exempt = 'needs a stored write, and the write was refused by name (outside group-by)';
      report.exemptions.push({ step: step.step, check: c.what, why: c.exempt, refusal });
    }
  }
  report.failed = report.steps.filter((s) => !s.ok).map((s) => s.step);
  return report.failed.length || report.fatal ? 1 : 0;
};
