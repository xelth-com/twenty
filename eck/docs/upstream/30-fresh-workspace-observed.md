# A workspace born from nothing, observed (WP-082, stage 1)

How the reference (Twenty v2.74.0, the plain build, no licence key, no billing, single-workspace mode, mail driver `LOGGER`) makes its first
workspace on a database that never had one, and which of its values are the release's and which belong to the instance. Read from three births on
the disposable stack `ref2740n` (`127.0.0.1:3750`), each from the same dump of the empty installation.

- Recordings: `eck/contract/v2.74.0/fresh/`. Paths below are relative to it. `calls n` is call `n` of `birth-1/calls.json`; `refusals x` is the
  case `x` of `refusals.json`; `ids <place>` is that place in `identifiers.json`.
- `birth-1/created/` is the state when `ActivateWorkspace` has answered, `settled/` ten minutes after the onboarding (births 2 and 3: two and a half).
  `state.json` holds the rows of `core` and of the workspace schema **with their ids**, `structure.json` tables, columns, indexes, constraints and
  enums, `api/` the answers of the metadata API. Births 2 and 3 are kept as `settled/` and `files.txt`; their calls and API answers were compared
  and not kept.
- Births 1 and 2 were given the same person and names, birth 3 others, so a value of the input shows as "equal in 1 and 2 only".
- Secrets are marks with kind and length. Ids and times are raw: they are what this note is about.
- "Source" marks a sentence read in the reference's code and not run.

Again, on a new empty stack: `corpus/round/fresh.sh empty installation` (dumps the empty database first), then `birth birth-1 --watch 600`,
`birth birth-2 --watch 150`, `birth birth-3 --watch 150 --other-person`, `refusals refusals`, `demo demo --workspace <id>`, each its own job; then
offline `fresh-compare.mjs births`, `installation` and `demo`. Every part of `fresh.sh` but `empty` and `demo` puts the dump back first.
`FRESH_STACK`, `FRESH_PORT`, `FRESH_PG` name another stack.

## 1. From the first page to the first table

1. **Before anybody**: `/`, `/client-config`, `/manifest.json`, then `GetPublicWorkspaceDataByDomain`, which answers "Workspace not found"
   (NOT_FOUND, WORKSPACE_NOT_FOUND). That refusal is the normal start of an empty installation (`calls 1` to `5`, `refusals empty/domain`).
2. **Sign-up**: `CheckUserExists` (false), `SignUp`. It answers no token and an empty list of workspaces; the session is the cookie `twenty-session`
   (HttpOnly, SameSite=Lax, 180 days). It writes the user, the session and, the first time, the signing key of the installation (`calls 6`, `7`).
   `GetCurrentUser` then has `onboardingStatus` null and both rights of a server administrator (`calls 8`).
3. **The workspace**: `GetWorkspaceCreationDefaults` (empty name for an address that is no company's), `SignUpInNewWorkspace(displayName)`. It
   writes the workspace (PENDING_CREATION), its application "Custom" with a registration and two files, the membership and three user variables, and
   answers a login token of 15 minutes; its exchange gives a new session and revokes the first, SUPERSEDED (`calls 9` to `11`).
4. **The logo** is optional and belongs between 3 and the exchange: `CreateNewWorkspaceLogoUpload` answers a target, the bytes are PUT there (204),
   `CompleteNewWorkspaceLogoUpload` sets `workspace.logoFileId` (`refusals logo`, `logo/put`, `logo/complete`). The births have none.
5. **The status decides the page** (source: `usePageChangeEffectNavigateLocation.ts`, `onboarding.service.ts`), asked by `GetCurrentUser` after each step:

   | `onboardingStatus` | page | gated by | what moves it | call |
   |---|---|---|---|---|
   | WORKSPACE_ACTIVATION | `/workspace-activation` | workspace PENDING_CREATION or ONGOING_CREATION | `ActivateWorkspace`, sent by the page itself, about 30 s | 14 |
   | SYNC_EMAIL | `/sync/emails` | `ONBOARDING_CONNECT_ACCOUNT_PENDING` | `SkipSyncEmailOnboardingStep`; with neither Google nor Microsoft configured the page sends it itself, `isAutoSkipped: true` (source: `SyncEmails.tsx`) | 17 |
   | PROFILE_CREATION | `/create/profile` | `ONBOARDING_CREATE_PROFILE_PENDING` | `UpdateWorkspaceMemberSettings` with a name | 21 |
   | INVITE_TEAM | `/invite-team` | `ONBOARDING_INVITE_TEAM_PENDING` | `SendInvitations`, also with no address | 24 |
   | COMPLETED | `/` | none of the three | | 25 |

   There is **no plan step** in the plain build: PLAN_REQUIRED needs billing (source).
6. **A step is a row**: its `core.keyValuePair` (USER_VARIABLE, `true`) is deleted when the step is done. Profile and invitation also append their name to
   `ONBOARDING_REVERSIBLE_STEP_HISTORY`; an automatic skip does not. That list is the only variable left at the end (`calls 17`, `21`, `24`;
   `birth-1/settled/state.json` `keyValuePair`).
7. **The main page** then loads, in this order: connected accounts, applications, minimal metadata, logic functions, navigation menu, record page
   layouts, record form layouts, front components, objects, command menu (`calls 26` to `36`). The home of a new member is the first object of the menu,
   companies: `/objects/companies` (`calls 37`).
8. **The first table**: the event stream is opened and told its queries, the views, the count and the page of five companies are read
   (`calls 38` to `47`). But for rule 1 no call of the path fails.

## 2. What the installation holds before anybody

9. No user, no workspace, no signing key: 401 rows of `core.upgradeMigration` and one setting, `SERVER_ID` (`installation.json`).
10. The marketplace catalogue arrives by itself: the job `MarketplaceCatalogSyncCronJob` is queued once when the cron jobs are registered and then every
    hour (source: `marketplace-catalog-sync.cron.command.ts`), and writes 83 `applicationRegistration`, 70 variables, 75 versions and 199 files of the
    installation (`installation.json`). None is pre-installed and no workspace refers to one of them.

## 3. The new workspace as data

11. **The definitions** (`birth-1/settled/state.json`; the same numbers in all births):

    | table | rows | of them of the custom application |
    |---|---|---|
    | objectMetadata, fieldMetadata, fieldMetadataOption | 40, 699, 80 | 0 |
    | indexMetadata, indexFieldMetadata, searchFieldMetadata | 137, 169, 37 | 0 |
    | view, viewField, viewFieldGroup | 71, 478, 40 | 12, 74, 0 |
    | viewFilter, viewSort, viewGroup | 15, 14, 12 | 10, 7, 0 |
    | pageLayout, pageLayoutTab, pageLayoutWidget | 64, 106, 124 | 0 |
    | navigationMenuItem, commandMenuItem | 21, 123 | 0, 1 |
    | role, roleTarget | 5, 2 | all |
    | objectPermission, fieldPermission | 68, 2 | all |
    | rowLevelPermissionRule, ...PredicateGroup, ...Predicate | 11 each | all |
    | permissionFlag, relatedRecordPath, timelineActivityType, skill | 27, 33, 16, 16 | 0 |
    | inboxChannel | 1 ("General") | 0 |
    | workflow, workflowVersion | 2, 2 | all |
    | agent, frontComponent, webhook, apiKey, favorites | 0 | |

12. **The twelve views of the custom application**: five initial views ("All People", "All Companies", "All Notes", "All Tasks", "All Dashboards") and seven of the
    inbox channel (Open, Needs input, Mentions, Snoozed, Assigned to me, Done, Unassigned), whose filters name the channel. The seven are made by
    `inbox-channel-metadata.service.ts` when the workspace is built (source).
13. **Roles**: Admin (not editable, all rights), Member (editable, all records, no settings), "Workspace Custom Application", and two hidden ones
    (`isSystemSideEffect`, no right of their own): "Individual role of API keys" and "Individual role of `<userWorkspace id>`", one for each person. The
    hidden ones carry 19 object permissions each, Admin and Member 15 each (`role`, `objectPermission`).
14. **Row rules**: six on the inbox for the person's hidden role, one for the role of the keys, two each for Admin and Member (attachments of a message,
    call recordings of an event) (`rowLevelPermissionPredicate`).
15. **The workspace row** has the defaults of its columns; set by the birth are name, `subdomain`, `inviteHash`, `workspaceCustomApplicationId`,
    `databaseSchema`, `defaultRoleId` (Member), `activationStatus` and `metadataVersion` 2 (`workspace`).
16. **Feature flags** at birth, all true: IS_COMMAND_MENU_ITEM_CONDITIONAL_AVAILABILITY_ENABLED, IS_INTERNAL_IMPORT_COLUMN_ENABLED,
    IS_REST_METADATA_API_NEW_FORMAT_DIRECT (`featureFlag`; source: `default-feature-flags.ts`).
17. **The upgrade cursor**: one row of `upgradeMigration` for the workspace, the last command of the release with `isInitial` true and no history. Without it
    the next upgrade would not know where the workspace stands (`upgradeMigration`).
18. **The schema**: `structure.json` is equal in the births compared (2 and 3), 4893 values, except the name of the schema and 80 indexes named after an object's
    id, `IDX_ACCESS_GROUP_IDS_<object id without dashes>` and `IDX_PRIVATE_RECORD_<...>`. All other names of indexes, constraints and enums are the release's
    (`identifiers.json`, "structure of the schema").
19. **Files**: `package.json` and `yarn.lock` for both applications, equal in all births, and after a minute three archives of the generated client (`files.txt`).

## 4. Which identifiers are the release's (the main result)

20. All 2524 rows of the three births match one to one, and every id in every value was compared, also inside JSON and text. Of 393 places 78 are universal, 42 are
    the rows' own ids, 252 references to them, 13 derived and 8 new (`identifiers.json`; each entry names its recording).

    | place | kind | recording |
    |---|---|---|
    | `universalIdentifier` of every definition of the standard application, incl. options, view parts, layouts, menu items, skills, `relatedRecordPath`, `timelineActivityType` and its `...UniversalIdentifier` columns | universal | `ids <table>.universalIdentifier` |
    | `universalIdentifier` of Admin, Member, custom application's role, role of the keys; its row rules and those of Admin and Member | universal | `ids role`, `ids rowLevelPermission*` |
    | `fieldMetadata.morphId`, `fieldMetadata.options[].id` | universal | `ids fieldMetadata.morphId`, `.options[].id` |
    | ids of the companies, people, opportunities, the dashboard and their links to each other | universal | `ids records.*` |
    | ids of steps, branches, filter groups and form fields inside the two workflow versions, and the text that names them | universal | `ids workflowVersion.steps[]*`, `.triggers[]*` |
    | `commandMenuItem.universalIdentifier` of "Quick Lead" | universal | `ids commandMenuItem.universalIdentifier` |
    | `id` of every metadata row (objects, fields, options, indexes, views and parts, layouts and parts, menu items, roles, role targets, permissions, row rules, skills, channel ...) | new, v7 | `ids <table>.id` |
    | `id` of workspace, user, userWorkspace, member, application, registration, file, flag, variable, session, signing key, upgrade row, access group | new, v4 | `ids <table>.id` |
    | `application.universalIdentifier` of the custom application = its `id` = `workspace.workspaceCustomApplicationId` = `universalIdentifier` of its registration | new, v4, one value | `ids application.universalIdentifier` |
    | `applicationRegistration.oAuthClientId`, `workspace.inviteHash` | new, v4 (the second by source: it is masked) | `ids applicationRegistration.oAuthClientId` |
    | `universalIdentifier` of the seven inbox views, their 10 filters and 7 sorts; of the Admin's `roleTarget` | new, v4 | `ids view`, `viewFilter`, `viewSort`, `roleTarget` |
    | ids of filter and filter group in two widgets of the standard dashboard, `configuration.filter.recordFilterGroups[].id`, `recordFilters[].id`, `.recordFilterGroupId` (equal to the first) | new, v4 | `ids pageLayoutWidget.configuration.filter.*` |
    | `workflow.id`, `.universalIdentifier`, `workflowVersion.id`, `.universalIdentifier` | derived: v5(`<name>:<workspace id>`, W) | `ids workflow.id` ... |
    | `universalIdentifier` of a person's hidden role | derived: v5(`<userWorkspace id>`, P); that of the keys is v5(`API keys`, P), hence universal | `ids role.universalIdentifier` |
    | ... of the `roleTarget` of the hidden role | derived: v5(`<role uid>:roleTarget`, P) | `ids roleTarget.universalIdentifier` |
    | ... of `objectPermission`, `fieldPermission` | derived: v5(`objectPermission:<role uid>:<object uid>`, custom application); fields alike | `ids objectPermission.universalIdentifier` |
    | ... of row rule, group, predicate | derived: v5(`<seed>:rule`, `:group`, `:predicate`, role uid) | `ids rowLevelPermission*` |
    | ... of the five initial views | derived: v5(`view:<object uid>:INITIAL`, custom application) | `ids view.universalIdentifier` |
    | ... of the fields of the custom application's views | derived: v5(`viewField:<view uid>:<field uid>`, custom application) | `ids viewField.universalIdentifier` |
    | `workspace.databaseSchema` | derived: `workspace_` + the workspace id as a number of base 36 | `other values` `workspace.databaseSchema` |
    | `accessGroup.groupHash`, `.ruleShapeHash` | differ, **rule unknown**: computed in files under the Enterprise licence, not opened | `other values` `records.accessGroup.*` |

    "uid" is `universalIdentifier`; W = `8b213cac-a68b-4ffe-817a-3ec994e9932d`; P = `7b5f3f6e-2c0d-4f0e-9d53-6f1a2c8f4b10`. The names for W are
    `coreQuickLeadWorkflow`, `coreCreateCompanyWorkflow`, the same with `Version`, and `quickLeadWorkflowUniversalIdentifier`,
    `createCompanyWorkflowUniversalIdentifier`, `quickLeadWorkflowVersionUniversalIdentifier`, `createCompanyWorkflowVersionUniversalIdentifier`. The seeds
    of the row rules are `agentChatThread:` + `owner`, `directMessageFirstWorkspaceMemberId`, `directMessageSecondWorkspaceMemberId`, `participant`,
    `ownParticipant`, `channel`, and `attachmentNotOfMessage`, `callRecordingNotOfCalendarEvent`.
21. **The rules are proven by computing**: `fresh-compare.mjs` computes each for every row of the three births, and for the demo workspace, which is
    another id and another age: all eight workflow ids, the hidden roles and role targets of all 1005 members, 19202 of 19212 object permissions, 338 of 340
    view fields (`against-demo.json`, "rows whose id a rule of the births computes"). The few others there were made by hand or by an application.
22. **Every place an id of the instance stands in a column**: the reference columns are `ids`, kind "reference to". Beside `workspaceId` and
    `applicationId` the ones easily missed: `objectMetadata.labelIdentifierFieldMetadataId`, `imageIdentifierFieldMetadataId`;
    `view.listPinnedFieldMetadataId`, `mainGroupByFieldMetadataId`, `kanbanAggregateOperationFieldMetadataId`, `calendarFieldMetadataId`;
    `pageLayout.defaultTabToFocusOnMobileAndSidePanelId`; `commandMenuItem.availabilityObjectMetadataId`, `navigationTargetObjectMetadataId`,
    `coreWorkflowVersionId`; `searchFieldMetadata.tsVectorFieldMetadataId`; `relatedRecordPath.first`/`secondFieldMetadataId`;
    `viewFilter.relationTargetFieldMetadataId`; `rowLevelPermissionPredicate.relationFieldMetadataId`, `workspaceMemberFieldMetadataId`;
    `application.packageJsonFileId`, `yarnLockFileId`, `requestedRoleId`.
23. **And inside a value**, which a search by column does not find:

    | place | names | rows |
    |---|---|---|
    | `fieldMetadata.settings.junctionTargetFieldId` | field | 9 |
    | `pageLayoutWidget.configuration.fieldMetadataId` | field | 50 |
    | `....configuration.viewId` | view | 22 |
    | `....configuration.aggregateFieldMetadataId`, `groupByFieldMetadataId`, `primaryAxisGroupByFieldMetadataId`, `secondaryAxisGroupByFieldMetadataId` | field | 6, 1, 3, 2 |
    | `....configuration.filter.recordFilters[].fieldMetadataId` | field | 2 |
    | `viewFilter.value`, a JSON list inside a text: `["<id>"]` | inbox channel | 7 |
    | `rowLevelPermissionPredicate.value[]` | inbox channel | 2 |
    | `role.label`, inside the sentence | userWorkspace | 1 |
    | `workflowVersion.steps[].settings.input.filter.recordFilters[].fieldMetadataId` | field | 1 |
    | `workflowVersion.steps[].settings.outputSchema.fields.**.fieldMetadataId` | field | 71 |
    | `workflowVersion.triggers[].settings.filter.stepFilters[].fieldMetadataId` | field | 2 |
    | `workflowVersion.triggers[].settings.outputSchema.fields.**.fieldMetadataId`, `.object.objectMetadataId` | field, object | 35, 1 |
    | `accessGroup.memberFieldValues`, as **key** and value; `accessGroup.value` | field, member; channel | 5; 1 |
    | the names of 80 indexes, without dashes | object | 80 |

    Each is an entry of `ids` with its recording. No id of an instance stands in `overrides` (all null at birth), in conditions of menu items or in options.
24. **What the API adds**: `minimalMetadata.collectionHashes` are random v4, given anew whenever the server computes its cache; the marketplace list has ids of
    the catalogue; cursors are base64 of the row's id (`identifiers.json`, "ids the API answers that no row of the state has"; `birth-1/created/api/`).
25. **Other values that differ**: `subdomain` (random words, source `generate-random-subdomain.util.ts`), the instants, `accessGroup.compactId` (order of
    creation), `application.sdkClientCoreChecksum` and size and hash of the client archives: their only difference is the name of a temporary folder in a comment
    of two bundled files. The rest is input: names, address, `searchVector` (`identifiers.json`, "other values that differ").

## 5. Against the demo workspace

26. The demo workspace on 3590 **was not made by v2.74.0**: it was born with v2.59.3 on 2026-11-18 and has been through 183 upgrade commands
    (`against-demo.json`, "born by").
27. Every definition of a new workspace is there by the same identifier or rule, with these exceptions (`against-demo.json`, `tables`; ids read as names):

    | what | new workspace | demo |
    |---|---|---|
    | 13 of the 14 inbox views, standard and custom | `isCompact` false, `listPinnedFieldMetadataId` set | true, null |
    | 36 fields of six standard inbox views | there | missing |
    | the 5 columns of the view "By Stage" | of the standard application, fixed ids | of the custom application, other ids |
    | position of 30 command menu items | 81.7, 82.7 ... | 81, 82 ... |
    | position of 3 menu items | 0, -1, -2 | -2, -3, -4 |
    | both workflow versions | output schemas of the 40 objects | with the demo's extra fields |
    | feature flags | 3 | 19; not IS_REST_METADATA_API_NEW_FORMAT_DIRECT |
    | names of the primary and foreign keys of the inbox tables | `inboxMessage_pkey` ... | from before a renaming: `agentMessage_pkey` ... |

28. Only in the demo: 8 objects (four of the seed, `employmentHistory`, `petCareAgreement`, `pet`, `surveyResult`, plus `rocket`, `device`, `eckProbe`, `eckProbeReq`), 245 fields, among them 16 on companies and
    people and 8 relations on each of four join tables and the timeline, 4 page layouts of dashboards with 7 tabs and 17 widgets **marked as the standard application's**, one menu item likewise, 5 more
    roles, an agent, front components, the application "Warehouse" and 1005 members with a hidden role each.
29. **So the imported snapshot cannot be the base of a template; a birth must be.** The demo's additions cannot be told apart by application alone (rule 28), and its
    standard part keeps values of an older release (rule 27). A birth holds nothing that is not the release's, the person's or generated.

## 6. The records given

30. Always the same, by `prefillCreatedWorkspaceRecords` in `workspace.service.ts`, with fixed ids (source:
    `standard-objects-prefill-data/utils/prefill-*.util.ts`; `birth-1/settled/state.json` `records`):

    | what | rows | refers to |
    |---|---|---|
    | companies: Airbnb, Anthropic, Stripe, Figma, Notion | 5 | |
    | people: Chesky, Amodei, Collison, Field, Zhao | 5 | their company; pictures at `twentyhq.github.io` |
    | opportunities: Platform Migration, AI Model Training, Workspace Expansion, API Integration Deal, Enterprise Plan Upgrade, Design Partnership | 6 | company, person, `ownerId` = the first member; `closeDate` is fixed, early 2026 |
    | dashboard "My First Dashboard" | 1 | `pageLayoutId` = the standard dashboard layout |
    | workflows "Quick Lead", "Create company when adding a new person", active | 2 with a version each | rule 23 |
    | command menu item "Quick Lead" | 1 | its workflow version |

31. They are made by SYSTEM ("System"). The owner of the opportunities is filled in after the member exists. **No setting leaves them out** (source): the prefill has no
    condition. Nothing else refers to them, so a template may leave them out, but the dashboard's layout, the workflows and the menu item each go with their record.
    Notes, tasks and calendar are empty.

## 7. What makes it usable

32. **The first member** is made by the activation, not by the sign-up, with the role Admin; `workspace.defaultRoleId` is Member and is what later members get
    (`birth-1/created/state.json` `roleTarget`, `workspace`). The user's name stays empty in `core.user`; the profile step writes the member (`calls 21`).
33. **`activationStatus`**: PENDING_CREATION at the sign-up, ONGOING_CREATION while the activation runs, then ACTIVE; an error puts PENDING_CREATION back. ACTIVE without billing, CREATED with
    billing and no subscription (source: `workspace.service.ts`). Nothing after the activation changes it (`birth-1/later.json`).
34. **The activation leaves work behind**: 195 rows of `deferredWorkspaceOperation` (indexes to build, foreign keys to validate, access groups of records). The worker's
    `RunDeferredWorkspaceOperationsJob` takes 68 s and empties the table; the workspace is used meanwhile (`birth-1/created/state.json`, `jobs.json`).
35. **What else the worker writes in the first minute**: `SyncAccessGroupsJob`, `SyncInboxThreadRulesJob` and `SyncChannelVisibilityRulesJob` add 7 object permissions and 5 access groups;
    `GenerateSdkClientJob` runs for both applications and writes three archives, `sdkClientCoreChecksum` and `isSdkLayerStale`; `InstallPreInstalledAppsJob` finds nothing
    (`birth-1/calls.json` 17, `later.json`, `jobs.json`).
36. **Nothing moved between the 67th and the 600th second** after the onboarding. The jobs of the minute (12 of them) ran and wrote no row (`later.json` `watched`, `jobs.json` `cron`).
    In birth 2 the reference logged a race of its own caches during the activation ("View with id ... not found for viewField ...", server log, not kept); the call
    succeeded and the rows match those of births 1 and 3.

## 8. Refusals

Already recorded by WP-077a: rules 65 to 74 of `25-identity-and-settings-writes-observed.md`. New here, or on an empty installation:

37. Signed out, each step answers "Missing authentication token" (UNAUTHENTICATED) (`refusals signed-out/*`). With a session and no workspace, activation, mail step and step back answer
    "This endpoint is not available to this caller" (FORBIDDEN) (`no-workspace/*`).
38. Sign-in before anybody exists: "Workspace not found" (`empty/sign-in`). Sign-up: "Password too weak" (`empty/weak`), "email must be an email" (`empty/no-address`), with none also
    "email should not be empty" (`empty/empty-address`), "User already exists" in any case of letters (`sign-up/again`, `again-upper`).
39. **A second person can sign up as long as there is no workspace**, without the rights of an administrator, and stays without one (`second/sign-up`, `second/me`). Once a workspace exists, even pending,
    everybody gets "New workspace setup is disabled" (SIGNUP_DISABLED) (`new/again`, `second/new`, `active/sign-up`, `active/second-workspace`, `active/second-new`).
40. No name, spaces or no input: "Workspace name is required" (`new/no-name`, `new/spaces`, `new/no-input`). A login token works once: "Login token has already been used"
    (`enter/again`). The logo of another's workspace: "Cannot set a logo for this workspace" (`second/logo`).
41. **Before the activation** the list of objects is empty, the minimal metadata an INTERNAL_SERVER_ERROR, "Could not find the twenty-standard application in the workspace cache", and `/graphql` does not
    know companies (HTTP 400) (`pending/*`). The mail step can be skipped already; the invitation fails, `Object "workspaceMember" does not exist in this workspace`.
42. **Two activations at once**: the second answers "Workspace is already being created" (INTERNAL_SERVER_ERROR) at once, the first completes (`activate/first-of-two`, `second-of-two`). A lock older
    than five minutes is taken over (source). On an active workspace the answer is the workspace (`activate/again`; the rows in that case are the worker's, rule 35).
43. **Order is not enforced**: the profile can be written while another step is shown, the invitation before the profile, and a step already done is accepted and writes nothing (`active/profile-early`,
    `active/invite`, `active/skip-mail`, `active/invite-again`). The status shown is the first pending one of rule 5. A profile with an empty name does not complete the step
    (`active/profile-no-name`, `active/me-no-name`). A malformed address: "each value in emails must be an email" (`active/invite-malformed`).
44. **The switches**, by their defaults in `config-variables.ts` (source; only the defaults were run):

    | switch | default | meaning |
    |---|---|---|
    | IS_MULTIWORKSPACE_ENABLED | false | one workspace: sign-up closes with the first |
    | IS_WORKSPACE_CREATION_LIMITED_TO_SERVER_ADMINS | true | with several workspaces only a server administrator makes one; ignored while there is none |
    | IS_EMAIL_VERIFICATION_REQUIRED | false | rules 71 to 74 of WP-077a |
    | PRE_CREATED_WORKSPACE_COUNT | 0 | workspaces built in advance and handed out at a sign-up |
    | IS_BILLING_ENABLED | false | the plan step, the status CREATED |
    | MARKETPLACE_CATALOG_SYNC_CRON_ENABLED | true | rule 10; it asks an outside registry |

## 9. What a template needs as placeholders

45. From a birth (`settled/`), by universal identifier, with these filled in each time:

    1. **Given**: workspace name, the user's address, names, locale; time of birth for all instants.
    2. **Random v4**: workspace, custom application (id, universal identifier, registration's universal identifier: one value), row of the standard application, registration, its OAuth client id, `inviteHash`,
       user, userWorkspace, member, flags, files, upgrade row, access groups; the identifiers of the 7 inbox views, 10 filters, 7 sorts and the Admin's role target; the 2 + 2 ids of the filters in the two widgets.
    3. **New v7** for the `id` of every definition, and the same map applied to all references of rules 22 and 23.
    4. **Derived** by rule 20: schema name, workflow and version ids, hidden role, its role target, object and field permissions, row rules, initial views, view fields.
    5. **For a person, not for the workspace**: hidden role, its target, 19 object permissions, 1 field permission, 6 row rules, the member. The same set is needed for each later member.
    6. **Names in the schema**: 80 indexes with an object's id.
    7. **Computed**: `subdomain`, and `groupHash`, `ruleShapeHash`, `compactId` of the access groups if the engine keeps them.
    8. **Not in the template**: sessions, signing key, step history, deferred operations, client archives and their checksums.

## 10. Not observed

- `accessGroup.groupHash` and `.ruleShapeHash`: the code that computes them is under the Enterprise licence and was not opened.
- What only a browser shows: which of the parallel loads of rules 7 and 8 goes first; the document of `FindManyCompanies` is the one recorded in a demo session, since the page builds it from the fields of the view.
- The pages with other switches than the defaults of rule 44, with billing, with Google or Microsoft configured (the mail step shows there instead of skipping itself), and the logo or name taken from a company's address
  (the server asks an outside service for it; `example.com` has none).
- `structure.json` of birth 1 after the onboarding: the tool learned it later; the structure is compared between births 2 and 3.
- Whether anything reads the time inside a v7 id as an order of creation.
- The five-minute takeover of an activation that hangs, and the state an activation leaves that fails half way.
