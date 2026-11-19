# Upstream facts 09 - a warehouse panel on a company's page in stock Twenty, and who is asking (experiment R2)

Observed on 2026-11-18 against the reference stack, stock Twenty v2.59.3 (official image, NODE_ENV=production, seeded with upstream's development seed, workspace `Apple`, sign-in `tim@apple.dev`), with the twenty CLI 2.59.0 and `twenty-sdk` 2.59.0 from Windows. Source references (marked **read, not observed**) are to the upstream tree at `twenty/v2.60.0` plus the 49 commits of the fork's checkout, and name file and line. Evidence files are in `eck/wms-app/probes/evidence/`; screenshots in `eck/wms-app/screenshots/` (demo data only, not committed). Re-run after an upstream merge that touches the application platform, the front-component renderer or the OAuth module.

Scope: the three questions of `eck/docs/wp/R2-thin-shell.md` (who is asking; a panel on a standard object's record page; building on Linux) and the demonstration `eck/wms-app/`. Nothing here recommends an identity mechanism: that is a security decision.

## 1. Summary

1. **A front component can read a token, and it is not the member's login token.** `process.env.TWENTY_APP_ACCESS_TOKEN` inside the component is an **application access token** (ES256 JWT, 30 minutes) that carries `applicationId`, `workspaceId`, `userId` and `userWorkspaceId`. It is the very token `RestApiClient` uses. Sent to Twenty from outside, it authenticates as that member, held to the application's role. It is **not verifiable offline**: Twenty publishes no public key, so an outside service verifies it only **by calling Twenty back** with it.
2. **OAuth works on a self-hosted Twenty without any operator action**: an outside service registers itself (`POST /oauth/register`, no credentials), a member approves once on `/authorize`, and the service holds a token bound to that member and workspace plus a 60-day refresh token. That is the strongest and longest-lived of the mechanisms.
3. **Front-component widget on `company`'s record page: yes, as a tab.** `definePageLayoutTab` on the standard company layout adds one tab and leaves Twenty's page alone. A `definePageLayout` of type `RECORD_PAGE` for `company` **replaces the whole page** for every member (observed): the standard tabs disappear.
4. **Both lanes work in the demonstration**: devices written into Twenty and read as the member; the live answer of an outside service for the same company, in the same panel, with the caller verified by the service through Twenty.
5. **No Linux environment is available** (question 3).

## 2. Question 1 - who is asking

### 2.1 What component code can and cannot get hold of

Probe: `eck/wms-app/probes/who-is-asking.front-component.tsx.txt`, installed as the widget of the company page; its report is `probes/evidence/component-probe-report.txt`.

| Item | Observed | Evidence |
|---|---|---|
| `process.env` keys inside the component | `TWENTY_API_URL`, `TWENTY_APP_ACCESS_TOKEN`, `TWENTY_FUNCTIONS_URL`, `applicationVariables`. No `TWENTY_API_KEY`, no `TWENTY_APP_APPLICATION_ACCESS_TOKEN` | `envKeys`, `apiKeyEnvPresent: false`, `appApplicationTokenPresent: false` |
| `TWENTY_APP_ACCESS_TOKEN` | Present, 612 characters, readable and forwardable | `appTokenPresent: true`; the probe sent it as `Authorization: Bearer` to the stand-in, which received it (`probe-server-lane-A.log`) |
| What the token says | `{"alg":"ES256","kid":"e41f9a55-..."}` / `{sub=applicationId=<our app>, workspaceId=20202020-1c25-..., type:"APPLICATION_ACCESS", userWorkspaceId, userId=20202020-9e3b-..., iat, exp}`; `exp - iat = 1800` | `appTokenClaims` |
| `runAs: 'application'` in a component | Throws `Missing application access token. Set the TWENTY_APP_APPLICATION_ACCESS_TOKEN ...` | `runAsApplication` |
| `requestAccessTokenRefresh()` (host API) | Returned a token with the **same** claims, `sameAsCurrent: true` (the token was still valid) | `refreshReturned` |
| The member's login session (`tokenPair` cookie, access/refresh token) | **Not reachable**: `document.cookie` has length 0; `parent !== globalThis`, `top !== globalThis`; `location` is `blob:null/...`; `localStorage` and `sessionStorage` are host-provided stores (their keys are the Storage API's methods) | `cookieLength: 0`, `parentIsSelf: false`, `topIsSelf: false`, `location`, `localStorageKeys` |
| `useFrontComponentExecutionContext` | `frontComponentId`, `userId`, `recordId`, `selectedRecordIds`, `selectedRecordsFilter`, `selectedObjectMetadata {id,nameSingular,namePlural}`, `timelineActivityId`, `toolCall`, `colorScheme`, `locale`, `location {pathname,search,hash,origin}` | `contextKeys`, `context` |
| `useUserId()` | `20202020-9e3b-46d4-a556-88b9ddc2b034` (Tim Apple's user id). A self-reported id: the stand-in received it as `x-twenty-claim: userId=...` and can check nothing from it | `probe-server-lane-A.log` lane B |
| Host API keys | `closeSidePanel, copyToClipboard, enqueueSnackbar, navigate, openCommandConfirmationModal, openSidePanelPage, requestAccessTokenRefresh, storageClear, storageDelete, storageSet, unmountFrontComponent, updateProgress, uploadFile`. Nothing that hands out a session or a signed assertion | `hostApiKeys` |
| A call to the outside service with no credentials | Arrives with `Origin: null`, no cookie, no Authorization | lane C in the same log |

### 2.2 The mechanisms

| | Mechanism | Works? | What the outside service learns | How it can verify | What it holds if compromised | Evidence |
|---|---|---|---|---|---|---|
| **a** | The viewing member's Twenty token, forwarded | **Partly: there is no such token in a component.** What a component holds is the application token bound to the member (row **b**). The member's login token cannot be read (2.1) | - | - | - | 2.1 |
| **b1** | The component's application token, forwarded as `Authorization: Bearer` | **Works** | Without calling anyone: the claims, which are **unverified** (a self-reported JWT). After calling Twenty back: `currentUser {id, email, currentWorkspace {id, displayName}}` = `tim@apple.dev`, workspace `Apple` | **Only by calling Twenty back.** `POST /metadata {currentUser}` with the token answered 200 with the member and the workspace. `POST /graphql {currentUser}` is a schema error (`Cannot query field "currentUser"`): use `/metadata`. No JWKS endpoint (`/.well-known/jwks.json` 404, `/.well-known/openid-configuration` 404). The public keys are listed only by the admin panel (read, below) | Every token it received while it is valid: **30 minutes each**, usable against Twenty as that member and held to the application's role (next paragraph). With the template's broad role (`canReadAllRecords`, `canUpdateAllRecords`, destroy refused) the token read `companies`, `people`, `messages`, `workspaceMembers`, and **created** a record that Twenty logged as `createdBy {source:MANUAL, workspaceMemberId:<Tim>}`; DELETE answered 403. With a role that grants only `device` read, the same token read `devices`, got 403 on `companies`, `people` and on creating a device, but still read `workspaceMembers` and `messages` (200). After the application was uninstalled the same token answered 401 `APPLICATION_NOT_FOUND` on every call | `probe-server-lane-A.log`, `probe-server-recheck.log`; the three runs quoted in 2.3 |
| **b2** | The application's own token, no member: `client_credentials` with the registration's client secret | **Works** (needs an operator-side step: someone with the workspace API key, or a settings member, rotates the registration's secret) | Application and workspace only: claims `{sub=applicationId, applicationId, workspaceId, type:APPLICATION_ACCESS}`, no `userId`. `POST /metadata {currentUser}` answers `This endpoint is not available to this caller` | Same as b1 (call Twenty back); the call identifies no member | The client secret: a standing token source for the application's role, with no member. With the template's broad role the token read `companies` and `messages`. (Run once, with the broad role: `client_credentials 200 expires_in 1800`) | run in 2.3, row b2 |
| **c** | OAuth authorization-code + PKCE, outside service as a **public client** | **Works, with nothing for the operator to do** | The same claims as b1 (member, workspace, application) plus `scope: "api profile"`. `POST /oauth/introspect` for a public client answers `active, sub (the application), client_id, scope, aud (the workspace id), iss` and **not the member** | Call Twenty back, or `/oauth/introspect` (workspace and scope only; `iss` came back as `http://localhost:3410` although the request went to `127.0.0.1:3410`, from the server's configured URL) | **The 60-day refresh token** (`exp - iat = 5184000` s) = renewable access as the member, held to the OAuth application's role, until revoked. The access token is 30 minutes. The same token read `companies` and `messages` and **created a record** as the member | `probes/evidence/oauth-authorization-code.run.log` |
| **d** | Anything Twenty signs for third parties | **Nothing usable the other way round.** Twenty signs outbound webhooks with HMAC-SHA256 over `<timestamp>:<body>` using a per-webhook secret (a message **from** Twenty about an event, not an assertion about a member). The one JWT-based identity assertion in the server is for the server administrator, inbound | - | - | - | **read, not observed**: `engine/metadata-modules/webhook/jobs/call-webhook.job.ts:38-45,89-96`; `engine/core-modules/auth/identity-assertion/` (`server-admin-identity-assertion.service.ts`) |

The roles and what a token may do, in one sentence: the docs say the component's token is **the intersection** of the application's role and the signed-in member's role (`packages/twenty-docs/developers/extend/apps/layout/front-components.mdx:676`, **read**); the three runs above are consistent with it (a narrower application role narrowed the token), but with a single admin demo member only the application's side of the intersection could be varied, so the member's side was **not observed**.

### 2.3 The runs behind the table

**b1, the component's token, called back from the stand-in** (`eck/wms-app/probes/probe-server.mjs`, `/v1/probe?lane=A`; the token itself is never logged, only its length and a hash prefix).

Template role (broad), 21:33 UTC:
```
200 POST /metadata currentUser    {"data":{"currentUser":{"id":"20202020-9e3b-...","email":"tim@apple.dev","currentWorkspace":{"id":"20202020-1c25-...","displayName":"Apple"}}}}
200 GET /rest/companies?limit=1   {"data":{"companies":[{"id":"20202020-a000-...","name":"Housecall Pro",...
200 GET /rest/people?limit=1      200 GET /rest/messages?limit=1      200 GET /rest/workspaceMembers?limit=1
201 POST /rest/devices (create)   {"data":{"createDevice":{"id":"1f480536-...","serialNumber":"R2-TOKEN-WRITE-TEST",...,"createdBy":{"source":"MANUAL","workspaceMemberId":"20202020-0687-...","name":"Tim Apple"...
403 DELETE /rest/devices/:id      {"statusCode":403,"messages":["Entity performing the request does not have permission"],"code":"PERMISSION_DENIED"}
```
Role with `device` read only, 21:49 UTC (`probe-server-lane-A.log`):
```
200 POST /metadata currentUser ...          403 GET /rest/companies?limit=1      403 GET /rest/people?limit=1
200 GET /rest/workspaceMembers?limit=1      200 GET /rest/messages?limit=1       200 GET /rest/devices?limit=1
403 POST /rest/devices (create)
```
After `twenty app uninstall`, 22:13 UTC (`probe-server-recheck.log`): every call `401 {"messages":["Application not found"],"error":"APPLICATION_NOT_FOUND"}`; `/metadata` answers 200 with an `errors` entry `Application not found`. The token had about 10 minutes left: **expiry itself was not observed**.

**b2**, with the broad role: `rotateApplicationRegistrationClientSecret(id)` answered with a secret; `POST /oauth/token grant_type=client_credentials` answered `200 {"token_type":"Bearer","expires_in":1800,"scope":""}`; claims have no `userId`; `GET /rest/companies` and `/rest/messages` answered 200.

**c**, `probes/oauth-authorization-code.mjs` (output in `probes/evidence/oauth-authorization-code.run.log`):
```
REGISTER 201  {"client_name":"R2 stand-in (probe)","redirect_uris":["http://127.0.0.1:3470/oauth/cb"],"token_endpoint_auth_method":"none","scope":"api profile",...}
CONSENT PAGE TEXT: "Connect R2 stand-in (probe) to Apple ... would like to: Access your workspace data / Read your profile ... redirected to 127.0.0.1:3470 / Cancel / Authorize"
REDIRECTED http://127.0.0.1:3470/oauth/cb?code=<code>&iss=http%3A%2F%2F127.0.0.1%3A3410&state=...      state matches true
TOKEN 200 {"token_type":"Bearer","expires_in":1800,"scope":"api profile", access_token (612 chars), refresh_token (614 chars)}
CLAIMS {"alg":"ES256","kid":"e41f9a55-..."} {sub=applicationId=<the OAuth client's application>, workspaceId, type:"APPLICATION_ACCESS", userWorkspaceId, userId, iat, exp}
REFRESH CLAIMS ... type:"APPLICATION_REFRESH" ... exp - iat = 5184000 (60 days)
metadata currentUser -> tim@apple.dev, Apple          /rest/companies 200   /rest/messages 200   POST /rest/devices 201 (createdBy Tim Apple)
REFRESH GRANT 200 (a new pair)
INTROSPECT (public client) 200 {"active":true,"sub":"<application>","client_id":"...","scope":"api profile","aud":"<workspace id>","iss":"http://localhost:3410"}
```
The consent screen is `screenshots/q1-oauth-consent.png`. The first authorization created an **application** `R2 stand-in (probe)` in the workspace and an `OAUTH_ONLY` registration with `ownerWorkspaceId: null`. `uninstallApplication(universalIdentifier)` with the API key removed the application. The registration is **global**: `deleteApplicationRegistration(id)` with the workspace API key answers `not found`, and `GET /oauth/register/<client_id>` still returns it. It was left behind: see section 6.

### 2.4 Read, not observed (question 1)

- **Where the component's token comes from.** The host calls `generateFrontComponentApplicationTokenPair(applicationId)`, a mutation that needs a member's session (`packages/twenty-server/src/engine/metadata-modules/front-component/front-component.resolver.ts:226-243`, which signs with the member's `userWorkspaceId` and `userId`); the renderer puts the access token into the worker as `TWENTY_APP_ACCESS_TOKEN` (`packages/twenty-front-component-renderer/src/remote/worker/environment/utils/setWorkerEnvironmentVariablesFromRenderContext.ts:28-31`). The refresh token stays on the host; `requestAccessTokenRefresh` returns a new access token (`packages/twenty-client-sdk/src/rest/index.ts:231ff`, `RestApiClient` retries once on 401).
- **Token lifetimes.** `APPLICATION_ACCESS_TOKEN_EXPIRES_IN = '30m'`, `APPLICATION_REFRESH_TOKEN_EXPIRES_IN = '60d'` (`.../twenty-config/config-variables.ts:492,501`).
- **How the server resolves such a token.** It loads the application and the workspace, then the user and the workspace member from the claims; the application must exist (`jwt.auth.strategy.ts:332-429`). That is the 401 `APPLICATION_NOT_FOUND` seen after uninstall.
- **Signing.** Tokens are signed with an asymmetric (EC) key, `kid` in the header (`jwt-wrapper.service.ts:50-69`); public keys are listed to the server administrator by the admin panel (`admin-panel-signing-key.service.ts`), not by a public route. Only the admin panel is known to list them; no public route was found by reading the OAuth, well-known and auth controllers.
- **OAuth.** Dynamic client registration is a public endpoint with rate limiting; it always downgrades the client to a public one without secret (`oauth-registration.controller.ts:54-175`). Scopes are `api` ("Access workspace data according to the assigned role") and `profile` (`application-oauth/constants/oauth-scopes.ts`), a "thin consent boundary": permissions come from the role of the application, not from the scope. Discovery: `/.well-known/oauth-authorization-server` (observed, 200: `grant_types_supported authorization_code, client_credentials, refresh_token`; `code_challenge_methods_supported S256`; `client_id_metadata_document_supported: true`).
- **Permissions logic itself** was **not read**: the file that resolves roles for an application principal is marked `/* @license Enterprise */` and is not to be used. It was opened by mistake for a few lines before the marker was seen and was not used for any statement here; the statements on roles above rest on the observed runs and on the docs.

## 3. Question 2 - a panel on a standard object's record page

Before, after, and after uninstall, as the demo member on the company `Housecall Pro`
(`/object/company/20202020-a000-4485-94de-70c2a98daef2`). The workspace's company record layout is `Default Company Layout` (system), tabs Home (Fields, People, Opportunities), Timeline, Tasks, Notes, Files, Messages, Conversations, Calendar.

| Step | What the application declared | What the member sees | Evidence |
|---|---|---|---|
| Before install | - | Twenty's company page: pinned Home column (fields), tabs Timeline ... Calendar | `screenshots/q2-1-before-company.png` |
| A. After install | `definePageLayout({type:'RECORD_PAGE', objectUniversalIdentifier: company, tabs:[one tab with a FRONT_COMPONENT widget]})` | **The page is replaced.** Only the component fills the page; there is no Home column, no Timeline, Tasks, Notes. The system layout still exists (`isSystemSideEffect: true`), our layout (`isSystemSideEffect: false`) is the one shown. The member can no longer reach the company's fields on that page | `screenshots/q2-2-company-page-replaced-by-own-layout.png`; `getPageLayouts` returned both layouts |
| B. After install | `definePageLayoutTab({pageLayoutUniversalIdentifier: STANDARD_PAGE_LAYOUT_UNIVERSAL_IDENTIFIERS.companyRecordPage.universalIdentifier, title:'Warehouse', position: 80, widgets:[FRONT_COMPONENT]})` | **A new tab "Warehouse" after Calendar on Twenty's own page.** Everything else is as before; the Home column also gained the application's `Devices` relation field row | `screenshots/q2-3-tab-added-to-standard-layout.png`; `getPageLayouts` returned one layout, 9 tabs |
| After uninstall | - | Identical to "before": the page text of both screens differs by nothing but time strings and the other experiment's `eckProbe` rows | `screenshots/q2-4-after-uninstall.png`; text comparison (117 lines each) |

- **Which layout wins when two exist (A).** The front end takes the first record-page layout of the object that is **not** a system one, else the first one (`packages/twenty-front/src/modules/page-layout/states/selectors/recordPageLayoutByObjectMetadataIdFamilySelector.ts:15-24`, **read**). Hence a custom layout hides the system one; it does not merge.
- **Moving a tab between layouts is refused.** Changing `pageLayoutUniversalIdentifier` of an existing tab (from our own layout to the standard one) failed: `Property pageLayoutUniversalIdentifier cannot be updated`. The tab and widget need new identifiers.
- **What the component receives on a record page.** `recordId` / `selectedRecordIds: ["20202020-a000-..."]`, `selectedObjectMetadata {id: f12ef4cf-..., nameSingular: "company", namePlural: "companies"}`, `location {pathname: /object/company/<id>, hash: #<tab>}`, `userId`, `locale: en`, `colorScheme: light`. The component's `frontComponentId` is a per-install id.
- **`widgetAvailability`** on the component (`pageLayoutType: RECORD_PAGE, objectUniversalIdentifiers: [company]`) is declared on the panel so a workspace admin can also add it from the widget picker; the picker was **not tried**.
- **Documented route.** `definePageLayoutTab` is the documented way to add a tab to a standard layout (`packages/twenty-docs/developers/extend/apps/layout/page-layouts.mdx:122-193`, **read**); the earlier experiment (07, "Not determined" 2) had only seen `definePageLayout` for standard objects, in `internal/real-estate`, which re-declares the whole page.

## 4. Question 3 - building on Linux

**No Linux environment available; not set up.** `wsl -l -v` lists `Ubuntu` (version 2, stopped). Started to look, it has no Node (`node: command not found`; `npm`, `yarn` and `corepack` found there are the Windows ones through `/mnt/c`), and the earlier finding (07, section 4) that WSL's NAT networking cannot reach the Windows-side tunnel stands as read, not re-tried. Installing Node into it is system software and was not done.

What could be checked without Linux: whether the Windows preload does anything beyond separators. `twenty app build --json` run with the preload and without it (`probes/evidence/manifest-preload-vs-plain.txt`):

- The unmodified CLI writes a backslash into **three** resource-path keys of the manifest (`sourceComponentPath`, `builtComponentPath`, `filePath`; in the earlier experiment also the handler paths, there being logic functions) plus the application's own absolute `path`. With the preload only `path` (the absolute path of the project on disk) keeps backslashes.
- After turning backslashes into slashes, the two manifests are equal key by key and value by value, **except** `data.contentHash` and `data.durationMilliseconds`. The content hash differs between the two runs; whether it is computed over the path strings was not determined.
- This shows what the workaround changes. It does **not** show that a Linux build produces the same manifest.

## 5. The demonstration

`eck/wms-app/` (MIT; `README.md` there has the commands). Installed on the reference and verified as described below.

- **Application** `Warehouse` (`src/`): object `device` (serial number, model, status, relation to company) with a view and a navigation entry; a **Warehouse tab on the company record page** (B above); a **Warehouse page** in the navigation (standalone page layout, front component); the application role grants read of `device` only; the address of the outside service is the application variable `WMS_ENGINE_URL` (default `http://127.0.0.1:3470`). No logic function.
- **Stand-in** `stand-in/server.mjs` (Node, no dependencies, 127.0.0.1 only): `GET /v1/companies/<twenty company id>/warehouse` and `GET /v1/overview`, fixed data for five seeded companies (Housecall Pro, Odessa, airSlate, Splunk, ZoomInfo); answers CORS for `Origin: null` by reflecting it; for each call it reads `Authorization: Bearer`, verifies it by `POST /metadata {currentUser}` against Twenty (cached 60 s per token), logs one JSON line with what it established (`caller.verified`, user id, email, workspace) and with `REQUIRE_CALLER=1` refuses (401) a caller it cannot establish.
- **Lane one**: `tools/seed-devices.mjs` writes six devices into Twenty through the REST API (what an outside service with a workspace API key does); the panel reads them with `RestApiClient` as the member. **Lane two**: the panel's `fetch` to the stand-in with the component's token. Each block carries a tag ("From Twenty", "From the warehouse service") and a text saying where it came from. One device is deliberately a step behind in Twenty (`HP-100517`: "In stock" there, "In repair" live).
- **States.** Observed in the panel: loaded (`screenshots/panel-housecall-pro.png`, `panel-splunk.png`; page `warehouse-page.png`); service stopped: "The warehouse service at http://127.0.0.1:3472 is not reachable." (`panel-state-unreachable.png`); service refusing: "... refused the request (401: caller not established: Twenty unreachable: fetch failed)." (`panel-state-refused.png`; the stand-in was pointed at a dead Twenty to make it refuse). A response that is not the service's shape is shown as a refusal too: an earlier run with another program on the address showed **nothing** until the client checked the shape.
- **UI.** `twenty-ui` components (`Section`, `Tag`, `Status`, `Text`, `InlineBanner`) and theme tokens only; no colours or fonts of its own. The bundle is 1.7 MB (twenty-ui is bundled into each component).
- **Stand-in log of the final run** (`probes/evidence/stand-in-final.log`): three calls, each `caller: {verified: true, email: "tim@apple.dev", workspace: "Apple"}`, `origin: "null"`.

## 6. What an application author hits

- **A `RECORD_PAGE` layout on a standard object replaces the page.** Use `definePageLayoutTab` to add a tab (section 3).
- **The component's token is not the member's session**, and a "forward the member's token" design does not exist; the token is application-scoped and the application's role limits it (section 2).
- **Application variable defaults are not re-applied.** Changing the `value` of a variable in the manifest and running `app apply` reported `1 changed`, but the workspace kept the value of the first install (the panel still called `:3470` after the manifest said `:3472`). The stored value is changed with `updateOneApplicationVariable(key, value, applicationId)` on `/metadata` (answered `true` with the API key).
- **A role label of `<App name> role` collides.** The platform creates a system role called `Warehouse role` for the application (owned by the workspace's custom application, not editable, not deletable by `deleteOneRole`); renaming our role to that label failed with `duplicate key value violates unique constraint "IDX_ROLE_LABEL_WORKSPACE_ID_UNIQUE"`, and the sync "may have changed the workspace". The role kept its first label.
- **Windows and a fork's tree.** The fork root has a `.yarnrc.yml` whose `yarnPath` points at a Yarn release a sparse checkout lacks; `yarn` in `eck/wms-app` failed until `YARN_IGNORE_PATH=1` and an empty `yarn.lock` made the app its own project.
- **The scaffold's `vitest.config.ts` embeds a JWT** (upstream's development-seed API key, the well-known one); the app does not use it and it was removed.
- **Apply time.** 70 to 115 s per `apply` once `twenty-ui` is bundled (1.7 MB, 11 files uploaded), against about 20 s for the earlier bare probe.
- **Anonymous dynamic registration leaves a global registration** that the workspace cannot delete (section 2.3).
- **Uninstall:** `twenty app uninstall --yes` removed the application, its object and records, view, navigation entries, layouts and front components. The registration is kept (as in 07) and was deleted with `deleteApplicationRegistration`. After that a comparison of objects, company fields, the company record layout, company views, applications, registrations, front components and navigation entries with a snapshot taken before the install was identical, apart from `eckProbe*` objects and a navigation entry that belong to another experiment running on the same workspace at the time.

## 7. What an operator would have to change

Nothing for the thin shell: no logic function, no server setting. The outside service must answer CORS for `Origin: null` (or `*`). To use `/metadata {currentUser}` as the check, the service must be able to reach the Twenty URL the member uses. For OAuth, nothing: the registration endpoint is public.

## 8. Reproducing it

`eck/wms-app/README.md` ("Run it") has the commands: dependencies, the pinned CLI, the Windows preload, typecheck/build/apply, seeding, the stand-in, and the removal. The question-1 probes are in `eck/wms-app/probes/`:

```bash
# component probe: put probes/who-is-asking.front-component.tsx.txt in src/front-components/probe.tsx
# (it needs a company-record tab or a page layout that renders it), start the endpoint it talks to:
PORT=3470 TWENTY_URL=http://127.0.0.1:3410 node probes/probe-server.mjs
# OAuth: needs the claude-in-chrome-free driver tools/cdp.mjs and the demo sign-in (demo data only)
DEMO_EMAIL=tim@apple.dev DEMO_PASSWORD=tim@apple.dev SHOT_DIR=. node probes/oauth-authorization-code.mjs
# clean up what the OAuth probe created: uninstallApplication(<its universalIdentifier>) on /metadata
```

The pages were looked at with headless Chrome driven over DevTools by `tools/cdp.mjs` (the claude-in-chrome extension was not connected during this run); headless Chrome opened the stack's front end in a fresh profile each time and signed in with the demo user.

## Not determined

1. **Expiry of the component's token**: the 30-minute lifetime is read from the claims; a call with an expired token was not made (the application was uninstalled first, which already refuses the token).
2. **The member's side of the role intersection** (a member with a narrower role than the application): only the single admin demo member existed.
3. **Whether the widget picker offers the panel** on a company page (`widgetAvailability` is declared, not exercised), and whether an admin editing the standard company layout in the UI keeps or drops the application's tab.
4. **What role an anonymously registered OAuth client holds**: its token read `messages` and created a record, which suggests it is not narrow; where that role is configured was not found without reading the role module.
5. **Webhook signatures** were read, not observed: no webhook was created on the reference.
6. **Linux manifest equality** (section 4).
7. **Whether `contentHash` depends on path separators.**
8. **Behaviour with a second member or a second workspace**, and with the per-workspace functions domain: not tried.
