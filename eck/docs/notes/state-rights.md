# Who may read the workspace state (WP-100)

A root of the workspace state is answered only to a caller who holds the right the reference asks for. What the reference does is in
`docs/upstream/31-state-rights-observed.md` (rules 1 to 19); here is how the engine does it and what it refuses by name.

| part | where |
|---|---|
| root, right and recording; the field shown as null; the routes of `/rest`; the words of the refusal | `compat/state-rights.json`, made from the recordings by `corpus/tools/derive-state-rights.mjs --write` (`--check` compares), embedded |
| the check | `crates/crm-gateway/src/state/rights.rs`: one call in the query arm of `state.rs`, one in `rest.rs`, and one in `state/change.rs` for the fields shown as null in the answer of a change of the model. The role is looked up by `Native::role_id_of`, as for the records, and rights and answer are of one state |
| the grouping of the errors, the field shown as null | `crates/crm-state/src/reader.rs` (`Withheld`): a root that is kept from the caller is not read |
| a request without a credential | `identity.rs` `Gate::Nobody`, answered by `StateServing::to_nobody` |
| the twin | `corpus/round/state-rights-twin.sh`, `corpus/tools/state-rights-twin.mjs` |

- **The rights are computed for each request** from the caller's role, and only if the document asks for something that needs one. Nothing is
  kept, so a right is there, and gone, from the next request on (rule 3; `tests/state_rights.rs`).
- They come from the role alone (`crm_perm::permission_flags`). A role whose record permissions `compute` refuses, because no recorded role is
  like it, still has its flags: `flags` of the observation has them of roles that read nothing.
- **Fail closed.** A served root without an entry in the table fails a test and is refused by name when asked. The same goes for a caller whose role
  is not found.
- **Without native identity nothing is withheld**, as for the records: nobody is authenticated then. That is the development mode, which listens on a
  loopback address only.

**A property of the reference, kept as it is** (rule 10): `currentWorkspace` shows the default role with its members and keys, and the installed
applications, to everybody with a credential, although `getRoles` and `findManyApplications` are refused to the same caller.

**`inviteHash`** is reached in two ways. The state reader shows it to who holds `WORKSPACE_MEMBERS` and null to the others. The start-up answer
(`currentUser { currentWorkspace }`, `startup.rs`) has null for everybody, also for an Admin, because this server makes no invitations.

## Refused by name

- `publicMarketplaceApps` without a credential: the reference answers it; here it would need a way around the sign-in check.
- A root asked twice in one document, and a root under an alias, `@skip` or `@include`, or `... on Query`: the last three were not served before either.
- `mcpServers` where the workspace has `IS_MCP_SERVERS_ENABLED` off: not observed. An import from such a workspace gets an error for this root and names it as failed (from source, not run).
- A token of an application does not get here: the mutation that issues one is not served, and one of the reference's is no credential of ours.
- `/rest/metadata/webhooks` and `apiKeys` and their old addresses for who may read them: not built (`rest.md`). Their right is in the table, so who may not is told 403 already.

## What was checked (2026-12-25)

Against the disposable stack on 3540, over an import of it, as five members, three keys (role Admin, a role with nothing, a role with `ROLES`) and without a credential:

| what | answers | equal | refused by name | different |
|---|---|---|---|---|
| each served root alone, `inviteHash` by name, alias and fragment | 2,187 | 1,848 | 339 | 0 |
| several roots together, ten times each, three languages | 1,800 | 1,327 | 473 | 0 |
| the routes under `/rest` | 657 | 358 | 299 | 0 |
| start-up of four callers (`startup-twin.mjs`) | | | what is not built | 0 |
| state replay as the pinned key (`native-state-replay.mjs`) | 92 | 92 | 0 | 0 |

- **Refused by name** are arguments that were not imported (an unknown id of most kinds), fields that are not imported (`Webhook.secret`, `Role.workspaceMembers`, parts of `Workspace`) and
  routes that are not built. None is about a right, except the ones above.
- **Counted as equal, and named in the report**: 48 answers with the rows of `getViews`, `getViewGroups` and `minimalMetadata.views` in another order, which is no contract (`view-editing.md`), and 8 of
  `/rest/metadata/viewGroups/<id>` with the keys in another order, as in the REST twin.
- Of 58 documents the stock frontend sent as Member and as Guest none shows an error the reference does not, but for 15 of roots that are not built (chats, connected accounts, calendar and message
  channels, `frontComponent(id)`, presence, `recordPermissions`). A browser was not started.
- An earlier run gave 2 answers of the race in rule 13 as different; since then the twin asks the reference again when two roots of one document are told otherwise.
- The reference's server ended once with "JavaScript heap out of memory" while a role was deleted, 2 hours 40 minutes after its start, and restarted by itself.
