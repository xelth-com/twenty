// Bundles tools/bundle.ts (upstream's real TypeScript) into tools/upstream.cjs with esbuild's JS API.
// Licence guard: a file that is listed in eck/docs/enterprise-files.txt, or whose first 800 bytes contain
// "@license Enterprise", is NEVER bundled: the barrels of twenty-shared pull such files in by re-export, so
// they are replaced by an empty stub (`export const <FileName> = {}`) and reported.
const fs = require('fs');
const path = require('path');
const UPSTREAM = process.env.UPSTREAM || 'C:/Users/Dmytro/twenty-crm-port-tail';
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
  entryPoints: [path.join(__dirname, process.env.BUNDLE_ENTRY || 'bundle.ts')], bundle: true, platform: 'node', format: 'cjs', outfile: process.env.UPSTREAM_CJS || path.join(__dirname, 'upstream.cjs'), logLevel: 'error', metafile: true,
  absWorkingDir: __dirname, nodePaths: [NODE_MODULES], tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
  alias: {
    src: `${S}/twenty-server/src`, '@': `${S}/twenty-shared/src`,
    'twenty-shared/utils': `${S}/twenty-shared/src/utils/index.ts`, 'twenty-shared/types': `${S}/twenty-shared/src/types/index.ts`,
    'twenty-shared/constants': `${S}/twenty-shared/src/constants/index.ts`, 'twenty-shared/workspace': `${S}/twenty-shared/src/workspace/index.ts`,
    'twenty-shared/metadata': `${S}/twenty-shared/src/metadata/index.ts`,
    // the checkout has date-fns 2.30 at the root and 3.6.0 nested under @lingui/cli; upstream's lock file says 4.4.0 (not installed): 3.6.0 is the closest
    'date-fns': path.join(NODE_MODULES, '@lingui/cli/node_modules/date-fns'),
    // per-entry stubs for heavy framework imports of a class under test: EXTRA_ALIAS='{"specifier":"path"}'
    ...JSON.parse(process.env.EXTRA_ALIAS || '{}'),
    'expr-eval-fork': path.join(NODE_MODULES, 'expr-eval-fork'), '@lingui/core/macro': path.join(__dirname, 'lingui-stub.js'),
  },
  plugins: [licensePlugin],
}).then((r) => {
  const inputs = Object.keys(r.metafile.inputs).filter((k) => k.replace(/\\/g, '/').includes('packages/'));
  console.log(`bundled ${inputs.length} upstream files; ${stubbed.length} Enterprise-marked files replaced by stubs:`); stubbed.forEach((s) => console.log('  STUBBED ' + s));
}).catch(() => process.exit(1));
