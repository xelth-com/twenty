// What a crm-difftest report says about the requests the reference did not answer (WP-071 1a): they were sent again, and
// the ones still unanswered are counted UNANSWERED - part of `replayed`, never `equal`.

/** The summary counts of a report, with the words the oracles use. */
export const unansweredOf = (report) => {
  const s = report?.summary ?? {};
  return { replayed: Number(s.replayed ?? 0), equal: Number(s.equal ?? 0), unanswered: Number(s.unanswered ?? 0) };
};

/** One line for the end of a run, and the operations that lost requests. */
export const unansweredLines = (report) => {
  const { replayed, unanswered } = unansweredOf(report);
  const lines = [`UNANSWERED ${unanswered} of ${replayed} replayed (each sent up to three times; counted in the denominator, never equal)`];
  if (unanswered > 0) {
    const byOperation = Object.entries(report.operations ?? {}).filter(([, c]) => c.unanswered > 0).sort(([a], [b]) => a.localeCompare(b));
    for (const [name, c] of byOperation) lines.push(`  ${name}\t${c.unanswered} of ${c.requests}`);
  }
  return lines;
};
