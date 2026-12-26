# WP-077: people, access and settings written, the design

Step A of the package. Nothing here is built. The specification is `docs/upstream/25-identity-and-settings-writes-observed.md`: a bare number in brackets, (38), is its rule, a name like `roles/delete`
a case of its recordings (`contract/v2.74.0/identity-writes/`). Paths are under `eck/crates/` unless they start with `docs/` or `compat/`; `auth.rs` is `crm-store/src/standalone/auth.rs`, `standalone.rs` and
`schema.rs` are in `crm-store/src`, "upstream" is `packages/twenty-server/src/engine/`. **[source]**: read in upstream's code, not recorded. **[unseen]**: nothing behind it, an assumption.

## 0. In short
- One new store method makes every write that decides who may do what: identity rows, member record, state entities and queued mail in **one** transaction. Each such transaction **writes** one row, the access row: that turns "I only read it" into a conflict, and gives streams a number to compare.
- An API key gets a table of secret hashes, several a key. No signed token.
- The mail queue holds neither an address nor a secret. The task that sends makes the secret, stores its hash, then sends.
- A lost right does not cut a stream. Every queued frame is judged at the moment it is sent. A lost session or membership cuts it.
- Steps B, the first half of C, the first half of D, F and G need nothing from WP-087. Roles, webhooks and workspace settings do (section 8).

## 1. What the database does with two transactions at once
`docs/notes/surrealdb-4-observed.md` says nothing on conflicts or isolation. This is read in the pinned engine (4.0.1, surrealkv 1.4.0), **not run by us**:

| fact | where |
|---|---|
| A transaction is a snapshot, and conflicts **on its writes only** | `surrealdb-4.0.1/src/method/begin.rs:26-29` |
| SurrealKV checks written keys at the commit, blind writes and deletes too; a plain read registers nothing | `surrealdb-kvs-surrealkv-4.0.1/src/lib.rs:606-626` |
| `SELECT ... FOR UPDATE` conflicts only with somebody who **wrote** the key, takes record ids only, and does not stop two that lock and write elsewhere: "callers must write the key" | `surrealkv-1.4.0/src/transaction.rs:731-755`, `surrealdb-core-4.0.1/src/dbs/statement.rs:8` |
| Null and none are outside a `UNIQUE` index, so many deleted users may have a null `email_key` | `surrealdb-idx-4.0.1/src/index.rs:176` |
| Four writers of one record: one commits, three get `TransactionConflict` | `docs/notes/surrealdb-4.0.1.md:247-259`, reported by the WMS session |

Today one process owns the directory (`standalone.rs:90`; the engine holds its lock), and `auth_lock` puts all identity writes in a row (`standalone.rs:98-100`, `auth.rs:233`). So today a check **inside** the transaction would do, but for two things: `apply_lock` and `auth_lock` are different locks, so a role deleted (state) and a role given (identity) run side by side; and the second implementation (D10) has other writers.
So the rule is: **what a decision rests on is written by the transaction that decides, never only read.** `FOR UPDATE` is not used, and `Serializable` neither: a backend that does not publish it refuses it (`surrealdb-kvs-4.0.1/src/isolation.rs:1-8`), Mem publishes it and SurrealKV does not, so a test on Mem would prove nothing.

## 2. One owner a fact, and the tables

| fact | owner | who joins or copies it |
|---|---|---|
| address, password, verified | `crm_auth_user` | the member's `userEmail`, a copy written in the same transaction (13, 14) |
| name, language, preferences | the `workspaceMember` record (6) | no `locale` on the membership: the engine reads the record's (`docs/notes/locales.md`); against section 10 of the specification |
| role of a member, of a key | `role_id` of the membership, of the key | `getRoles.workspaceMembers`, `apiKeys.role` (decision 1) |
| rights and restrictions of a role; a webhook with its role and its secret | state entities | events are metadata events (5) |
| settings of the workspace, invite hash, role of new members | the state entity `Workspace` | the public data of the sign-in page. **Not** the `crm_auth_workspace` of section 10: the state holds it all already (`compat/workspace-state.json:512`), and a second copy is what decision 1 forbids |
| a key: name, end, revocation | `crm_auth_api_key` | roots `apiKeys`, `apiKey`. The imported `ApiKey` entities are copied into it by the identity import as keys without a token (`keys/list` must show them); the state root is no longer served |

Tables, all `SCHEMAFULL` with a `data` object as today:

| table | key and columns | unique / index | new |
|---|---|---|---|
| `crm_auth_user` | `data.verified`, absent reads as true | `email_key` unique | field |
| `crm_auth_membership` | column `role_id`; `data.role_target` (id, universal id, time: frames show them, 38) | `live_key` unique; index `role_id` | column |
| `crm_auth_session` | `data.revoked_reason`: USER_REVOKED (58), PASSWORD_CHANGED (`sessions/reset`), MEMBER_REMOVED (ours) | three hashes unique | field |
| `crm_auth_login_token` | | index `user_id` | index |
| `crm_auth_api_key` | without `secret_hash`; `data.role_target` | the index on the secret goes; index `role_id` | changed |
| `crm_auth_secret` | **record id = SHA-256 of the secret**; `owner` (`key:<id>`, `token:<id>`), `created_at`, `expires_at` | the record id; index `owner` | table |
| `crm_auth_token` | id; `kind` invitation or reset; `live_key` = `invitation:<workspace>:<address>` or `reset:<user>`; `expires_at`; data: address, role, language | `live_key` unique; index `workspace_id` | table |
| `crm_auth_variable` | `<user>:<workspace>:<name>`, value (36, 70) | the record id | table |
| `crm_auth_access` | one row a workspace: `rev`, `change` | the record id | table |
| `crm_auth_attempt` | its own window length. Today every attempt deletes rows older than twice the **caller's** window (`auth.rs:933-942`), so a mail limit of a week would be wiped by the next sign-in | | column |
| `crm_mail` | id; `kind`, `subject` (token or user), `state`, `tries`, `next_at`, `error` | index `state` | table |

- **Store opened first by this version**: every key's `secret_hash` becomes a row of `crm_auth_secret`, `role_id` columns are filled, the identity mark gets version 2. One transaction. An older gateway refuses version 2 (`crm-store/src/auth.rs:142`) instead of finding no key.
- **Readable secrets**: the webhook's secret (56) and the invite hash (26) have to be readable. `crm_state_event` stores whole documents before and after (`schema.rs:77-78`), so it would keep them for ever. `crm-store` gets a closed list of (kind, field) that the journal writes as `"***"`; the entity row alone holds the value. The importer takes `Webhook.secret` from now on (left out today, `docs/notes/workspace-state.md:72`).
- **What frames show and the API does not**: `createdAt`, `canCreateAllObjectRecords`, `isSystemSideEffect`, the ids of role targets and object permissions (streams of `roles/create`, `object-hidden`). Kept in an entity `RoleHidden` beside the role. For imported roles they are unknown: ids are derived (UUID v5 of role and object), times are those of the import. A difference by design.

## 3. How such a write runs
`Store::change_access`, one method of the `Store` trait. It takes: the identity operations (a closed list), an optional record batch, an optional `StateChange`, mails to queue, sessions to end, and what the caller **expects**.
The store cannot compute a right (`crm-perm` needs the role document). So it does not ask "may this caller", it asks "is everything the gateway computed it from still so":
1. Gateway: take `writing` (`crm-gateway/src/state/write.rs:288`); read the access row, one `Current` of the state, session and membership, in this order; compute the right, then look at the input (4), then the change and the answer.
2. Store: `apply_lock`, then `auth_lock`, always in this order (no code takes both today). Begin. Read again: `rev`, the state's generation, revision and stale flag, the caller's session and membership, and every row the write names. Only the session is read without being guarded: one that ends at the same moment is as good as one that ends just after.
3. Write everything; count the administrators that are left; write the access row (`rev` + 1, the change's id). Commit.
4. An error of the commit is not believed: the access row is read again, as `reconcile` does with the state mark (`standalone.rs:396`). Our `change` in it: it landed. `rev` as expected: nothing landed. Not readable: unknown, the state is dropped and the workspace's streams are cut, as for a view write.
5. Swap state and snapshot, end the streams of ended sessions, queue the frames, answer.

If something moved, the gateway starts again at 1 (4 attempts, `MAX_ATTEMPTS`), and **the refusal then comes from the ordinary rule, in the reference's words**. After the fourth: `eck_conflict`, nothing written. Password hashing (Argon2id) runs before 1, never under a lock. `apply` is split into itself and `apply_in(&tx, ..)`; `state_change_in` takes a transaction already (`standalone.rs:441`).

| write | one transaction holds | read again inside | if it does not hold |
|---|---|---|---|
| own settings (6 to 12) | member record (in step B the ordinary `apply`); the profile variable gone (70, from F) | session, own membership; for another's member also `rev` | "Session is invalid or has expired."; rule 2 |
| end a session, the others (58, 59) | session rows with reason | the row: the caller's, not ended | `false`; "Session not found" |
| role of a member (38) | `role_id`, new role target, access row | `rev`, target member, role, administrators | WORKSPACE_MEMBER_NOT_FOUND, ROLE_NOT_FOUND, CANNOT_UNASSIGN_LAST_ADMIN **[source]** |
| removal, own account (39, 15) | membership, record with what hangs on it, role target, sessions, login and reset tokens, variables, user deleted with `email_key` null, access row | `rev`, member, administrators | "Workspace member to delete not found in workspace" (`invitations/remove-unknown`), CANNOT_DELETE_LAST_ADMIN_USER |
| role and restrictions (40 to 46) | entities, roots, state mark, access row | `rev`, state mark | made again: ROLE_NOT_FOUND, ROLE_LABEL_ALREADY_EXISTS |
| role deleted (50) | the same, and its members (and open invitations, question 5) to the default role | the same; no key holds it | ROLE_NOT_FOUND; ROLE_CANNOT_BE_ASSIGNED_TO_ENTITY (`roles/delete-own` shows it for keys) |
| key made, role of a key (48, 52) | key, role target, access row | `rev`: the role exists and is for keys | ENTITY_NOT_FOUND, ROLE_CANNOT_BE_ASSIGNED_TO_ENTITY |
| token of a key (51) | secret row, key row rewritten | key: not revoked, not run out | "This API Key is revoked", "This API Key has expired" |
| key changed, revoked (54) | key row, access row on revoking | key row | null for an unknown one; "... cannot be reactivated" |
| webhook (56, 57); workspace (16 to 27) | entity, state mark, access row | state mark, `rev`; the role named exists | WEBHOOK_NOT_FOUND, INVALID_WEBHOOK_INPUT; ROLE_NOT_FOUND |
| invite, again, take back (30 to 33) | token rows (old one and its secrets gone), mails, access row | `rev`, `live_key`, address of no member | an entry of `errors` (31); "Invalid appToken"; `error` |
| joining (35 to 37) | user, membership, record, two variables, login token; invitation and its secrets gone; access row | invitation by hash, not run out, its address; or the open link's hash; role; address free | the words of 35 |
| reset link (60) | token row replaced, mail | user | `true` in any case |
| new password (62) | user, reset token and secrets gone, sessions ended, login tokens gone, mail | reset token by hash, not run out; user | "Token is invalid" |

## 4. The races, step by step
T1 and T2 begin on the same snapshot; no lock is assumed.
1. **Two administrators demote each other.** T1 (by A) reads A and B, writes B's membership. T2 (by B) reads the same, writes A's. The written keys are different, so without a guard **both commit and nobody is administrator**. Counting does not help: T1 counts A, T2 counts B, both see one left. With the access row both write one key: the second commit fails, nothing of it landed. Its next attempt reads B as a Member: "Entity performing the request does not have permission" (2).
2. **The last administrator removed and demoted at once.** A and B are administrators. T1: B takes itself away. T2: C, who has a custom role with the right ROLES, demotes A. Different rows, each counts one left, both commit without a guard. With the access row the second attempt counts none left: CANNOT_DELETE_LAST_ADMIN_USER for a removal (39), CANNOT_UNASSIGN_LAST_ADMIN for a role (upstream `permissions/role-assignment/role-assignment-write.service.ts:352-359` **[source]**). If the loser's caller lost its own right or membership meanwhile, it gets that refusal first. Aimed at one person both write one membership and conflict anyway. Administrator = the role with the universal identifier `20202020-02c2-43f2-b94d-cab1f2b532eb`, which nobody can edit (43).
3. **An invitation joined twice.** Both delete the same token row, and both claim one `email_key`: two conflicts, no further guard needed for single use. The second attempt finds no token and a known user: right password, a login token and nothing written (`invitations/ada-known-right`); wrong, "Wrong password"; another person, "User does not have access to this workspace" (`ada-spent-token`).
4. **A reset token used twice.** Both delete the same token row and write the same user. The second attempt: "Token is invalid" (`sessions/reset-again`).

Three more, not in the brief:
5. **A session born during a removal or a reset.** `apply_exchange` reads neither user nor membership again (`auth.rs:733-760`), and `issue_login_token` does not look whether the password that was checked is still the user's (`auth.rs:707-722`). A sign-in checked against the **old** password can end in a session after the reset. Mend, in step B: both **write the user row**, compare the password hash the sign-in was checked against (as `rehash_password` does) and the live membership; reset and removal delete the user's login tokens.
6. **A role deleted while it is given**, to a member, a key or by an invitation. T1 moves the members it sees, T2 gives the role to one more: disjoint, and a member of a role that is not there is refused everything (`permissions.rs:94`). The access row decides.
7. **A token made while its key is revoked.** Harmless even if both land: the key row is asked at every request. The token write rewrites the key row all the same, so that the answer is never a dead token.

## 5. A later token of an API key: several hashes
| | several hashes a key (**recommended**) | a token signed with the key's id (the reference, 51) |
|---|---|---|
| revoking the key | one row, asked at every request | the same |
| tokens shown already | go on until their own end or the key's; each is a row with an age, one can be ended alone later | go on; nobody knows how many there are |
| a copied store | nothing usable: SHA-256 of 32 random bytes | with the signing key in the store the copy **makes a token of every key**; outside it, one more secret of the deployment whose loss ends all tokens at once |
| cost | one read by record id a request, as today; a row a token | a signature a request |

It fits (51): a key holds no secret, the token comes by a second call, as often as one likes. Form as today: `key_` and 43 characters. Run-out hashes are cleared at the next call; 1,000 live ones a key is the cap, refused by name. The earlier of the token's end and the key's counts. For the key's end that is **[unseen]** (question 4). The command `key issue` makes a key and its first token in one go, as before.

## 6. Open streams after a change of rights (decision 6)
- **Session ended or member removed**: `change_access` returns the ids of the sessions it ended. The gateway calls `close_session` for each **before** it queues the frames of the write. What a cut stream has queued is not sent (`stream.rs`, `Entry.cut`). `session_is_live` (`identity.rs:461`) asks the membership too, for a removal whose cut was lost with the process.
- **Right lost, session alive**: the stream stays. A cut would be simpler, but the recordings show the role events arriving at the very member whose role changed (streams of `roles/*`), and a cut loses them.
- **The queue holds events, not text.** Today it holds rendered strings (`tx: mpsc::Sender<String>`), judged when they were queued. It becomes the event and what it needs: *nothing* (roles, role targets, permissions: told to everybody, 5), *this user* (own menu items), or *read of object O and fields F* (record events). Where `alive` is asked before each frame, the caller's membership, `rev` and the state's revision are read, the rights are computed if one of them moved, and the event is judged, cut down to readable fields and rendered. Not allowed: dropped, nothing is said.
- So nothing leaves after the commit that the new rights forbid, except a frame already handed to the socket. A right gained sends nothing afterwards; the browser reads again, as with the reference.
- A request that is running ends with the rights it began with (47 says "from the next request"). A record write planned under a **changed role document** is made again (`ModelStamp`, section 8); one of a member who got **another role** meanwhile is not. Step C builds the queue; the *read of O* arm is used once WP-079 sends record events.

## 7. Mail
Settings: the reference's names (upstream `core-modules/twenty-config/config-variables.ts:495-563`): `EMAIL_DRIVER`, `EMAIL_FROM_ADDRESS`, `EMAIL_FROM_NAME`, `EMAIL_SMTP_HOST`, `_PORT` (587), `_USER`, `_PASSWORD`, `_NAME`, `_NO_TLS`. No TLS only if `_NO_TLS` says so. An SMTP library on rustls, which the workspace has already.
**States**: `queued`, `sending`, then `sent`, `failed` or `dropped`. The row is written in the transaction that writes the token, and names the token or the user, nothing else.

| moment | written | after a crash here |
|---|---|---|
| the request | token without a secret, row `queued` | the task finds the row at the start |
| try begins, one transaction | token still there? else `dropped`. Secret made; its hash in `crm_auth_secret`; `sending`, `tries` + 1 | a hash whose secret nobody knows. The row is `sending` at the start: tried again with a new secret |
| the mail goes out, no lock held | nothing | **sent, not marked: a second mail with a second link.** Both links open the same token, one use spends it |
| answer of the server | `sent`; or `queued` with `next_at`; or `failed` | as above |

- **Where the secret lives**: in the memory of the sending task, for one try. The request never sees it, so it cannot be logged there. **Where the address lives**: an invitation's in its token row, until it is joined, replaced or taken back (the list shows run-out ones too, 33); of a reset only in the user row. It is read when the mail is sent.
- Weighed and rejected: the secret in the queue until sent. Simpler, one link a mail, but a store copied in that time opens accounts, against decision 4.
- **Tries**: invitation and "password changed" 5 (0, 1, 5, 30, 120 minutes); reset 4 within the token's five minutes. A final refusal of the server is `failed` at once. An invitation then stays in the list and can be sent again. `sent` rows go after 30 days.
- **Log**: one line (queue id, kind, tries, class of error). The server's answer is left out, it may hold the address; the library's own log lines are off, and a test holds that.
- **Limits** **[source]**, not recorded: 10 invitations an address a week, 20 a sender a day (50 to the own domain) (upstream `core-modules/workspace-invitation`), 3 reset links an address in 15 minutes (`core-modules/auth/auth.resolver.ts:173`). Built with `crm_auth_attempt`: a reset link can be asked for by anybody, so without a limit this server mails strangers on demand.
- `EmailPasswordResetLink` answers first and works after, as the reference does. Names in a mail are escaped. Texts: 30, 61, 62.

## 8. A role write and the state; what WP-087 has to give
One transaction, so no order has to be found: entities, roots, memberships, keys, access row. The generation stays (only an import changes it), the revision goes up by one, `model_revision` becomes that revision, since `Role` is on the raising list (WP-087, 2.4). The next snapshot is built **before** the commit; if that fails nothing was written. After it state and snapshot are swapped together. A request that read the membership before and the state after a deletion meets a role that is gone: it reads the membership once more before it is refused. The role of a **member** is not in the state: it moves `rev` only.

| needed from WP-087 | for | without it |
|---|---|---|
| step 3: one `Current` a request, the caller computed from it | roles, webhooks, workspace | the caller is computed before the state is read; a role changed in between is judged by the old one |
| step 4: snapshot swapped with the state | the same | rights are still read from the state at each request, so it only costs time |
| step 5: `model_revision`, the two lists, `ModelStamp`, `ModelMoved` | roles | a record write in flight lands under a right that is gone |
| of step 7 **only**: `StateChange` puts entities and roots (WP-075 wants it too) | the same three | nothing can be written: today it puts view rows only (`crm-store/src/state.rs:102-124`) |
| on the lists: `RoleHidden` raises; `Webhook`, roots `webhooks`, `webhook` and `getApiKeyRoles` do not | | a kind on neither list is refused by name |

Role writes do not go through `change_model`: its row `crm_state_control:model` says that the shape of records changed, and it allows `--identity`, which is just what must be refused here. `Workspace` raises too, so saving the workspace's name makes the record writes in flight run once more. Accepted.

## 9. Imports and migration
The identity mark gets `native: {since, change}`, written by the first write of section 3 that an import would undo: all but own settings, sessions, passwords and tokens of keys. With it set, `replace_identity` refuses **inside its transaction**; so do the state import and the records import (it would bring back removed members). The way back is an import into a new directory.

| | `crm-migrate` | identity import (store without `native`) |
|---|---|---|
| user, membership, session, login token, key, attempt | the live rows, as today | as today; keys of the reference added without a token |
| secret, token, variable, access row, mail | the live rows | not touched. Open invitations of the reference are **not** carried: their tokens are readable there and would have to be hashed; they are sent again |
| identity mark | the upgraded seed's, **and `native` of the live one** (today the whole mark is replaced, `crm-migrate/src/build.rs:175`) | written |
| role, webhook, `Workspace` | `native-state-change`, as today, until WP-088 merges them | not touched |

The new tables join `IDENTITY_TABLES` (`crm-migrate/src/input.rs:305`) and `CONTINUITY_TABLES` (`crm-storediff/src/continuity.rs:24`). **`native-identity`** (`checks.rs:234`) refuses today if a user or member id differs from the seed's: the first person who joins would strand the store. It becomes: native people are carried if each role they hold is in the result, each member record is there, and no address meets one the upgraded seed adds; else refused with the row. So after this package a store with native **people** migrates, one with a native **role, webhook or setting** does not. That has to stand in the operator's note.

## 10. Refused by name
Recorded refusals keep the reference's words (the table of section 3). These are ours, `eck_unsupported` unless said otherwise:

| what | words |
|---|---|
| `DeleteCurrentWorkspace`, `ActivateWorkspace`; `SignUp` on an empty store | "<operation>: this server does not make or end a workspace". With a workspace there, `SignUp` and `SignUpInNewWorkspace` get the recorded SIGNUP_DISABLED (65) |
| `Impersonate`, `StopImpersonation`, `GeneratePlaygroundToken` | "<operation>: this server gives no session or token in another's name" |
| `SendInvitations` with addresses, `ResendWorkspaceInvitation`, `EmailPasswordResetLink` | "<operation>: no mail sender is configured (EMAIL_DRIVER=SMTP, EMAIL_SMTP_HOST)" |
| `UpdateUserEmail` | "UpdateUserEmail: the address of a user is not changed on this server yet" |
| of `UpdateWorkspace`: assistant, required two-factor, impersonation allowed | "UpdateWorkspace: <field> is not served". Own domain, Google, Microsoft, event logs: recorded refusals (19, 21, 22) |
| verified addresses, approved domains (section 11 of the specification) | "<operation>: this server does not verify addresses" |
| a language or a place to open records that does not exist (9) | "UpdateWorkspaceMemberSettings: <value> is not a <language, place to open records>" |
| our limits | more than 10,000 records that name the removed member: as today (`docs/notes/write-side-effects.md:83`); "GenerateApiKeyToken: this key has 1000 live tokens" |
| imports (section 9) | "this store holds people or settings written here since <time>; an import would undo them. Import into a new directory" |
| four attempts, all moved | `eck_conflict`: "access changed 4 times while the request was made; nothing was written" |

`onboardingStatus` of a new member is PROFILE_CREATION, not SYNC_EMAIL (37): this server has no mailboxes to connect, the frontend sends a person with that status to the screen of that step (`packages/twenty-front/src/modules/app/hooks/usePageChangeEffectNavigateLocation.ts:170-173`), and the skip is WP-082's (`compat/surface-decisions.toml:334`). Both variables are written (36). A difference by design, like (14).

## 11. Steps
| step | files | tests | twin | before the others are merged |
|---|---|---|---|---|
| **B** settings, sessions | `crm-auth/src/{model,session,login}.rs`, `auth.rs`, `crm-gateway/src/identity/{ops,settings}.rs`; a probe of section 1 on SurrealKV: two transactions at once on one open store, our locks left out; race 5 | probe; 200 rounds of race 5; seven callers | `profile` without the address, `sessions` to `revoke-own-read` | needs nobody |
| **C1** `change_access`, access row, member's role, removal, own account; the queue of events | `crm-store/src/{lib,auth,schema,standalone}.rs`, `auth.rs`, `crm-gateway/src/{stream,identity}.rs`, `crm-import`, `crm-migrate`, `crm-storediff` | races 1, 2, 200 rounds each, **with the locks and with a test seam that leaves them out**; every `CommitFault` (`standalone.rs:115`); a migration with native people | `invitations`: role, remove; `sign-up`: delete-account | needs nobody |
| **C2** roles, restrictions | `crm-gateway/src/state/roles.rs` (new), `crm-state`, `check_state_change`, journal list | race 6; frame queued before a right is lost | `roles` | WP-087 steps 3 and 5, entities in `StateChange` |
| **D1** keys | `crm-auth/src/apikey.rs`, `auth.rs`, `identity/keys.rs` (new) | race 7; a store of today opened and its key used | `keys` to `revoked-update` | C1 |
| **D2** webhooks; **E** workspace | `state/{webhooks,workspace}.rs` (new), importer | the journal has no secret | `keys`: webhooks; `workspace` | as C2 |
| **F** mail, invitations, joining | `crm-gateway/src/mail.rs`, `identity/invitations.rs` (new) | race 3; a crash at each line of the table in section 7; SMTP server of the test | `invitations`, `sign-up`: closed, exists | C1. The public link needs E to be opened or closed |
| **G** forgotten password | `identity/reset.rs` (new) | race 4 | `sessions`: reset | F |

So if WP-087 is late: B, C1, D1, F, G first. **Record frames** are in 34 cases (`profile` 26, `workspace` 2, `invitations` 6) and need WP-079; until then the twin lists them as not told, by name. The grep for secrets runs over log, both journals, queue and frames in every step. The twin's masks must allow member id = membership id, which is our convention.

## 12. Open questions
| | the recordings do not say | recommendation | cheapest observation |
|---|---|---|---|
| 1 | what a removal does to a member who **owns something** (39 removed people who owned nothing). Upstream hands private views to an administrator, the acting one first (`permissions/metadata-permissions/services/private-metadata-successor-transfer.service.ts`), and menu items go with the membership (`navigation-menu-item.entity.ts:109`) **[source]** | the same, in the one transaction; join columns emptied without an event, as the engine does for a destroy (`docs/notes/write-side-effects.md:20-22`). Until observed: refused by name if the member owns a private view | one run of `invitations`: Ada makes a private view and a favourite, owns a company; remove her; rows, stream, `getViews` |
| 2 | the words when the only administrator is demoted by somebody else | [source], section 4 | one case in `roles`: Ada with the right ROLES demotes the administrator |
| 3 | whether the conflict rules of section 1 hold on our store | the access row, whatever the answer | the probe, first thing in step B |
| 4 | whether a token works after its key's end, if its own end is later | no | one case in `keys`: `expiresAt` of the key set to the past, then `Probe` |
| 5 | an open invitation to a role that is deleted | the default role, as its members (50) | in `roles`: invite with a role, delete it, join |
| 6 | the refusal when a mail limit is reached, and the sender's name in an invitation | the numbers and words of upstream; "<first> <last> (via Twenty)" | eleven `ResendWorkspaceInvitation` in a row; one mail to an SMTP catcher |
| 7 | deleting a role a **webhook** or a key holds, if the default role is for keys | keys as members; a webhook is refused by name | in `keys`: delete the role of a key and of a webhook |
