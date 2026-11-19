// Independent check: read a golden file, decode its INPUTS only, recompute every output with the
// real code and compare with the stored output. Usage: node verify.js   (checks the files below)
const fs = require('fs');
const path = require('path');
const util = require('util');
const { enc, dec, run, U } = require('./lib.js');
const DIR = process.env.GOLDEN_DIR || path.join(__dirname, '..', 'golden');
const checks = {
  'js-parseInt': (i) => parseInt(i),
  'js-parseFloat': (i) => parseFloat(i),
  'js-Number': (i) => Number(i),
  'js-String-number': (i) => String(i),
  'js-util-inspect': (i) => util.inspect(i),
  'js-string-trim': (i) => i.trim(),
  'rest-order-by-parser': (i, r) => (r.function === 'parseOrderByRestRequest' ? U.parseOrderByRestRequest(i) : U.parseOrderByForRecordsWithGroupByRestRequest(i)),
  'validate-simple-fields': (i, r) => {
    const f = U[r.function]; const withOpts = 'options' in i;
    return withOpts ? f(i.value, i.fieldName, i.options) : f(i.value, i.fieldName);
  },
  'metadata-pagination': (i, r) => (r.function === 'paginateMetadataOrderedItems' ? U.paginateMetadataOrderedItems(i) : r.function === 'paginateMetadataItemsById' ? U.paginateMetadataItemsById(i) : r.function === 'parseGraphqlMetadataPagination' ? U.parseGraphqlMetadataPagination(i) : U.parseMetadataRestPagination(i)),
};
let bad = 0;
for (const [name, fn] of Object.entries(checks)) {
  const doc = JSON.parse(fs.readFileSync(path.join(DIR, name + '.json'), 'utf8'));
  let n = 0, diff = 0;
  for (const r of doc.rows) {
    if (r.expressible === false) continue;
    const input = dec(r.input);
    const got = run(() => fn(input, r));
    const a = JSON.stringify(got.output !== undefined ? { output: got.output } : { throws: got.throws });
    const b = JSON.stringify(r.output !== undefined ? { output: r.output } : { throws: r.throws });
    n++; if (a !== b) { diff++; if (diff <= 3) console.log('  DIFF', name, JSON.stringify(r.input).slice(0, 100)); }
  }
  console.log(name.padEnd(28), n, 'rows re-computed,', diff, 'differ');
  bad += diff;
}
process.exit(bad ? 1 : 0);
