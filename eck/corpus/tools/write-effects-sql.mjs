// The reference's side of a write's whole effect (WP-073): every row of every table of the workspace that a step made, changed or removed,
// asked of the clone's database through corpus/effects/box.sh, read-only, once the reference's queues are empty.
import fs from 'node:fs';
import path from 'node:path';

const quoted = (name) => `"${name.replaceAll('"', '""')}"`;
const literal = (text) => `'${String(text).replaceAll("'", "''")}'`;

export const openBox = async (dir, workspaceId) => {
  let asked = 0;
  const ask = async (sql) => {
    const file = path.join(dir, String(++asked).padStart(5, '0'));
    fs.writeFileSync(`${file}.part`, sql); fs.renameSync(`${file}.part`, `${file}.sql`);
    for (let i = 0; !fs.existsSync(`${file}.res`); i++) { if (i > 8000) throw new Error('the box does not answer'); await new Promise((r) => setTimeout(r, 50)); }
    const lines = fs.readFileSync(`${file}.res`, 'utf8').trim().split('\n'); fs.unlinkSync(`${file}.res`);
    if (lines.at(-1) !== 'exit 0') throw new Error(`the clone's database: ${lines.slice(1).join(' ').slice(0, 500)}`);
    const [queue, ...rows] = lines.slice(0, -1).map((l) => JSON.parse(l));
    if (!queue.drained) throw new Error('the reference did not work off its queues');
    return { queue, rows };
  };
  const read = (body) => `BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;\n${body}\nROLLBACK;\n`;
  const { rows: [{ schema, tables }] } = await ask(read(`SELECT json_build_object('schema', n.nspname, 'tables', json_agg(c.relname ORDER BY c.relname)) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind = 'r' AND n.nspname = (SELECT "databaseSchema" FROM core.workspace WHERE id = ${literal(workspaceId)}) GROUP BY n.nspname;`));
  /** table -> id -> the row's last version seen */
  const known = new Map(tables.map((t) => [t, new Map()]));
  let marker = null; let counts = null; let jobs = 0; let delayed = 0;
  /** What was made, changed or removed since the last call; `unexplained`: tables whose row count moved otherwise. */
  const changes = async () => {
    const parts = [`SELECT json_build_object('marker', pg_snapshot_xmin(pg_current_snapshot())::text, 'counts', json_build_object(${tables.map((t) => `${literal(t)}, (SELECT count(*) FROM ${quoted(schema)}.${quoted(t)})`).join(', ')}));`];
    if (marker !== null) for (const t of tables) {
      const table = `${quoted(schema)}.${quoted(t)}`;
      parts.push(`SELECT json_build_object('t', ${literal(t)}, 'row', to_jsonb(x) - 'searchVector') FROM ${table} x WHERE x.xmin::text::bigint >= ${marker};`);
      const ids = [...known.get(t).keys()];
      if (ids.length) parts.push(`SELECT json_build_object('t', ${literal(t)}, 'gone', i) FROM unnest(ARRAY[${ids.map(literal).join(',')}]::uuid[]) i WHERE NOT EXISTS (SELECT 1 FROM ${table} x WHERE x.id = i);`);
    }
    const { queue, rows: [head, ...rows] } = await ask(read(parts.join('\n')));
    const out = { made: [], changed: [], removed: [], unexplained: {}, jobs: queue.jobs - jobs, delayed: queue.delayed - delayed };
    const moved = Object.fromEntries(tables.map((t) => [t, counts ? head.counts[t] - counts[t] : 0]));
    for (const { t, row, gone } of rows) {
      const seen = known.get(t);
      if (gone) { out.removed.push({ table: t, row: seen.get(gone) }); seen.delete(gone); moved[t]++; continue; }
      const was = seen.get(row.id);
      seen.set(row.id, row);
      if (was) { if (JSON.stringify(was) !== JSON.stringify(row)) out.changed.push({ table: t, row }); continue; }
      // a row never seen: made in this step, or an older one (then the count did not move for it)
      const isNew = Date.parse(row.createdAt) >= since;
      if (isNew) moved[t]--;
      out[isNew ? 'made' : 'changed'].push({ table: t, row });
    }
    for (const [t, n] of Object.entries(moved)) if (n !== 0) out.unexplained[t] = n;
    marker = head.marker; counts = head.counts; jobs = queue.jobs; delayed = queue.delayed; since = Date.now() - 200;
    return out;
  };
  let since = 0;
  return { changes, tables };
};
