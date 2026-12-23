// Same bundler and licence guard as build_part3.js (unchanged), for the fourth working session (Q-035 to Q-043, Q-047): entry bundle_part4.ts -> upstream_part4.cjs (git-ignored).
// PIN_MODULES: a node_modules dir searched BEFORE NODE_MODULES, holding the exact versions the repo pins when the main one differs
// (date-fns 4.4.0, zod 4.6.7: extract them from the yarn cache zips). Separate files so that two workers never edit the same one.
// Licence guard: a file that is listed in eck/docs/enterprise-files.txt, or whose first 800 bytes contain
// "@license Enterprise", is NEVER bundled: the barrels of twenty-shared pull such files in by re-export, so
// they are replaced by an empty stub (`export const <FileName> = {}`) and reported.
const fs = require('fs');
const path = require('path');
const UPSTREAM = process.env.UPSTREAM || 'C:/Users/Dmytro/twenty-crm-port';
const NODE_MODULES = process.env.NODE_MODULES || 'C:/Users/Dmytro/twenty-crm/node_modules';
const esbuild = require(path.join(NODE_MODULES, 'esbuild'));
const S = path.join(UPSTREAM, 'packages').replace(/\\/g, '/');
const enterprise = new Set(fs.readFileSync(path.join(UPSTREAM, 'eck/docs/enterprise-files.txt'), 'utf8').split('\n').map((x) => x.trim()).filter((x) => x && !x.startsWith('#')));
const stubbed = [];

const licensePlugin = {
  name: 'enterprise-guard',
  setup(build) {
    build.onLoad({ filter: /packages[\\/].*\.(ts|tsx)$/ }, (args) => {
      const rel = 'packages/' + args.path.replace(/\\/g, '/').split('packages/')[1];
      let marked = enterprise.has(rel);
      if (!marked) { const fd = fs.openSync(args.path, 'r'); const buf = Buffer.alloc(800); const n = fs.readSync(fd, buf, 0, 800, 0); fs.closeSync(fd); marked = buf.toString('utf8', 0, n).includes('@license Enterprise'); }
      if (!marked) return undefined;
      stubbed.push(rel);
      const base = path.basename(args.path).replace(/\.(ts|tsx)$/, '');
      return { contents: `export const ${base} = {};\nexport default ${base};\n`, loader: 'ts' };
    });
  },
};

esbuild.build({
  entryPoints: [path.join(__dirname, process.env.BUNDLE_ENTRY || 'bundle_part4.ts')], bundle: true, platform: 'node', format: 'cjs', outfile: path.join(__dirname, process.env.UPSTREAM_CJS || 'upstream_part4.cjs'), logLevel: 'error', metafile: true,
  absWorkingDir: __dirname, nodePaths: [...(process.env.PIN_MODULES ? [process.env.PIN_MODULES] : []), NODE_MODULES], tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
  alias: {
    src: `${S}/twenty-server/src`, '@': `${S}/twenty-shared/src`,
    'twenty-shared/utils': `${S}/twenty-shared/src/utils/index.ts`, 'twenty-shared/types': `${S}/twenty-shared/src/types/index.ts`,
    'twenty-shared/constants': `${S}/twenty-shared/src/constants/index.ts`, 'twenty-shared/workspace': `${S}/twenty-shared/src/workspace/index.ts`,
    'twenty-shared/metadata': `${S}/twenty-shared/src/metadata/index.ts`, 'twenty-shared/workflow': `${S}/twenty-shared/src/workflow/index.ts`, 'twenty-shared/application': `${S}/twenty-shared/src/application/index.ts`, 'twenty-shared/ai': `${S}/twenty-shared/src/ai/index.ts`, 'libphonenumber-js': path.join(__dirname, 'stub_part4_libphonenumber.js'),
    'expr-eval-fork': path.join(NODE_MODULES, 'expr-eval-fork'), '@lingui/core/macro': path.join(__dirname, 'lingui-stub-part3.js'),
    // the one export of @nestjs/graphql the bundled code needs, from its real scalar file (the barrel pulls in the whole framework)
    '@nestjs/graphql': path.join(__dirname, 'stub_part4_nestjs_graphql.js'),
    ...JSON.parse(process.env.EXTRA_ALIAS || '{}'),
  },
  plugins: [licensePlugin],
}).then((r) => {
  const inputs = Object.keys(r.metafile.inputs).filter((k) => k.replace(/\\/g, '/').includes('packages/'));
  console.log(`bundled ${inputs.length} upstream files; ${stubbed.length} Enterprise-marked files replaced by stubs:`); stubbed.forEach((s) => console.log('  STUBBED ' + s));
}).catch(() => process.exit(1));
