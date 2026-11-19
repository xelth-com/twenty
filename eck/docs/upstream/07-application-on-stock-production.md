# Upstream facts 07 - what an application can do on a stock production installation (experiment)

Observed on 2026-11-18 against stock Twenty v2.59.3 (official image, NODE_ENV=production, LOGIC_FUNCTION_TYPE unset, seeded with upstream's development seed), using the twenty CLI 2.59.0 and 2.60.0 from Windows. Source references are to upstream v2.60.0 and are marked as read, not observed. Re-run the experiment after an upstream merge that touches the application platform; a stale line here is worse than a missing one.

## 1. Summary

- **Can:** with an API key, the CLI registers, installs and syncs an application. Its object, fields, relation to a standard object, view, navigation entries and front component all exist and work. The front component renders and reads Twenty's REST API as the signed-in user.
- **Cannot:** its logic functions never execute, whether triggered by the HTTP route or by a record event.

Three sentences matter most for a design:

1. Logic functions never run, and nothing says so at install time.
2. A front component reaches an outside origin through the browser's own `fetch`, when that origin answers with a matching `Access-Control-Allow-Origin`.
3. Such calls carry `Origin: null` and no Twenty credentials.

## 2. Observations

The test application declared:
- an object `device` with `serialNumber` (TEXT), `model` (TEXT), `status` (SELECT: IN_STOCK / IN_REPAIR / SHIPPED) and a MANY_TO_ONE relation to `company`;
- a view and a VIEW navigation item;
- a logic function `device-history` with `httpRouteTriggerSettings {path:'/device-history', httpMethod:'GET', isAuthRequired:false}`;
- a logic function `on-device-created` with `databaseEventTriggerSettings {eventName:'device.created'}`;
- the template's `health-check`;
- a front component on a STANDALONE_PAGE page layout with a PAGE_LAYOUT navigation item.

| Mechanism | Observed result | Evidence (command and key line of output) |
|---|---|---|
| CLI authentication | Works with an API key, no browser sign-in needed | `TWENTY_API_URL`/`TWENTY_API_KEY` set; `twenty auth status` → `Signed in API key` / `Status valid`; `twenty doctor` → `[PASS] metadata-api: The metadata endpoint accepted the configured credentials.` |
| `app init`, `app typecheck`, `app build` | Work, with a warning | `app init` → `! Building apps is only supported on macOS and Linux. On Windows, work inside WSL 2.`; `app build` → `✓ Built WMS probe … 3 logic functions · 1 front component` |
| `app plan` before the first install | Refused | `✗ This app must be registered in this workspace before its changes can be planned.` |
| `app apply --create` on Windows, CLI 2.59.0 unmodified | Fails after registering and installing | `Registering the app…` / `Installing the development app…` then `✗ Validation failed for 3 logicFunctions, 1 frontComponent` / `Built handler path is invalid (Resource path must not contain backslashes)`. The manifest from `app build --json` has `"builtHandlerPath":"src\\logic-functions\\….mjs"`. CLI 2.60.0 builds the same backslash paths. |
| `app apply --create` with the `path.relative` preload (section 6) | Succeeds; no warning that logic functions are disabled | `Plan: 70 to add, 0 to change, 0 to destroy.` … `✓ Applied WMS probe to http://localhost:3410 … 70 added · 0 changed · 0 deleted · 13 files uploaded` |
| Object and fields | Exist | `/metadata` `objects{… fields{name type relation{type targetObjectMetadata{nameSingular}} options}}` → `device`: `status SELECT IN_STOCK/IN_REPAIR/SHIPPED`, `serialNumber TEXT`, `model TEXT`, `company RELATION MANY_TO_ONE->company` |
| Inverse relation on the standard object | Exists | Same query → `company`: `devices RELATION ONE_TO_MANY->device` |
| View | Exists, plus two the platform added | `getViews(objectMetadataId)` → `All devices` (ours), `Device Record Page Fields`, `All Devices` (key `INDEX`) |
| Navigation entries | Exist, owned by the application | `navigationMenuItems` → `Devices` type `VIEW`; `WMS probe` type `PAGE_LAYOUT`, position -1 |
| Record through REST, with the relation | Works both ways | `POST /rest/devices {"serialNumber":"SN-PROBE-0001",…,"companyId":"20202020-a000-…"}` → `createDevice` with `companyId` set. `GET /rest/devices/<id>?depth=1` → `company= Housecall Pro`. `GET /rest/companies/<id>?depth=1` → `devices= ["SN-PROBE-0001"]` |
| Logic functions installed | Listed | `findManyLogicFunctions` → `on-device-created` (`databaseEventTriggerSettings {"eventName":"device.created"}`), `health-check`, `device-history` (`{"path":"/device-history","httpMethod":"GET","isAuthRequired":false}`) |
| HTTP route `GET /s/device-history` | 403, with or without an Authorization header | `{"statusCode":403,"error":"Error","messages":["Logic function execution failed for f04de39c-…"],"code":"FORBIDDEN_EXCEPTION"}`. The workspace and function were resolved (the id is ours). `isApplicationStopped(applicationUniversalIdentifier)` → `false`, so the cause is not a stopped app. |
| Record-event trigger on device created | Nothing observable | `twenty app logs` ran across the `POST /rest/devices`; the output was only `Watching WMS probe logs on http://localhost:3410. New executions only.` The REST create succeeded normally, with no error to the caller. |
| `twenty app exec` with an API key | Refused by the CLI | `✗ Running logic functions requires a signed-in user. API keys cannot execute them.` |
| Front component installed | Listed | `frontComponents` → `WMS probe` (applicationId of the app) |
| Front component rendered | Yes, in Chrome | Signed in with the seed's demo user. The PAGE_LAYOUT nav item opened `/page/<pageLayoutId>` and showed `WMS probe: fetch probe is alive.` The same five results came back after a reload. |
| Fetch (a): Twenty REST via `new RestApiClient().get('/rest/companies', {query:{limit:1}})` | OK | `OK {"data":{"companies":[{"id":"20202020-a000-4485-94de-70c2a98daef2",…` |
| Fetch (b): own route via `RestApiClient().get('/s/device-history')` | 403 | `ERROR RestApiClientError: Request to http://localhost:3410/s/device-history failed with status 403 Forbidden … "Logic function execution failed for f04de39c-…","code":"FORBIDDEN_EXCEPTION"` |
| Fetch (c): `fetch('https://example.com/')` | Failed | `ERROR TypeError: Failed to fetch`. From a shell, `curl -I -H "Origin: null" https://example.com/` returns no `Access-Control-Allow-Origin`. |
| Fetch (d): `fetch('https://httpbin.org/get')` | OK | `OK status 200, 568 chars: { "args": {}, "headers": { "Accept": "*/*", …`. From a shell, httpbin answers `access-control-allow-origin: null` and `access-control-allow-credentials: true` to `Origin: null`. |
| Fetch (e): plain `fetch(client.resolveUrl('/rest/companies?limit=1'))` with no token | Reached Twenty, unauthenticated | `OK status 403, 92 chars: {"statusCode":403,"messages":["Missing authentication token"],"error":"FORBIDDEN_EXCEPTION"}` |
| Page Content-Security-Policy | No `connect-src` | `curl -sI http://localhost:3410/` → `Content-Security-Policy: frame-ancestors 'self'; object-src 'none'; base-uri 'self'; manifest-src 'self'` |
| Uninstall | Removes everything except the registration | `twenty app uninstall --yes` → `✓ Uninstalled WMS probe …` / `Its registration is kept, so twenty app apply can install it again.` Afterwards `findManyApplicationRegistrations` still listed `WMS probe`; `deleteApplicationRegistration(id)` → `true` removed it. |

The browser tab's network log (Claude in Chrome) did not show the component's requests. The fetches run in a worker inside a sandboxed iframe, so the outcomes above are what the component itself reported.

## 3. Read in source, not observed

- **Default driver.** `LOGIC_FUNCTION_TYPE` defaults to `LOCAL` only when `NODE_ENV` is `development`, otherwise `DISABLED`: `packages/twenty-server/src/engine/core-modules/twenty-config/config-variables.ts:811-814`.
- **Driver choice.** The factory picks `DisabledDriver` / `LocalDriver` / `LambdaDriver` from that variable: `packages/twenty-server/src/engine/core-modules/logic-function/logic-function-drivers/logic-function-driver.factory.ts:55-89`.
- **The disabled driver's error.** `execute()` throws `'Logic function execution is disabled. Set LOGIC_FUNCTION_TYPE to LOCAL or LAMBDA to enable.'` with code `LOGIC_FUNCTION_DISABLED`: `…/logic-function-drivers/drivers/disabled.driver.ts:27-31`.
- **HTTP route mapping.** The route trigger maps `LOGIC_FUNCTION_DISABLED` to `FORBIDDEN_EXCEPTION` (`…/logic-function-trigger/triggers/route/route-trigger.service.ts:241-242`). It then throws the generic `Logic function execution failed for <id>` (`:347-349`), so the real reason never reaches the caller.
  - A stopped application raises the same code (`…/logic-function-executor/logic-function-executor.service.ts:375-387`). That is why the observation checked `isApplicationStopped`.
- **Event triggers.** The job runner returns silently on `LOGIC_FUNCTION_DISABLED`, without failing or retrying the job: `…/logic-function-trigger/logic-function-job-runner.service.ts:83-88`. This explains the absent trace.
- **Front-component fetch.** The worker's `fetch` is wrapped. URLs whose origin is in `proxiedOrigins` go through the host; every other URL goes to the worker's native `fetch` unchanged: `packages/twenty-front-component-renderer/src/remote/worker/fetch-proxy/utils/installHostFetchProxy.ts:19-20`, `isUrlFromProxiedOrigin.ts:7-9`.
  - The "allow-list" is a routing list, not a block.
  - Upstream's docs say the same: "Other origins leave the sandbox with `Origin: null`, so a third-party API answers only if it sends `Access-Control-Allow-Origin: *`" (`packages/twenty-docs/developers/extend/apps/layout/front-components.mdx:1190-1193`). Observed: a reflected `null` also works.
- **Iframe.** The sandbox iframe is `sandbox="allow-scripts"` with `srcdoc` (an opaque origin): `packages/twenty-front-component-renderer/src/remote/sandbox/utils/createFrontComponentSandboxIframe.ts:1-17`.
- **Identity inside a component.** `RestApiClient` in a front component always acts as the viewing member. `runAs: 'application'` throws there (`front-components.mdx:428-430`). `/s/...` calls are authenticated with an injected `TWENTY_APP_ACCESS_TOKEN` (`front-components.mdx:364,395,420-423`).
- **Windows.** Upstream's docs state app building is supported on macOS and Linux only, and say to use WSL 2 on Windows: `packages/twenty-docs/developers/extend/apps/getting-started/quick-start.mdx`, the "Before you start" note.

## 4. What an application author hits

- **The Windows CLI fails.**
  - Both CLI versions (2.59.0, 2.60.0) write manifest resource paths with backslashes (`sourceHandlerPath`, `builtHandlerPath`, `sourceComponentPath`, `builtComponentPath`, `filePath`). The server rejects them: `Resource path must not contain backslashes`.
  - Workaround used: a Node `--require` preload that makes `path.relative` return forward slashes (section 6). With it, apply succeeds unchanged.
  - Upstream's own answer is WSL 2. On the test machine, WSL had no Linux Node, and its NAT networking could not reach the Windows-side `localhost` tunnel, so WSL was not used.
- **A failed first apply leaves partial state.** `apply --create` registers the app and installs a development application before the manifest is validated. After a validation failure, the registration and the app exist in the workspace. The next `apply` continues from that state.
- **`plan` refuses before the first install.** You cannot preview the first install. The first `apply --create` prints the plan and applies it in one step.
- **No warning at install.** Installing an app with HTTP-route and event-triggered logic functions on a server whose driver is DISABLED succeeds silently. The author finds out only from a generic `403 FORBIDDEN_EXCEPTION` on the route, or from silence for event triggers.
- **Docs, template and examples disagree in three places:**
  1. **Event trigger shape.** The logic-functions guide's own sample uses `eventTriggerSettings {on:'recordEvent', objectUniversalIdentifier, action:'created'}` (commented out). Its note says `databaseEventTriggerSettings {eventName}` "is still accepted, but will be removed". The examples (`twenty-apps/fixtures/rich-app/.../on-post-card-created.function.ts`, `public/call-recorder`) use `databaseEventTriggerSettings {eventName:'postCard.created'}`. The experiment used the examples' form and it was accepted.
  2. **Role definition.** The examples pin `twenty-sdk` 2.13.0 (hello-world) or 2.31.0 (postcard) and use `defineRole({canReadAllObjectRecords…})`. The 2.59.0 template from `twenty app init` uses `defineApplicationRole({recordsPermissions:{…}})`. The experiment kept the template's form.
  3. **Node version.** `examples/postcard` and `examples/hello-world` declare `engines.node: ^26.5.1`. The 2.59.0 template and the CLI docs accept `^24.5.0 || ^26.5.1`. The experiment ran on Node 24.13.
- **What an API key can and cannot do.**
  - Can: `auth status`, `doctor`, `app plan`, `app apply --create`, `app uninstall`, `app logs` (it starts watching), and the metadata/REST calls used here.
  - Cannot: `app exec`, which needs a signed-in user.
- **Apply creates extra metadata.** 70 additions came from a manifest of about a dozen entities. For a new object the platform adds:
  - a system `name` field (the created record has `"name":""`);
  - an `INDEX` view (`All Devices`);
  - a `Device Record Page Fields` view;
  - a record page layout with tabs and widgets (timeline, form fields per field);
  - plus the scaffold's own page layout and nav item.
- **Uninstall keeps the registration.** `twenty app uninstall` removes the app's objects, fields (including the inverse field on `company`), data, views, nav items, logic functions and front components. The application registration stays, and only `deleteApplicationRegistration(id)` on `/metadata` removes it.
- **`npm` vs Yarn.** The template declares `"npm": "please-use-yarn"` and Yarn 4.18.1. With a global Yarn 1, `corepack yarn install` works without enabling Corepack globally.

## 5. What an operator would have to change

- **Logic functions:** set `LOGIC_FUNCTION_TYPE=LOCAL` or `LOGIC_FUNCTION_TYPE=LAMBDA` (`packages/twenty-server/src/engine/core-modules/twenty-config/config-variables.ts:811`).
  - For `LAMBDA`, also `LOGIC_FUNCTION_LAMBDA_REGION` (`:842`), `LOGIC_FUNCTION_LAMBDA_ROLE` (`:852`), and optionally `LOGIC_FUNCTION_LAMBDA_SUBHOSTING_ROLE` (`:863`).
  - `LOCAL` runs functions in a spawned Node child process with `--permission` flags; it is not an isolate (see facts 03).
  - Not tried; the experiment did not change the server.
- **Browser-side calls from a front component:** nothing to change in Twenty. The outside service must answer with `Access-Control-Allow-Origin: null` or `*` (observed: reflecting `null` with credentials allowed works).

## 6. Reproducing it

Prerequisites:
- Node 24.5+ and Corepack (bundled with Node 24).
- A Twenty server reachable at `$TWENTY_API_URL`.
- An API key for the workspace in `$TWENTY_API_KEY`.
- A browser with the workspace's demo sign-in.

On macOS/Linux, skip the preload. Every command below is Bash (Git Bash on Windows).

```bash
export TWENTY_API_URL=http://localhost:3410        # the server under test
export TWENTY_API_KEY="$(cat <key-file>)"          # never echo it

# Check access
curl -s -H "Authorization: Bearer $TWENTY_API_KEY" "$TWENTY_API_URL/rest/companies?limit=1" | head -c 200

# CLI, pinned, local to the work dir
mkdir -p <work-dir> && cd <work-dir>
npm init -y >/dev/null && npm i twenty@2.59.0
npx twenty --version
npx twenty auth status          # expect: Signed in API key / Status valid

# Scaffold and install dependencies
npx twenty app init wms-probe --display-name "WMS probe"
cd wms-probe
COREPACK_ENABLE_DOWNLOAD_PROMPT=0 corepack yarn install
```

Windows only: the `path.relative` preload. Save it as `<work-dir>/posix-relative-preload.cjs`:

```js
const path = require('path');
const original = path.relative;
path.relative = (...args) => original(...args).replace(/\\/g, '/');
require('module').syncBuiltinESMExports();
```

Then `export NODE_OPTIONS="--require <work-dir>/posix-relative-preload.cjs"` in every shell that runs `twenty app build|plan|apply`. Check it with `npx twenty app build --json | grep -o '"builtHandlerPath":"[^"]*"'`: the paths must use `/`.

Application sources to add to the scaffold. Every new universal identifier is a fresh UUID v4, e.g. `node -e "console.log(require('crypto').randomUUID())"`.
- `src/objects/device.object.ts`:
  - `defineObject` with `nameSingular:'device'`, `namePlural:'devices'`, `labelIdentifierFieldMetadataUniversalIdentifier` pointing at `serialNumber`;
  - fields `serialNumber` and `model` (`FieldType.TEXT`);
  - `status` (`FieldType.SELECT`, `defaultValue: "'IN_STOCK'"`, three options each with its own UUID `id`, `value`, `label`, `position`, `color`).
- `src/fields/company-on-device.field.ts`:
  - `defineField` on the device, `type: FieldType.RELATION`, `name:'company'`;
  - `relationTargetObjectMetadataUniversalIdentifier: STANDARD_OBJECT_UNIVERSAL_IDENTIFIERS.company.universalIdentifier`;
  - `relationTargetFieldMetadataUniversalIdentifier: <devices-on-company id>`;
  - `universalSettings {relationType: RelationType.MANY_TO_ONE, onDelete: OnDeleteAction.SET_NULL, joinColumnName:'companyId'}`.
- `src/fields/devices-on-company.field.ts`: `defineField` on `STANDARD_OBJECT_UNIVERSAL_IDENTIFIERS.company.universalIdentifier`, `name:'devices'`, the inverse ids, `relationType: RelationType.ONE_TO_MANY`. The pattern is `twenty-apps/examples/postcard/src/fields/*.field.ts`.
- `src/views/all-devices.view.ts`: `defineView` with `objectUniversalIdentifier` and `fields[]` (each with its own UUID, `fieldMetadataUniversalIdentifier`, `position`, `isVisible`, `size`).
- `src/navigation-menu-items/devices.navigation-menu-item.ts`: `defineNavigationMenuItem` with `type: NavigationMenuItemType.VIEW` and `viewUniversalIdentifier`.
- `src/logic-functions/device-history.ts`: `defineLogicFunction`, a handler returning a fixed JSON object, and `httpRouteTriggerSettings {path:'/device-history', httpMethod:'GET', isAuthRequired:false}`.
- `src/logic-functions/on-device-created.ts`: `defineLogicFunction`, a handler that logs `payload.recordId`, and `databaseEventTriggerSettings {eventName:'device.created'}`.
- `src/front-components/main-page.tsx`: replace the template's component and keep its `universalIdentifier`, so the scaffold's page layout and nav item show it. On mount, run in `Promise.all`, catching each:
  - `new RestApiClient().get('/rest/companies', {query:{limit:1}})`;
  - `new RestApiClient().get('/s/device-history')`;
  - `fetch('https://example.com/')`;
  - `fetch('https://httpbin.org/get')`;
  - `fetch(client.resolveUrl('/rest/companies', {query:{limit:1}}))`.

  Render one `<p>` per outcome (status and first 120 characters, or the error name, message, status and body).

Build, install and check:

```bash
npx twenty app typecheck
npx twenty app build
npx twenty app apply --create --no-input     # expect: ✓ Applied … 70 added

# Data model
curl -s -H "Authorization: Bearer $TWENTY_API_KEY" -H "Content-Type: application/json" "$TWENTY_API_URL/metadata" \
  -d '{"query":"{ objects(paging:{first:200}) { edges { node { id nameSingular fields(paging:{first:80}) { edges { node { name type relation { type targetObjectMetadata { nameSingular } } options } } } } } } }"}'
# then: getViews(objectMetadataId:"<device object id>"), navigationMenuItems, findManyLogicFunctions, frontComponents, findManyApplications

# Record with relation
curl -s -X POST -H "Authorization: Bearer $TWENTY_API_KEY" -H "Content-Type: application/json" "$TWENTY_API_URL/rest/devices" \
  -d '{"serialNumber":"SN-PROBE-0001","model":"ProbeModel X","status":"IN_REPAIR","companyId":"<a company id>"}'
curl -s -H "Authorization: Bearer $TWENTY_API_KEY" "$TWENTY_API_URL/rest/devices/<device id>?depth=1"

# Logic functions
curl -s -i "$TWENTY_API_URL/s/device-history"
curl -s -H "Authorization: Bearer $TWENTY_API_KEY" -H "Content-Type: application/json" "$TWENTY_API_URL/metadata" \
  -d '{"query":"{ isApplicationStopped(applicationUniversalIdentifier:\"<app universal id>\") }"}'
timeout 60 npx twenty app logs --no-input &     # start before creating a device
npx twenty app exec --name device-history --no-input   # refused for API keys
```

Front component: open `$TWENTY_API_URL` in a browser and sign in with the seed's demo user. Open the app's navigation item (`WMS probe`), which goes to `/page/<pageLayoutId>`, and read the five outcome lines. Reload once to confirm they repeat.

Clean-up:

```bash
curl -s -X DELETE -H "Authorization: Bearer $TWENTY_API_KEY" "$TWENTY_API_URL/rest/devices/<device id>"
npx twenty app uninstall --yes --no-input
curl -s -H "Authorization: Bearer $TWENTY_API_KEY" -H "Content-Type: application/json" "$TWENTY_API_URL/metadata" \
  -d '{"query":"{ findManyApplicationRegistrations { id name universalIdentifier } }"}'
curl -s -H "Authorization: Bearer $TWENTY_API_KEY" -H "Content-Type: application/json" "$TWENTY_API_URL/metadata" \
  -d '{"query":"mutation { deleteApplicationRegistration(id:\"<registration id>\") }"}'
# Verify: findManyApplications, findManyLogicFunctions, frontComponents, navigationMenuItems,
#         no `device` object, no `devices` field on company, GET /rest/devices → "object 'devices' not found"
```

Using environment variables writes nothing to `~/.twenty/config.json`.

## Not determined

1. **How a front component can prove to an outside service which Twenty user or workspace is calling.** The calls observed were anonymous (`Origin: null`, no credentials).
   - Read, not observed: the component can obtain the viewing user's id with `useUserId` (`packages/twenty-sdk/src/sdk/front-component/index.ts:27`), but a self-reported id proves nothing.
   - Read, not observed: `RestApiClient` holds a user-scoped access token for Twenty (`front-components.mdx:364,395,428-430`).
   - Whether that token can be read by component code and forwarded, so the outside service could verify it by calling Twenty back, was not checked. Nor was whether Twenty offers any signed assertion meant for third parties. The app OAuth endpoints (`/oauth/*`, facts 03 section 1) are the other lead.
2. **Whether a front component can be placed on a standard object's record page, such as a company's.** Read, not observed, in two parts:
   - A `RECORD_PAGE` page layout with a `FRONT_COMPONENT` widget is declared for a custom object in `packages/twenty-apps/examples/postcard/src/page-layouts/post-card-record-page.page-layout.ts`.
   - An app declares a `RECORD_PAGE` layout on a standard object (`opportunity`) in `packages/twenty-apps/internal/real-estate/src/page-layouts/opportunity.page-layout.ts:16-18`, but with `FIELDS` widgets only.
   - The combination (front-component widget on `company`'s record page) and how it merges with the workspace's existing company layout were not tried.
3. **Whether application variables are readable from a front component.** Read, not observed:
   - Yes for non-secret variables, via `getApplicationVariable` from `twenty-sdk/front-component` (`front-components.mdx:598-628`; `packages/twenty-sdk/src/sdk/front-component/index.ts:5`).
   - Secret variables (`isSecret: true`) are not exposed to front components (`front-components.mdx:621`).
   - Values are those injected when the component loaded (`:632`).
4. **Whether logic functions run with `LOGIC_FUNCTION_TYPE=LOCAL` on a production-mode server.** Facts 03 found no hard block. Not tried, by design.
5. **Whether `/s/...` routes are reachable on a per-workspace domain on self-hosted servers.** `client-config` reported `"publicFunctionDomain":null` here; the route resolved the workspace from `localhost`. Behaviour with multiple workspaces and subdomains was not checked.
6. **What the event trigger's queue job looked like.** It was not observed at all (no worker log access). The source says it returns silently.
