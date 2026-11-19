# Warehouse - a thin shell for Twenty (R2)

A Twenty application (MIT, see `LICENSE`) that puts a warehouse panel on a
company's record page in an **unmodified** Twenty, fed live by a small service
outside it. It has no logic function: those never run on a default
installation (`docs/upstream/07`).

What it adds to the workspace:

- a **Warehouse** tab on the company record page (a tab added to Twenty's own
  page, which stays Twenty's: see `docs/upstream/09`, question 2);
- a **Warehouse** page in the navigation: the service's overview;
- a **Device** object related to company, the records an outside service
  writes into Twenty (lane one). The panel shows them beside the live answer
  of the service (lane two), each marked with where it came from.

The service's address is the application variable `WMS_ENGINE_URL`
(default `http://127.0.0.1:3470`), not part of the source.

Files:

```
src/                     the application (objects, fields, view, role, layout tab, page, two front components)
stand-in/server.mjs      the stand-in for the warehouse engine (Node, no dependencies)
tools/seed-devices.mjs   writes a few devices into Twenty through the REST API (lane one)
tools/posix-relative-preload.cjs   Windows only: the path.relative workaround (docs/upstream/07, section 6)
tools/cdp.mjs            a small Chrome DevTools driver used to look at the pages without an extension
probes/                  the question-1 experiments (identity probe, OAuth flow) - evidence, not part of the install
```

## Run it

Everything below is Git Bash on Windows; on macOS/Linux skip the preload.
`YARN_IGNORE_PATH=1` is needed only inside this fork's tree: the fork root has
a `.yarnrc.yml` that points at a Yarn release which a sparse checkout does not
contain.

```bash
cd eck/wms-app
export YARN_IGNORE_PATH=1 COREPACK_ENABLE_DOWNLOAD_PROMPT=0
corepack yarn install                              # the application's own dependencies
(cd tools/cli && npm i)                            # the twenty CLI, pinned to 2.59.0
TW="node tools/cli/node_modules/twenty/dist/cli.cjs"

export TWENTY_API_URL=http://127.0.0.1:3410        # the server
export TWENTY_API_KEY="$(cat <key-file>)"          # never echo it
export NODE_OPTIONS="--require $(pwd -W)/tools/posix-relative-preload.cjs"   # Windows only

$TW auth status                                    # Signed in API key / valid
$TW app typecheck --no-input
$TW app build
$TW app apply --create --no-input                  # 72 added on a clean workspace
unset NODE_OPTIONS
node tools/seed-devices.mjs                        # lane one: devices written into Twenty

# the stand-in, loopback only
cd stand-in && PORT=3470 REQUIRE_CALLER=1 TWENTY_URL=$TWENTY_API_URL node server.mjs
```

Open a seeded company (for example
`$TWENTY_API_URL/object/company/20202020-a000-4485-94de-70c2a98daef2`) and the
**Warehouse** tab; the **Warehouse** entry in the navigation is the overview.

Take it out again:

```bash
node tools/seed-devices.mjs --remove               # optional: uninstall removes the data too
$TW app uninstall --yes --no-input
# the registration is kept; remove it with the workspace API key:
#   POST $TWENTY_API_URL/metadata  {"query":"{ findManyApplicationRegistrations { id name } }"}
#   POST $TWENTY_API_URL/metadata  {"query":"mutation { deleteApplicationRegistration(id:\"<id>\") }"}
```
