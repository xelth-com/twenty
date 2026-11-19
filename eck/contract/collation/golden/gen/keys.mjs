// Ad-hoc aid: node keys.mjs <file>   prints the C library's strxfrm hex for each line (UNVERIFIED aid).
import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { toHex } from './lib.mjs';
const lines = readFileSync(process.argv[2], 'utf8').split('\n');
if (lines[lines.length - 1] === '') lines.pop();
const strings = lines.map((l) => l.replace(/[{][{]([0-9a-fA-F]+)[}][}]/g, (m, h) => String.fromCodePoint(parseInt(h, 16))));
const r = spawnSync('sh', [process.env.PG_COLLATE || 'C:/Users/Dmytro/twenty-crm-wt/tools/pg-collate.sh', 'keys'], { input: strings.map(toHex).join('\n') + '\n', encoding: 'utf8' });
if (r.status) throw new Error(r.stderr);
const out = r.stdout.split('\n');
lines.forEach((l, i) => console.log(l.padEnd(16), out[i]));
