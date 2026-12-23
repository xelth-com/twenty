// WP-071 stage 7: which engine answered in a round of oracles. Written by the script that ran them, from its own files: the commit and the hash of
// the binary, and of every report its hash, the time it was written and the exit code of its tool. A report older than the round is an error.
//
//   node eck/corpus/tools/round-manifest.mjs --binary <file "commit sha256"> --started <file> --out <file> <name>=<report>[,<exit file>] ...
import crypto from 'node:crypto';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';

export const manifestOf = ({ binary, started, entries }) => {
  const [commit, sha256] = fs.readFileSync(binary, 'utf8').trim().split(/\s+/);
  const start = fs.statSync(started).mtime;
  const reports = {};
  const stale = [];
  for (const [name, report, exitFile] of entries) {
    const written = fs.statSync(report).mtime;
    if (written < start) stale.push(name);
    reports[name] = {
      sha256: crypto.createHash('sha256').update(fs.readFileSync(report)).digest('hex'),
      written: written.toISOString(),
      ...(exitFile ? { exit: Number(fs.readFileSync(exitFile, 'utf8').trim()) } : {}),
    };
  }
  return { manifest: { engine: { commit, binary_sha256: sha256, build: 'debug' }, started: start.toISOString(), reports }, stale };
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const options = {};
  while (args[0]?.startsWith('--')) { options[args.shift().slice(2)] = args.shift(); }
  const entries = args.map((arg) => { const [name, files] = arg.split('='); return [name, ...files.split(',')]; });
  const { manifest, stale } = manifestOf({ ...options, entries });
  fs.writeFileSync(options.out, `${JSON.stringify(manifest, null, 1)}\n`);
  for (const [name, r] of Object.entries(manifest.reports)) console.log(`${stale.includes(name) ? 'OLDER THAN THE ROUND ' : ''}${name}: exit ${r.exit ?? '-'}, ${r.written}`);
  process.exit(stale.length ? 1 : 0);
}
