# Who may read which part of the settings, observed (WP-100)

Facts about the reference (Twenty v2.74.0), read on 2026-12-25 from runs of `eck/corpus/tools/state-rights.mjs` (started by
`eck/corpus/round/state-rights.sh`) against the disposable clone on 3540. The recordings are under `eck/contract/v2.74.0/state-rights/`; a rule
cites them as `file` `case`. Where something is **from source, not run**, it says so; no file with the Enterprise marker was opened.

What was asked: all 59 roots that `eck/compat/workspace-state.json` serves, in 240 documents (the smallest selection, the full selection of the
state recordings, an unknown id, and the frontend's own document where it has one, `documents.json`), 208 documents with several roots or an odd form, and 73
requests under `/rest`. Each was asked by nine callers, and once more by the first of them, to find what moves by itself (nothing did).

| caller | rights |
|---|---|
| `admin` | a session, role Admin |
| `demo` | a session, role "Object-restricted": every setting and tool, not every object |
| `member` | a session, role Member: every tool (`canAccessAllTools`), no setting |
| `guest`, `impersonate-only` | sessions, no tool; the second has the one setting `IMPERSONATE` |
| `key` | the pinned API key, role Admin |
| `key-none` | a key of a role made for this: no right at all, no record either |
| `key-one` | a key of a role with the one flag `ROLES` |
| `none` | no credential |

Equal means equal in status and body, texts, order and ids included. Long answers are kept as length and SHA-256, with every place where another caller's differs.

## 1. Which root asks for which right

1. **22 of the 59 roots ask for one right each**; a caller without it gets the refusal of rule 5 and nothing else. The right was found by giving one role one flag at a
   time, 27 flags, asked as a key and as a member of that role with the same result (`flags`):

   | right | roots |
   |---|---|
   | `ROLES` | `getRoles`, `getRole`, `getPermissionFlags`, `accessGroupPropagationProgress` |
   | `API_KEYS_AND_WEBHOOKS` | `apiKeys`, `getApiKeyRoles`, `webhooks`, `findManyApplicationRegistrations`, `findOneApplicationRegistration` |
   | `WORKSPACE_MEMBERS` | `findWorkspaceInvitations`, `getApprovedAccessDomains`, `findManyPublicDomains` |
   | `WORKSPACE` | `usageLimits`, `usageQuotasWithConsumption`, `usageQuotaDefinitions`, `getEmailingDomains`, `unsubscribeTopics` |
   | `APPLICATIONS` | `findManyApplications` |
   | `AI_SETTINGS` | `agentRunSummaries` |
   | `AI` (a tool) | `findManyAgents`, `skills`, `skill` |

2. `canUpdateAllSettings` opens the 19 roots that ask for a setting and `canAccessAllTools` the three that ask for the tool `AI`, neither the other's. Reading or writing every
   record and channel opens none (`flags`, `(every record and channel)`). So a **Member reads the agents and the skills**, and no other of the 22.
3. A right works from the next request on, and is gone from the next request on (`flags`: 32 rounds, `(none again)` is as `(none)`).
4. **The other 37 roots answer every caller with a credential alike, byte for byte**, also a key that may read no object at all (`alone`): the objects and fields, the views and
   their parts, page layouts, menu items, command menu items, front components, logic functions, event metadata, timeline activity types, marketplace apps, connection
   providers, SDK checksums, minimal metadata, `mcpServers` and `currentWorkspace`, the last with the exception of rule 9.
   What a view or a menu item shows only to its maker is known from WP-064 (`14-view-writes-observed.md`, rule 14) and WP-075 (`23-navigation-writes-observed.md`) and was not asked again; none of the nine callers has one here.

## 2. The refusal

5. HTTP 200 and `errors: [{ message: "Entity performing the request does not have permission", extensions: { code: "FORBIDDEN", subCode: "PERMISSION_DENIED",
   userFriendlyMessage: "User does not have permission." } }]`. No `path`, no `locations`. It is the same for every root and right and does not say which right is missing (`alone`, `flags` `refusals`).
6. `userFriendlyMessage` is in the caller's language, the rest is English: a key goes by `x-locale`, a member by the own locale (`together` `getRoles/in-de-DE/key-none`, `/member`; WP-083).
7. **`data` is `null`** for 21 of the 22, whose type is not nullable, and so nothing else of the document is answered. `skill` may be null: `data` is `{"skill": null}`, and other
   roots of the document are answered beside it (`together` `skill/after-allowed`, `skill/with-nullable-allowed`, `getRoles+skill` as `key-one`).
8. Several refusals in one document: **one error for all roots that may not be null together, and one for each that may** (`together` `getRoles+apiKeys/1..10`, `getRoles+skill/1..10`; each pair in
   both orders, ten times, always the same).

## 3. A field that is left out

9. `currentWorkspace.inviteHash` is `null`, without an error, for a caller without `WORKSPACE_MEMBERS` (`alone` `currentWorkspace/part-scalars`, `flags`). It is the only field of all full selections that depends on who asks.
10. The same facts are **not** protected where they are reached through `currentWorkspace`: `defaultRole` (the whole role, with its members, agents, keys and permissions), `installedApplications` and
    `workspaceCustomApplication` are answered to everybody with a credential, although `getRoles` and `findManyApplications` are refused (`alone` `currentWorkspace/part-defaultRole`,
    `part-installedApplications`, `part-workspaceCustomApplication`).

## 4. The order of the checks

11. The document is checked before the rights: an unknown field, a variable of a wrong type or left out, and a root asked twice are told to every caller, and also to one without a credential
    (`together` `getRoles/unknown-field`, `variable-of-another-type`, `variable-left-out`, `twice-by-alias`).
12. The right is checked before the row: an unknown id is "not found" for who has the right and the refusal for who has not (`alone` `getRole/unknown-id`, `findOneApplicationRegistration/unknown-id`, `skill/unknown-id`).
13. A refused root beside one that finds nothing, each pair in both orders and ten times: the "not found" of a root that asks for no right comes **first**. If it may not be null it is the only error
    (`getRoles/with-getPageLayoutTab-missing`), otherwise the refusal follows it (`getRoles/with-getView-missing`, `with-getViewSort-missing`). The "not found" of a root that asks for a right comes after the refusal and
    is lost with it (`apiKeys/with-getRole-missing` as `key-one`).
    Beside `getView` it is a race: with `getRoles` written after it, the twin of stage 2 got the refusal alone 3 times in 140 answers. A client can count on the refusal, not on the "not found" before it.
14. An alias, a fragment, a missing operation name or `__typename` change nothing about the right; a root under `@skip(if: true)` is not checked (`together` `getRoles/alias`, `in-a-fragment`, `without-a-name`,
    `only-the-type-name`, `skipped`).

## 5. Without a credential

15. "Missing authentication token", code and sub-code UNAUTHENTICATED, "You must be authenticated to perform this action." for every root but one; the number of errors follows rule 8, over **all** roots that may be null
    (`together` `getRoles/with-getView-missing` has two). The text for the user follows `x-locale`.
16. **`publicMarketplaceApps` is answered to anybody**, also without a credential, with the same answer (`alone` `publicMarketplaceApps/*`).

## 6. `/rest`

17. The eleven routes under `/rest/metadata/` for objects, fields, views and their parts, page layouts, tabs and widgets answer all with a credential alike, refusals included (`rest`).
18. `webhooks` and `apiKeys` ask for `API_KEYS_AND_WEBHOOKS`, under `/rest/metadata/` and under the old addresses `/rest/webhooks` and `/rest/apiKeys` (`rest`, `flags`). Without it: 403
    `{"statusCode":403,"error":"Error","messages":["Entity performing the request does not have permission"],"code":"PERMISSION_DENIED"}`, before the id, `limit` and the cursors are looked at. A third
    segment is a wrong path for everybody (`webhooks/three-segments`).
19. Without a credential: 403 `{"statusCode":403,"messages":["Missing authentication token"],"error":"FORBIDDEN_EXCEPTION"}` on every route.

## 7. Not observed

- `mcpServers` asks for a feature of the workspace, `IS_MCP_SERVERS_ENABLED` (from source, not run); it is on in this workspace. What is answered where it is off was not asked.
- A role with several flags, and flags of an application's token: the source checks one flag per root, and a token of an application was not made.
- Who sees whose private view or own menu item: WP-064 and WP-075.
- The 22 rights were read as "opens the root". Whether a right narrows the rows inside an answer was compared only for the nine callers above.
