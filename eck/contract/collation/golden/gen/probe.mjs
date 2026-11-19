// Ad-hoc probe: node probe.mjs <file> [out.json]
// <file>: one string per line; {{X}} (hex) stands for the code point U+X.
// Prints the strings in the oracle's order, code points outside 0x20-0x7E as {{X}}.
import { readFileSync, writeFileSync } from 'node:fs';
import { oracleOrder } from './lib.mjs';
const [file, out] = process.argv.slice(2);
let lines = readFileSync(file, 'utf8').split('\n');
if (lines[lines.length - 1] === '') lines.pop();
const strings = lines.map((l) =>
  l.replace(/[{][{]([0-9a-fA-F]+)[}][}]/g, (m, h) => String.fromCodePoint(parseInt(h, 16))),
);
const order = oracleOrder(strings);
const show = (s) =>
  [...s].map((c) => (c.codePointAt(0) >= 0x20 && c.codePointAt(0) < 0x7f ? c : '{{' + c.codePointAt(0).toString(16).toUpperCase() + '}}')).join('');
if (out) writeFileSync(out, JSON.stringify({ strings, order }));
else console.log(order.map((i) => show(strings[i - 1])).join('\n'));
