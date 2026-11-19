// Shared helpers of the golden-set generator (WP-048). Node >= 18, no dependencies.
import { spawnSync } from 'node:child_process';
import { appendFileSync, readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const HERE = dirname(fileURLToPath(import.meta.url));
export const GOLDEN = join(HERE, '..');
export const SOURCES = join(HERE, '..', '..', 'glibc-2.41');
export const CORPUS = join(HERE, '..', '..', '..', '..', 'corpus', 'v2.59.3');
export const SET_SIZE = 20000;

// The oracle wrapper. Override with PG_COLLATE=/path/to/pg-collate.sh.
const ORACLE = process.env.PG_COLLATE || 'C:/Users/Dmytro/twenty-crm-wt/tools/pg-collate.sh';
const CALL_LOG = process.env.ORACLE_CALL_LOG || join(HERE, '.oracle-calls.log');
let lastCall = 0;

// mulberry32: a small seeded PRNG, so every set is reproducible from its name.
export function rng(seed) {
  let a = seed >>> 0;
  return function () {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
export function seedOf(name) {
  let h = 2166136261;
  for (const c of name) h = Math.imul(h ^ c.codePointAt(0), 16777619) >>> 0;
  return h;
}

export function toHex(s) {
  return Buffer.from(s, 'utf8').toString('hex');
}

function sleep(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}

// Asks Postgres (through the wrapper) for the order of the strings: 1-based line
// numbers in sorted order. At most 20000 strings; at least 2.2 s between calls.
export function oracleOrder(strings) {
  if (strings.length > SET_SIZE) throw new Error('more than 20000 strings in one call');
  for (const s of strings) if (s.includes('\0')) throw new Error('U+0000 in a string');
  const wait = lastCall + 2200 - Date.now();
  if (wait > 0) sleep(wait);
  const input = strings.map(toHex).join('\n') + '\n';
  const r = spawnSync('sh', [ORACLE, 'order'], {
    input,
    maxBuffer: 1 << 28,
    encoding: 'utf8',
  });
  lastCall = Date.now();
  try {
    appendFileSync(CALL_LOG, `${new Date().toISOString()} ${strings.length}\n`);
  } catch {}
  if (r.status !== 0) throw new Error(`oracle failed: ${r.status} ${(r.stderr || '').slice(0, 300)}`);
  const order = r.stdout.split('\n').filter((l) => l.length).map(Number);
  if (order.length !== strings.length) throw new Error(`oracle returned ${order.length} for ${strings.length}`);
  return order;
}

// One string per line keeps the diff of a golden file readable.
export function writeSet(path, strings, order) {
  mkdirSync(dirname(path), { recursive: true });
  let out = '{"strings": [\n';
  out += strings.map((s) => JSON.stringify(s)).join(',\n');
  out += '\n], "order": [\n';
  const rows = [];
  for (let i = 0; i < order.length; i += 20) rows.push(order.slice(i, i + 20).join(','));
  out += rows.join(',\n');
  out += '\n]}\n';
  writeFileSync(path, out);
}

export function readSet(path) {
  return JSON.parse(readFileSync(path, 'utf8'));
}

// Every code point the source tables give a weight to: single `<Uxxxx>` items of the
// order sections, and the `.. ..` range of the <HAN> section of iso14651_t1.
export function listedCodePoints() {
  const set = new Set();
  const common = readFileSync(join(SOURCES, 'iso14651_t1_common'), 'utf8').split('\n');
  const item = /^<U([0-9A-F]+)>\s/;
  let inOrder = false;
  for (const line of common) {
    if (line.startsWith('order_start')) inOrder = true;
    else if (line.startsWith('order_end')) inOrder = false;
    else if (inOrder) {
      const m = item.exec(line);
      if (m) set.add(parseInt(m[1], 16));
    }
  }
  const top = readFileSync(join(SOURCES, 'iso14651_t1'), 'utf8').split('\n');
  let from = null;
  for (let i = 0; i < top.length; i++) {
    if (top[i].startsWith('.. ..') && i > 0 && i + 1 < top.length) {
      const a = /^<U([0-9A-F]+)>/.exec(top[i - 1]);
      const b = /^<U([0-9A-F]+)>/.exec(top[i + 1]);
      from = [parseInt(a[1], 16), parseInt(b[1], 16)];
      for (let c = from[0]; c <= from[1]; c++) set.add(c);
    }
  }
  return set;
}

export function chunk(arr, n = SET_SIZE) {
  const out = [];
  for (let i = 0; i < arr.length; i += n) out.push(arr.slice(i, i + n));
  return out;
}
