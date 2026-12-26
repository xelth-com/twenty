// What a chart answers, computed from the answer of the group-by request that belongs to it (WP-099, note 33). `chart-data-observe.mjs` asks the
// reference for both and compares: where the two are equal, the rules of note 33 say all there is to say.
const capital = (s) => s[0].toUpperCase() + s.slice(1);
const isSet = (v) => v !== null && v !== undefined;
const DATES = ['DATE', 'DATE_TIME']; const LISTS = ['MULTI_SELECT', 'ARRAY']; const SELECTS = ['SELECT', 'MULTI_SELECT']; const RELATIONS = ['RELATION', 'MORPH_RELATION'];
const CYCLIC = ['DAY_OF_THE_WEEK', 'MONTH_OF_THE_YEAR', 'QUARTER_OF_THE_YEAR'];
const WEEK_START = { 0: 'SUNDAY', 1: 'MONDAY', 6: 'SATURDAY' };
const BARS = 100; const SERIES = 50;

/** The two axes of any of the three kinds, by the same names. */
const axesOf = (kind, c) => (kind === 'pie'
  ? { x: { field: c.groupByFieldMetadataId, sub: c.groupBySubFieldName, granularity: c.dateGranularity, order: c.orderBy, manual: c.manualSortOrder } }
  : {
    x: { field: c.primaryAxisGroupByFieldMetadataId, sub: c.primaryAxisGroupBySubFieldName, granularity: c.primaryAxisDateGranularity, order: c.primaryAxisOrderBy, manual: c.primaryAxisManualSortOrder },
    ...(isSet(c.secondaryAxisGroupByFieldMetadataId) ? { y: { field: c.secondaryAxisGroupByFieldMetadataId, sub: c.secondaryAxisGroupBySubFieldName, granularity: c.secondaryAxisGroupByDateGranularity, order: c.secondaryAxisOrderBy, manual: c.secondaryAxisManualSortOrder } } : {}),
  });

const nestedType = (field, sub, world) => { const target = field.target && world.objects[field.target]; return target?.fields.find((f) => f.name === sub?.split('.')[0])?.type; };
export const aggregateKey = (operation, field) => {
  const name = capital(field.name); const micros = field.type === 'CURRENCY' ? 'AmountMicros' : '';
  return { COUNT: 'totalCount', COUNT_UNIQUE_VALUES: `countUniqueValues${name}`, COUNT_EMPTY: `countEmpty${name}`, COUNT_NOT_EMPTY: `countNotEmpty${name}`, COUNT_TRUE: `countTrue${name}`, COUNT_FALSE: `countFalse${name}`,
    PERCENTAGE_EMPTY: `percentageEmpty${name}`, PERCENTAGE_NOT_EMPTY: `percentageNotEmpty${name}`, MIN: `min${name}${micros}`, MAX: `max${name}${micros}`, AVG: `avg${name}${micros}`, SUM: `sum${name}${micros}` }[operation];
};

/** The group-by request of note 15 that gives the numbers of the chart. The filter of the chart is the caller's to add. */
export const groupByRequest = (kind, c, world) => {
  const axes = axesOf(kind, c); const aggregate = world.fields[c.aggregateFieldMetadataId]; const key = aggregateKey(c.aggregateOperation, aggregate);
  const groupBy = []; const orderBy = [];
  for (const [axis, a] of Object.entries(axes)) {
    const f = world.fields[a.field]; const [nested, deeper] = a.sub?.split('.') ?? []; const date = DATES.includes(f.type); const nestedDate = RELATIONS.includes(f.type) && DATES.includes(nestedType(f, a.sub, world));
    const granularity = a.granularity ?? 'DAY';
    const start = ['WEEK', 'DAY_OF_THE_WEEK'].includes(granularity) ? WEEK_START[c.firstDayOfTheWeek ?? 1] : undefined;
    const day = { granularity, ...(['DAY', 'WEEK', 'MONTH', 'QUARTER', 'YEAR'].includes(granularity) ? { timeZone: c.timezone ?? 'UTC' } : {}), ...(start ? { weekStartDay: start } : {}) };
    const inner = nestedDate ? day : deeper ? { [deeper]: true } : true;
    if (RELATIONS.includes(f.type)) groupBy.push(a.sub ? { [f.name]: { [nested]: inner } } : { [`${f.name}Id`]: true });
    else if (date) groupBy.push({ [f.name]: day });
    else if (a.sub) groupBy.push({ [f.name]: { [a.sub]: true } });
    else groupBy.push({ [f.name]: LISTS.includes(f.type) && (c.splitMultiValueFields ?? true) ? { unnest: true } : true });
    const order = a.order ?? (axis === 'x' ? 'FIELD_ASC' : undefined); const dir = order?.endsWith('_DESC') ? 'DescNullsLast' : 'AscNullsLast';
    if (order === 'VALUE_ASC' || order === 'VALUE_DESC') orderBy.push({ aggregate: { [key]: dir } });
    if (order !== 'FIELD_ASC' && order !== 'FIELD_DESC') continue;
    if (date) orderBy.push({ [f.name]: { orderBy: dir, granularity } });
    else if (RELATIONS.includes(f.type) && a.sub) orderBy.push({ [f.name]: { [nested]: nestedDate ? { orderBy: dir, granularity } : deeper ? { [deeper]: dir } : dir } });
    else if (RELATIONS.includes(f.type)) {
      const label = world.objects[f.target]?.label;
      if (label?.type === 'FULL_NAME') orderBy.push({ [f.name]: { [label.name]: { firstName: dir } } }, { [f.name]: { [label.name]: { lastName: dir } } });
      else if (label && ['TEXT', 'UUID'].includes(label.type) && label.name !== 'id') orderBy.push({ [f.name]: { [label.name]: dir } });
      orderBy.push({ [f.name]: { id: dir } });
    } else orderBy.push({ [f.name]: a.sub ? { [a.sub]: dir } : dir });
  }
  const limit = axes.y && kind === 'line' ? BARS * SERIES + 1 : axes.y && c.groupMode === 'STACKED' ? BARS * SERIES + 1 : BARS + 1;
  return { groupBy, ...(orderBy.length ? { orderBy } : {}), limit, aggregate: key };
};

// ---- the words of a value ----------------------------------------------------------------------------------------------------------------------------------

const short = (n) => {
  const a = Math.abs(n); const f = (x, unit) => `${n < 0 ? '-' : ''}${x.toFixed(1).replace(/\.?0+$/, '')}${unit}`;
  for (const [div, unit] of [[1, ''], [1e3, 'k'], [1e6, 'm']]) if (Number((a / div).toFixed(1)) < 1000) return f(a / div, unit);
  return f(a / 1e9, 'b');
};
const parts = (iso) => iso.slice(0, 10).split('-').map(Number);
const utc = (iso) => { const [y, m, d] = parts(iso); return new Date(Date.UTC(y, m - 1, d)); };
const iso = (d) => d.toISOString().slice(0, 10);
const english = (iso_, options) => new Intl.DateTimeFormat('en-US', { ...options, timeZone: 'UTC' }).format(utc(iso_));
const plus = (iso_, granularity) => {
  const d = utc(iso_); const day = d.getUTCDate();
  if (granularity === 'DAY') d.setUTCDate(day + 1); else if (granularity === 'WEEK') d.setUTCDate(day + 7); else d.setUTCMonth(d.getUTCMonth() + { MONTH: 1, QUARTER: 3, YEAR: 12 }[granularity]);
  return iso(d);
};
const dateWords = (value, granularity, c) => {
  const [y, m] = parts(value);
  switch (granularity) {
    case 'DAY': return english(value, { year: 'numeric', month: 'short', day: 'numeric' });
    case 'MONTH': return english(value, { year: 'numeric', month: 'long' });
    case 'QUARTER': return `Q${Math.ceil(m / 3)} ${y}`;
    case 'YEAR': return String(y);
    case 'WEEK': {
      // "as the system says" is Monday for the groups and Sunday for the words
      const first = { SUNDAY: 0, MONDAY: 1, SATURDAY: 6 }[WEEK_START[c.firstDayOfTheWeek ?? 1] ?? 'SUNDAY']; const a = utc(value); a.setUTCDate(a.getUTCDate() - ((a.getUTCDay() - first + 7) % 7)); const b = new Date(a); b.setUTCDate(b.getUTCDate() + 6);
      const word = (d) => `${english(iso(d), { month: 'short' })} ${d.getUTCDate()}`;
      if (a.getUTCFullYear() !== b.getUTCFullYear()) return `${word(a)}, ${a.getUTCFullYear()} - ${word(b)}, ${b.getUTCFullYear()}`;
      return a.getUTCMonth() !== b.getUTCMonth() ? `${word(a)} - ${word(b)}, ${b.getUTCFullYear()}` : `${word(a)} - ${b.getUTCDate()}, ${b.getUTCFullYear()}`;
    }
    default: return english(value, {});
  }
};
const optionWords = (f, v) => f.options?.find((o) => o.value === v)?.label ?? String(v);
/** `labels`: the words of the records of a relation, by id (`uniqueLabels`). */
const words = (value, f, a, c, labels) => {
  if (!isSet(value)) return 'Not Set';
  if (f.type === 'SELECT') return optionWords(f, value);
  if (f.type === 'MULTI_SELECT') { const list = Array.isArray(value) ? value : /^\{.*\}$/.test(String(value).trim()) ? String(value).trim().slice(1, -1).split(',').filter(Boolean) : [value]; return list.map((v) => optionWords(f, v)).join(', '); }
  if (f.type === 'BOOLEAN') return value === true ? 'Yes' : 'No';
  if (DATES.includes(f.type)) return CYCLIC.includes(a.granularity) ? String(value) : dateWords(String(value), a.granularity ?? 'DAY', c);
  if (RELATIONS.includes(f.type) && !a.sub) return labels ? labels.byId.get(value) ?? 'Unknown' : String(value);
  if (f.type === 'CURRENCY' && a.sub === 'currencyCode') return value === '' ? 'Not Set' : String(value);
  if (f.type === 'NUMBER' || f.type === 'CURRENCY') { const n = Number(value); return Number.isNaN(n) ? String(value) : short(n); }
  return String(value);
};
/** Two records of one name are told apart by a number behind it, in the order of their ids; a record without a name, or gone, drops out. */
export const uniqueLabels = (ids, nameById) => {
  const byId = new Map(); const without = new Set(); const taken = new Set(['Not Set', 'Unknown']); const groups = new Map();
  for (const id of [...new Set(ids)].sort()) { const n = nameById.get(id); if (!isSet(n) || n.trim() === '') { without.add(id); continue; } groups.set(n, [...(groups.get(n) ?? []), id]); }
  for (const [n, list] of groups) {
    if (list.length === 1 && !taken.has(n)) { taken.add(n); byId.set(list[0], n); continue; }
    let i = 1; for (const id of list) { while (taken.has(`${n} (${i})`)) i += 1; taken.add(`${n} (${i})`); byId.set(id, `${n} (${i})`); i += 1; }
  }
  return { byId, without };
};

// ---- the order ------------------------------------------------------------------------------------------------------------------------------------------------

const sorted = (list, { a, f, wordsOf, numberOf, raw, asText }) => {
  const by = (compare) => [...list].sort(compare); const sign = a.order?.endsWith('_DESC') ? -1 : 1; const rawOf = (x) => raw.get(wordsOf(x));
  switch (a.order) {
    case 'VALUE_ASC': case 'VALUE_DESC': return by((p, q) => sign * (numberOf(p) - numberOf(q)));
    case 'FIELD_POSITION_ASC': case 'FIELD_POSITION_DESC': {
      if (!SELECTS.includes(f.type) || !f.options?.length) return list;
      const place = (x) => { const r = rawOf(x); return (isSet(r) ? f.options.find((o) => o.value === String(r))?.position : undefined) ?? Number.MAX_SAFE_INTEGER; }; return by((p, q) => sign * (place(p) - place(q)));
    }
    case 'MANUAL': {
      if (!a.manual?.length) return list;
      const place = (x) => { const i = a.manual.indexOf(String(rawOf(x) ?? wordsOf(x))); return i < 0 ? Infinity : i; }; return by((p, q) => (place(p) === place(q) ? 0 : place(p) - place(q)));
    }
    case 'FIELD_ASC': case 'FIELD_DESC': return by((p, q) => {
      const [r, s] = [rawOf(p), rawOf(q)]; const both = isSet(r) && isSet(s); const text = sign * wordsOf(p).localeCompare(wordsOf(q));
      if (DATES.includes(f.type)) { if (CYCLIC.includes(a.granularity)) return 0; if (both) return sign * (String(r).slice(0, 10) < String(s).slice(0, 10) ? -1 : String(r).slice(0, 10) > String(s).slice(0, 10) ? 1 : 0); return text; }
      if (f.type === 'CURRENCY') return a.sub === 'amountMicros' && !asText && both ? sign * (Number(r) - Number(s)) : text;
      if (f.type === 'NUMBER' && both) return sign * (Number(r) - Number(s));
      return text;
    });
    default: return list;
  }
};

// ---- the chart --------------------------------------------------------------------------------------------------------------------------------------------------

const number = (raw, operation, field) => {
  // the least and the last time are numbers of milliseconds; a day is a text and becomes 0
  const n = field.type === 'DATE_TIME' && ['MIN', 'MAX'].includes(operation) && isSet(raw) ? Date.parse(raw) : Number(raw); if (!isSet(raw) || Number.isNaN(n)) return 0;
  if (operation.startsWith('COUNT')) return n; if (operation.startsWith('PERCENTAGE')) return n * 100;
  return field.type === 'CURRENCY' ? n / 1e6 : n;
};
/** The empty places of the first axis: every period between the first and the last, every option of a select. */
const filled = (groups, f, a, c, two) => {
  if (c.omitNullValues) return { groups, cut: false };
  const none = groups.filter((g) => !isSet(g.at[0])); const some = groups.filter((g) => isSet(g.at[0])); let places; let cut = false;
  if (DATES.includes(f.type) && isSet(a.granularity) && ![...CYCLIC, 'NONE'].includes(a.granularity) && some.length) {
    const days = some.map((g) => String(g.at[0])).sort(); places = []; for (let d = days[0]; d <= days.at(-1); d = plus(d, a.granularity)) { if (places.length >= BARS) { cut = true; break; } places.push(d); }
    if (a.order === 'FIELD_DESC') places.reverse();
  } else if (SELECTS.includes(f.type) && f.options?.length && groups.length && !(LISTS.includes(f.type) && c.splitMultiValueFields === false)) places = f.options.map((o) => o.value);
  if (!places) return { groups, cut };
  const seconds = two ? [...new Set(some.map((g) => g.at[1] ?? null))] : [undefined]; const has = new Map(some.map((g) => [`${g.at[0]}_${two ? String(g.at[1] ?? null) : ''}`, g]));
  return { groups: [...places.flatMap((p) => seconds.map((s) => has.get(`${p}_${two ? String(s) : ''}`) ?? { at: two ? [p, s] : [p], value: 0 })), ...none], cut };
};

/** `groups`: the answer of the group-by request, `labels`: one entry per axis with `uniqueLabels` of its records, `words`: the aggregate's name in the caller's language. */
export const chartFrom = (kind, c, world, { groups: answer, key, labels = {}, aggregateWords, prefix = '' }) => {
  const axes = axesOf(kind, c); const two = Boolean(axes.y); const f = world.fields[axes.x.field]; const g = two ? world.fields[axes.y.field] : undefined; const aggregate = world.fields[c.aggregateFieldMetadataId];
  let groups = answer.map((x) => ({ at: x.groupByDimensionValues, value: number(x[key], c.aggregateOperation, aggregate) }));
  if (kind === 'pie' ? c.hideEmptyCategory : c.omitNullValues) groups = groups.filter((x) => x.at.every(isSet) && x.value !== 0);
  groups = groups.filter((x) => !labels.x?.without.has(String(x.at[0])) && !labels.y?.without.has(String(x.at[1]))); const found = groups.length;
  const space = kind === 'pie' ? { groups, cut: false } : filled(groups, f, axes.x, c, two); groups = space.groups;
  const rawX = new Map(); const rawY = new Map();
  const points = groups.map((x) => { const wx = words(x.at[0], f, axes.x, c, labels.x); const wy = two ? words(x.at[1], g, axes.y, c, labels.y) : undefined; if (isSet(x.at[0])) rawX.set(wx, x.at[0]); if (two && isSet(x.at[1])) rawY.set(wy, x.at[1]); return { wx, wy, value: x.value }; });
  const legend = { showLegend: c.displayLegend ?? true, showDataLabels: c.displayDataLabel ?? false };
  const running = (list) => { let n = 0; return c.isCumulative ? list.map((v) => { n += v; return n; }) : list; };
  if (kind === 'pie') {
    // a pie does not hand on the part of the field, so amounts are put in order as texts
    const list = sorted(points, { a: axes.x, f, wordsOf: (p) => p.wx, numberOf: (p) => p.value, raw: rawX, asText: true });
    return { data: list.slice(0, BARS).map((p) => ({ key: p.wx, value: p.value })), ...legend, showCenterMetric: c.showCenterMetric ?? true, hasTooManyGroups: found > BARS, formattedToRawLookup: Object.fromEntries(rawX) };
  }
  const across = kind === 'bar' && c.layout === 'HORIZONTAL'; const [category, value] = [f.label, aggregateWords]; const names = { xAxisLabel: across ? value : category, yAxisLabel: across ? category : value };
  const index = axes.x.sub ? `${f.name}${capital(axes.x.sub)}` : f.name; const shape = { layout: c.layout ?? 'VERTICAL', groupMode: c.groupMode ?? 'GROUPED' };
  if (!two) {
    const list = sorted(points, { a: axes.x, f, wordsOf: (p) => p.wx, numberOf: (p) => p.value, raw: rawX }).slice(0, BARS); const values = running(list.map((p) => p.value)); const many = found > BARS || space.cut;
    if (kind === 'line') return { series: [{ key: `${prefix}${aggregate.name}`, label: aggregate.label, data: list.map((p, i) => ({ x: p.wx, y: values[i] })) }], ...names, ...legend, hasTooManyGroups: many, formattedToRawLookup: Object.fromEntries(rawX) };
    const valueKey = index === aggregate.name ? `${aggregate.name}-aggregate` : aggregate.name;
    return { data: list.map((p, i) => ({ [index]: p.wx, [valueKey]: values[i] })), indexBy: index, keys: [valueKey], series: [{ key: valueKey, label: aggregate.label }], ...names, ...legend, ...shape, hasTooManyGroups: many, formattedToRawLookup: Object.fromEntries(rawX) };
  }
  const table = new Map(); for (const p of points) { if (!table.has(p.wx)) table.set(p.wx, new Map()); table.get(p.wx).set(p.wy, p.value); }
  const every = [...new Set(points.map((p) => p.wy))]; const total = (list) => list.reduce((n, v) => n + (v ?? 0), 0);
  const xs = sorted([...table.keys()], { a: axes.x, f, wordsOf: (x) => x, numberOf: (x) => total([...table.get(x).values()]), raw: rawX }); let shown = xs.slice(0, BARS);
  const seen = kind === 'bar' ? shown : xs; const ys = sorted(every, { a: axes.y, f: g, wordsOf: (y) => y, numberOf: (y) => total(seen.map((x) => table.get(x).get(y))), raw: rawY }).slice(0, SERIES);
  let many = xs.length > BARS || every.length > SERIES || space.cut;
  if (kind === 'line') {
    const series = ys.map((y) => { const values = running(shown.map((x) => table.get(x).get(y) ?? 0)); return { key: `${prefix}${y}`, label: y, data: shown.map((x, i) => ({ x, y: values[i] })) }; });
    return { series, ...names, ...legend, hasTooManyGroups: many, formattedToRawLookup: { ...Object.fromEntries(ys.filter((y) => rawY.has(y)).map((y) => [`${prefix}${y}`, rawY.get(y)])), ...Object.fromEntries(rawX) } };
  }
  if ((c.groupMode ?? 'STACKED') !== 'STACKED' && shown.length * ys.length > BARS) { many = true; shown = shown.slice(0, Math.max(1, Math.floor(BARS / ys.length))); }
  const sums = new Map(); const data = shown.map((x) => { const row = { [index]: x }; for (const [y, v] of table.get(x)) row[y] = v; if (c.isCumulative) for (const y of ys) { sums.set(y, (sums.get(y) ?? 0) + (table.get(x).get(y) ?? 0)); row[y] = sums.get(y); } return row; });
  return { data, indexBy: index, keys: ys, series: ys.map((y) => ({ key: y, label: y })), ...names, ...legend, ...shape, hasTooManyGroups: many, formattedToRawLookup: { ...Object.fromEntries(rawY), ...Object.fromEntries(rawX) } };
};
