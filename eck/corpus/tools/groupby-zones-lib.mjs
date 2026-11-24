// WP-070 stage 2b / stage 3 C: which zones of the port's time-zone data the reference's older tz database (the 2022a release) may not share.
// Kept apart from the probe (`probe-groupby-zones.mjs`, which asks the reference) so that a test can re-derive the list from the data alone.
//
// A zone is stable when its rules of 2021 - what 2022a knew - are the rules the data gives for EVERY year from 2022 to 2035 (stage 3 C: the
// first version looked at 2026, 2028 and 2030 only, and missed a one-off change of another year): the same offsets at the turn of the year and in mid-year, and in each year the same changes (month, weekday, week of the month, wall-clock hour, size). A permanent
// shift (a daylight saving time abolished, a new zone offset), a rule that moved (Egypt, Lebanon, Greenland, Chile) or an irregular one
// (Morocco, Palestine) is not. This is the list of zones refused by name; since stage 3 C every other zone that ever changes its offset is
// ALSO guarded by the two-hour margin of the bucket arithmetic (`crm_core::group_by::date`), which does not rest on this sample of years.

/** The offset of a zone entry (`{ initial, t: [sec, offset, ...] }`) at an epoch second. */
export const offsetAt = (entry, sec) => {
  let off = entry.initial;
  for (let i = 0; i < entry.t.length; i += 2) { if (entry.t[i] <= sec) off = entry.t[i + 1]; else break; }
  return off;
};

/** The changes of offset of one year as rules: month / weekday / week of the month / wall-clock time / size, sorted. */
export const yearSig = (entry, year) => {
  const from = Date.UTC(year, 0, 1) / 1000; const to = Date.UTC(year + 1, 0, 1) / 1000; const out = [];
  for (let i = 0; i < entry.t.length; i += 2) {
    const sec = entry.t[i]; if (sec < from || sec >= to) continue;
    const before = i === 0 ? entry.initial : entry.t[i - 1];
    const delta = entry.t[i + 1] - before;
    // the wall clock just before the change: a rule is "the first Sunday of October at 2:00", whatever the date in UTC
    const d = new Date((sec + before) * 1000); const last = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)).getUTCDate();
    const nth = last - d.getUTCDate() < 7 ? 'L' : Math.ceil(d.getUTCDate() / 7);
    out.push(`${d.getUTCMonth()}/${d.getUTCDay()}/${nth}/${d.getUTCHours()}:${d.getUTCMinutes()}/${delta}`);
  }
  return out.sort().join(';');
};

/** The years whose rules must be those of 2021: every one from 2022 to 2035. */
export const YEARS = Array.from({ length: 14 }, (_, i) => 2022 + i);

/** Whether the rules of 2021 are the rules of every year of `years`. */
export const isStable = (entry, years = YEARS) => {
  const baseSig = yearSig(entry, 2021);
  for (const year of years) {
    if (yearSig(entry, year) !== baseSig) return false;
    for (const [m, d] of [[0, 1], [6, 1]]) if (offsetAt(entry, Date.UTC(year, m, d) / 1000) !== offsetAt(entry, Date.UTC(2021, m, d) / 1000)) return false;
  }
  return true;
};

/** The zones (and the aliases of those) of the port's data (`tail_tz.json`) that are not stable, sorted. */
export const unstableZones = (data, years) => {
  const out = [];
  for (const [id, entry] of Object.entries(data.zones)) if (!isStable(entry, years)) out.push(id);
  const bad = new Set(out);
  for (const [alias, target] of Object.entries(data.links ?? {})) if (bad.has(target)) out.push(alias);
  return out.sort();
};
