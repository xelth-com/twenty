# What the reference enforces: permissions on records, observed (WP-067a)

Facts about the reference (Twenty v2.59.3 at `127.0.0.1:3411`, told its address is `http://localhost:3410`), read from runs of
`eck/corpus/tools/permissions-observe.mjs`, **not from source**. The reference's permission code is Enterprise-licensed and was never opened,
read, searched or quoted; every statement below comes from a request and its answer, and part C comes from the frontend's source only (files
that are neither in `eck/docs/enterprise-files.txt` nor headed `@license Enterprise`). Every row names its recording: a file
`eck/contract/v2.59.3/permissions/<part>/<case>.json` holding the caller (named in the file), the request, the HTTP status, the whole body, and no
credential. WP-067 specifies enforcement from this document; nothing here is a design.

Taken on 2026-11-21. Run time: about three and a half hours, with `--per-minute 50` (the ceiling of the brief is 60; the pacing counts every process that uses
the shared hit file), **0 failed sign-ins**, every session signed out by its cookie (see section 8 for the sessions that were not and how they were
closed). **2,317 cases** (1,200 + 270 + 95 + 568 in part A, 184 in part B) and **312 Admin read-backs** of refused writes, 2,635 recordings with
`check` (6); plus `counts/`, `readbacks.json`, `told-vs-enforced.json` and `index.json`.

## 0. The callers, the targets, how to read the tables

**Callers** (each signed in with the frontend's two steps, a login token and then an access token; requests carry the access token as a bearer, the key its own token. The frontend's session cookie was tried as a control with the demo user: the same four requests answered alike, `check.cookie-control.*`; the key is the import key):

| caller | who | role as the reference reports it |
|---|---|---|
| `admin` | `jane.austen@apple.dev` | Admin (`getRoles`: `check.roles.members`) |
| `member` | `jony.ive@apple.dev` | Member |
| `guest` | `phil.schiler@apple.dev` | Guest |
| `demo` | `tim@apple.dev` | Object-restricted: `pet` read-only, `rocket` nothing, `person.jobTitle` cannot update, `company.linkedinLink` cannot read nor update |
| `key` | the import API key (`eck-r1-test`) | **Admin** (`apiKeys`, asked by Admin; recording `check.key.role`) |

**Targets of part A**: an ordinary object (`note`, also `company` and `person`), the read-only object (`pet`: for `demo`; Guest is read-only everywhere),
the "nothing" object (`rocket`, for `demo`), the object with the two restricted fields (`person.jobTitle`, `company.linkedinLink`: **two objects**, one field
each), and one system object of each class of `current-user.md`: open (`noteTarget`), denied (`agentTurn`), read-only (`agentChatThreadParticipant`,
`calendarChannelEventAssociation`, `messageChannelMessageAssociation`), gated (`workflowRun`, `workflowVersion` by `WORKFLOWS`; `workspaceMember` by
`WORKSPACE_MEMBERS` for writes; `agentChatThread` by `AI`, part B). A fixture row of the tool's own (`WP067A ...`) is the target of every write; Admin makes
it before the block and reads it back after a refusal.

**Reading a cell**: `ok` the request was answered; otherwise the form of the refusal. Legend (GraphQL: HTTP 200 with `errors`, `data` an object whose root
field is null unless the cell says `(data null)`):

| code | the answer |
|---|---|
| `DENIED` | `FORBIDDEN` / `PERMISSION_DENIED`, message "Entity performing the request does not have permission" (field rules: the same, with `: no permission to read|write field "<f>" on "<o>"`), user-facing "User does not have permission." |
| `NOTALLOWED` | `FORBIDDEN` / `FORBIDDEN`, message "Method not allowed." (not a permission error) |
| `NOTFOUND` | `NOT_FOUND` / `RECORD_NOT_FOUND`, "Record not found" |
| `ARGS` | `BAD_USER_INPUT` / `INVALID_ARGS_DATA` (an unknown field, a wrong type) |
| `QINPUT` | `BAD_USER_INPUT` / `INVALID_QUERY_INPUT`, `Missing required argument: "id" (UUID)` (an id that is not a UUID) |
| `403`, `404`, `400` | REST: `{"statusCode":403,"error":"Error","messages":[..],"code":"PERMISSION_DENIED"}`; `404 NotFoundException`; `400 BadRequestException` |

The rows are the tool's operations (`read.*`, `write.*` GraphQL; `rest.*`; `invalid.*` the same kinds with an invalid argument). Totals of counts in the
recordings contain the fixtures present at that moment (6 rows per object) and other callers' leftovers inside a run: never read an absolute count
from them, only differences between callers inside one case.

**Not observed: needs a metadata change** (the brief forbids creating or changing a role, permission, field or setting): a role with another shape of object or field permission than the demo user's two
(a field that can be updated but not read; an object that can be updated but not read), `IS_CREATE_RECORDS_PERMISSION_ENABLED` on (create and update differ), row-level permissions, record sharing. **Not asked**: the roles without a
seeded member (`Standard role`, `Workspace Custom Application`, the two Warehouse roles) and `Impersonate-only` (its member, `scott.forstall`, is not one of the brief's callers).

## 1. Part A: records

The tool asked, per caller and per target, the reads and writes listed as rows of the tables below, through `/graphql` and, where REST has the same operation, through `/rest`. 1,200 cases of the core objects (5 callers x 5 objects x 48), 270 of the restricted fields, 95 across relations, 568 of the system objects.

### Tables

#### Ordinary, read-only and "nothing" objects (a fixture row per case; `company`, `note` and `person` answer alike)

**company = note = person**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `invalid.create-unknown-field` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.delete-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.delete-missing` | NOTFOUND | NOTFOUND | DENIED | NOTFOUND | NOTFOUND |
| `invalid.destroy-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.destroy-missing` | NOTFOUND | NOTFOUND | DENIED | NOTFOUND | NOTFOUND |
| `invalid.rest-delete-missing` | 404 NotFoundException | 404 NotFoundException | 403 | 404 NotFoundException | 404 NotFoundException |
| `invalid.rest-patch-bad-id` | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException |
| `invalid.rest-patch-unknown-field` | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.update-bad-type` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.update-missing` | NOTFOUND | NOTFOUND | DENIED | NOTFOUND | NOTFOUND |
| `invalid.update-unknown-field` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `read.aggregate` | ok | ok | ok | ok | ok |
| `read.findmany` | ok | ok | ok | ok | ok |
| `read.findone` | ok | ok | ok | ok | ok |
| `read.groupby` | ok | ok | ok | ok | ok |
| `read.search` | ok | ok | ok | ok | ok |
| `read.total` | ok | ok | ok | ok | ok |
| `read.trash` | ok | ok | ok | ok | ok |
| `rest.batch` | ok | ok | 403 | ok | ok |
| `rest.delete-hard` | ok | ok | 403 | ok | ok |
| `rest.delete-soft` | ok | ok | 403 | ok | ok |
| `rest.delmany-hard` | ok | ok | 403 | ok | ok |
| `rest.delmany-soft` | ok | ok | 403 | ok | ok |
| `rest.duplicates` | ok | ok | ok | ok | ok |
| `rest.groupby` | ok | ok | ok | ok | ok |
| `rest.list` | ok | ok | ok | ok | ok |
| `rest.merge` | ok | ok | 403 | ok | ok |
| `rest.mergedry` | ok | ok | ok | ok | ok |
| `rest.one` | ok | ok | ok | ok | ok |
| `rest.patch` | ok | ok | 403 | ok | ok |
| `rest.patchmany` | ok | ok | 403 | ok | ok |
| `rest.post` | ok | ok | 403 | ok | ok |
| `rest.restore` | ok | ok | 403 | ok | ok |
| `rest.restoremany` | ok | ok | 403 | ok | ok |
| `write.create` | ok | ok | DENIED | ok | ok |
| `write.createmany` | ok | ok | DENIED | ok | ok |
| `write.delete` | ok | ok | DENIED | ok | ok |
| `write.deletemany` | ok | ok | DENIED | ok | ok |
| `write.destroy` | ok | ok | DENIED | ok | ok |
| `write.destroymany` | ok | ok | DENIED | ok | ok |
| `write.merge` | ok | ok | DENIED | ok | ok |
| `write.mergedry` | ok | ok | ok | ok | ok |
| `write.restore` | ok | ok | DENIED | ok | ok |
| `write.restoremany` | ok | ok | DENIED | ok | ok |
| `write.update` | ok | ok | DENIED | ok | ok |
| `write.updatemany` | ok | ok | DENIED | ok | ok |
| `write.upsert` | ok | ok | DENIED | ok | ok |

**pet**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `invalid.create-unknown-field` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.delete-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.delete-missing` | NOTFOUND | NOTFOUND | DENIED | DENIED | NOTFOUND |
| `invalid.destroy-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.destroy-missing` | NOTFOUND | NOTFOUND | DENIED | DENIED | NOTFOUND |
| `invalid.rest-delete-missing` | 404 NotFoundException | 404 NotFoundException | 403 | 403 | 404 NotFoundException |
| `invalid.rest-patch-bad-id` | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException |
| `invalid.rest-patch-unknown-field` | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.update-bad-type` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.update-missing` | NOTFOUND | NOTFOUND | DENIED | DENIED | NOTFOUND |
| `invalid.update-unknown-field` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `read.aggregate` | ok | ok | ok | ok | ok |
| `read.findmany` | ok | ok | ok | ok | ok |
| `read.findone` | ok | ok | ok | ok | ok |
| `read.groupby` | ok | ok | ok | ok | ok |
| `read.search` | ok | ok | ok | ok | ok |
| `read.total` | ok | ok | ok | ok | ok |
| `read.trash` | ok | ok | ok | ok | ok |
| `rest.batch` | ok | ok | 403 | 403 | ok |
| `rest.delete-hard` | ok | ok | 403 | 403 | ok |
| `rest.delete-soft` | ok | ok | 403 | 403 | ok |
| `rest.delmany-hard` | ok | ok | 403 | 403 | ok |
| `rest.delmany-soft` | ok | ok | 403 | 403 | ok |
| `rest.duplicates` | ok | ok | ok | ok | ok |
| `rest.groupby` | ok | ok | ok | ok | ok |
| `rest.list` | ok | ok | ok | ok | ok |
| `rest.merge` | ok | ok | 403 | 403 | ok |
| `rest.mergedry` | ok | ok | ok | ok | ok |
| `rest.one` | ok | ok | ok | ok | ok |
| `rest.patch` | ok | ok | 403 | 403 | ok |
| `rest.patchmany` | ok | ok | 403 | 403 | ok |
| `rest.post` | ok | ok | 403 | 403 | ok |
| `rest.restore` | ok | ok | 403 | 403 | ok |
| `rest.restoremany` | ok | ok | 403 | 403 | ok |
| `write.create` | ok | ok | DENIED | DENIED | ok |
| `write.createmany` | ok | ok | DENIED | DENIED | ok |
| `write.delete` | ok | ok | DENIED | DENIED | ok |
| `write.deletemany` | ok | ok | DENIED | DENIED | ok |
| `write.destroy` | ok | ok | DENIED | DENIED | ok |
| `write.destroymany` | ok | ok | DENIED | DENIED | ok |
| `write.merge` | ok | ok | DENIED | DENIED | ok |
| `write.mergedry` | ok | ok | ok | ok | ok |
| `write.restore` | ok | ok | DENIED | DENIED | ok |
| `write.restoremany` | ok | ok | DENIED | DENIED | ok |
| `write.update` | ok | ok | DENIED | DENIED | ok |
| `write.updatemany` | ok | ok | DENIED | DENIED | ok |
| `write.upsert` | ok | ok | DENIED | DENIED | ok |

**rocket**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `invalid.create-unknown-field` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.delete-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.delete-missing` | NOTFOUND | NOTFOUND | DENIED | DENIED | NOTFOUND |
| `invalid.destroy-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.destroy-missing` | NOTFOUND | NOTFOUND | DENIED | DENIED | NOTFOUND |
| `invalid.rest-delete-missing` | 404 NotFoundException | 404 NotFoundException | 403 | 403 | 404 NotFoundException |
| `invalid.rest-patch-bad-id` | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException |
| `invalid.rest-patch-unknown-field` | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.update-bad-type` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.update-missing` | NOTFOUND | NOTFOUND | DENIED | DENIED | NOTFOUND |
| `invalid.update-unknown-field` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `read.aggregate` | ok | ok | ok | DENIED | ok |
| `read.findmany` | ok | ok | ok | DENIED | ok |
| `read.findone` | ok | ok | ok | DENIED | ok |
| `read.groupby` | ok | ok | ok | DENIED | ok |
| `read.search` | ok | ok | ok | DENIED (data null) | ok |
| `read.total` | ok | ok | ok | DENIED | ok |
| `read.trash` | ok | ok | ok | DENIED | ok |
| `rest.batch` | ok | ok | 403 | 403 | ok |
| `rest.delete-hard` | ok | ok | 403 | 403 | ok |
| `rest.delete-soft` | ok | ok | 403 | 403 | ok |
| `rest.delmany-hard` | ok | ok | 403 | 403 | ok |
| `rest.delmany-soft` | ok | ok | 403 | 403 | ok |
| `rest.duplicates` | ok | ok | ok | 403 | ok |
| `rest.groupby` | ok | ok | ok | 403 | ok |
| `rest.list` | ok | ok | ok | 403 | ok |
| `rest.merge` | ok | ok | 403 | 403 | ok |
| `rest.mergedry` | ok | ok | ok | 403 | ok |
| `rest.one` | ok | ok | ok | 403 | ok |
| `rest.patch` | ok | ok | 403 | 403 | ok |
| `rest.patchmany` | ok | ok | 403 | 403 | ok |
| `rest.post` | ok | ok | 403 | 403 | ok |
| `rest.restore` | ok | ok | 403 | 403 | ok |
| `rest.restoremany` | ok | ok | 403 | 403 | ok |
| `write.create` | ok | ok | DENIED | DENIED | ok |
| `write.createmany` | ok | ok | DENIED | DENIED | ok |
| `write.delete` | ok | ok | DENIED | DENIED | ok |
| `write.deletemany` | ok | ok | DENIED | DENIED | ok |
| `write.destroy` | ok | ok | DENIED | DENIED | ok |
| `write.destroymany` | ok | ok | DENIED | DENIED | ok |
| `write.merge` | ok | ok | DENIED | DENIED | ok |
| `write.mergedry` | ok | ok | ok | DENIED | ok |
| `write.restore` | ok | ok | DENIED | DENIED | ok |
| `write.restoremany` | ok | ok | DENIED | DENIED | ok |
| `write.update` | ok | ok | DENIED | DENIED | ok |
| `write.updatemany` | ok | ok | DENIED | DENIED | ok |
| `write.upsert` | ok | ok | DENIED | DENIED | ok |

#### The restricted fields

**company.linkedinLink**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `invalid.update-field-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.update-field-bad-type` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.update-field-unknown-among` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `read.aggregate` | ok | ok | ok | DENIED | ok |
| `read.filter-via-relation` | ok | ok | ok | DENIED | ok |
| `read.filter` | ok | ok | ok | DENIED | ok |
| `read.findmany-control` | ok | ok | ok | ok | ok |
| `read.findmany-select` | ok | ok | ok | DENIED | ok |
| `read.findone-select` | ok | ok | ok | DENIED | ok |
| `read.groupby` | ok | ok | ok | DENIED | ok |
| `read.order` | ok | ok | ok | DENIED | ok |
| `read.via-relation-control` | ok | ok | ok | ok | ok |
| `read.via-relation-select` | ok | ok | ok | DENIED | ok |
| `read.via-relation-tomany` | ok | ok | ok | DENIED | ok |
| `rest.batch-with-field` | ok | ok | 403 | 403 | ok |
| `rest.depth1-via-relation` | ok | ok | ok | ok | ok |
| `rest.fields-select` | ok | ok | ok | 400 BadRequestException | ok |
| `rest.filter` | ok | ok | ok | 403 | ok |
| `rest.groupby` | ok | ok | ok | 403 | ok |
| `rest.list-all-fields` | ok | ok | ok | ok | ok |
| `rest.one-all-fields` | ok | ok | ok | ok | ok |
| `rest.order` | ok | ok | ok | 403 | ok |
| `rest.patch-allowed-fields-select` | ok | ok | 403 | 400 BadRequestException | ok |
| `rest.patch-field-among-allowed` | ok | ok | 403 | 403 | ok |
| `rest.patch-field-only` | ok | ok | 403 | 403 | ok |
| `rest.post-with-field` | ok | ok | 403 | 403 | ok |
| `write.create-with-field-select` | ok | ok | DENIED | DENIED | ok |
| `write.create-with-field` | ok | ok | DENIED | DENIED | ok |
| `write.create-without-field-select` | ok | ok | DENIED | DENIED | ok |
| `write.update-allowed-select-field` | ok | ok | DENIED | DENIED | ok |
| `write.update-field-among-allowed` | ok | ok | DENIED | DENIED | ok |
| `write.update-field-only` | ok | ok | DENIED | DENIED | ok |
| `write.updatemany-field` | ok | ok | DENIED | DENIED | ok |
| `write.upsert-field` | ok | ok | DENIED | DENIED | ok |

**person.jobTitle**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `invalid.update-field-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `invalid.update-field-bad-type` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `invalid.update-field-unknown-among` | ARGS | ARGS | ARGS | ARGS | ARGS |
| `read.aggregate` | ok | ok | ok | ok | ok |
| `read.filter` | ok | ok | ok | ok | ok |
| `read.findmany-select` | ok | ok | ok | ok | ok |
| `read.groupby` | ok | ok | ok | ok | ok |
| `read.order` | ok | ok | ok | ok | ok |
| `read.via-relation` | ok | ok | ok | ok | ok |
| `rest.one-all-fields` | ok | ok | ok | ok | ok |
| `rest.patch-field-among-allowed` | ok | ok | 403 | 403 | ok |
| `rest.patch-field-only` | ok | ok | 403 | 403 | ok |
| `rest.post-with-field` | ok | ok | 403 | 403 | ok |
| `write.create-with-field` | ok | ok | DENIED | DENIED | ok |
| `write.create-without-field-select` | ok | ok | DENIED | ok | ok |
| `write.update-allowed-select-field` | ok | ok | DENIED | ok | ok |
| `write.update-field-among-allowed` | ok | ok | DENIED | DENIED | ok |
| `write.update-field-only` | ok | ok | DENIED | DENIED | ok |
| `write.updatemany-field` | ok | ok | DENIED | DENIED | ok |
| `write.upsert-field` | ok | ok | DENIED | DENIED | ok |

#### Across relations, and search

**noteTarget-rocket**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.filter` | ok {noteTargets:{total:1, nodes:1}} | ok {noteTargets:{total:2, nodes:2}} | ok {noteTargets:{total:3, nodes:3}} | ok {noteTargets:{total:0, nodes:0}} | ok {noteTargets:{total:5, nodes:5}} |
| `read.fk-column` | ok {noteTargets:{total:-, nodes:3}} | ok {noteTargets:{total:-, nodes:3}} | ok {noteTargets:{total:-, nodes:3}} | ok {noteTargets:{total:-, nodes:3}} | ok {noteTargets:{total:-, nodes:3}} |
| `read.nested` | ok {note:{id:"ddf23ba3-f8e2-4dd7-b72..", title:"WP067A note-rel | ok {note:{id:"ddf23ba3-f8e2-4dd7-b72..", title:"WP067A note-rel | ok {note:{id:"ddf23ba3-f8e2-4dd7-b72..", title:"WP067A note-rel | DENIED | ok {note:{id:"ddf23ba3-f8e2-4dd7-b72..", title:"WP067A note-rel |
| `read.to-one` | ok {noteTargets:{total:3, nodes:3}} | ok {noteTargets:{total:3, nodes:3}} | ok {noteTargets:{total:3, nodes:3}} | DENIED | ok {noteTargets:{total:3, nodes:3}} |
| `rest.depth1` | ok | ok | ok | ok | ok |
| `write.create-pointing-at-allowed` | ok | ok | ok | ok | ok |
| `write.create-pointing-at-forbidden` | ok | ok | ok | ok | ok |

**pet-rocket**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.control` | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel"}} | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel"}} | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel"}} | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel"}} | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel"}} |
| `read.filter-fk` | ok {pets:{total:1, nodes:1}} | ok {pets:{total:1, nodes:1}} | ok {pets:{total:1, nodes:1}} | ok {pets:{total:1, nodes:1}} | ok {pets:{total:1, nodes:1}} |
| `read.filter-to-one` | ok {pets:{total:1, nodes:1}} | ok {pets:{total:1, nodes:1}} | ok {pets:{total:1, nodes:1}} | ok {pets:{total:0, nodes:0}} | ok {pets:{total:1, nodes:1}} |
| `read.fk-column` | ok {pet:{id:"74b348e9-2246-43cf-8c7..", polymorphicOwnerRocketI | ok {pet:{id:"74b348e9-2246-43cf-8c7..", polymorphicOwnerRocketI | ok {pet:{id:"74b348e9-2246-43cf-8c7..", polymorphicOwnerRocketI | ok {pet:{id:"74b348e9-2246-43cf-8c7..", polymorphicOwnerRocketI | ok {pet:{id:"74b348e9-2246-43cf-8c7..", polymorphicOwnerRocketI |
| `read.to-many` | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  | DENIED | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  |
| `read.to-one` | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  | DENIED | ok {pet:{id:"74b348e9-2246-43cf-8c7..", name:"WP067A pet-rel",  |
| `rest.depth1-pet` | ok | ok | ok | ok | ok |
| `write.update-fk` | ok | ok | DENIED | DENIED | ok |

**search**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `all-objects` | ok | ok | ok | DENIED (data null) | ok |
| `rocket-named` | ok | ok | ok | DENIED (data null) | ok |

**workspaceMember-agentChatThread**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.to-many` | ok {workspaceMembers:{total:-, nodes:1}} | ok {workspaceMembers:{total:-, nodes:1}} | ok {workspaceMembers:{total:-, nodes:1}} | ok {workspaceMembers:{total:-, nodes:1}} | ok {workspaceMembers:{total:-, nodes:1}} |
| `read.to-one` | ok {agentChatThreadTargets:{total:0, nodes:0}} | ok {agentChatThreadTargets:{total:0, nodes:0}} | ok {agentChatThreadTargets:{total:0, nodes:0}} | ok {agentChatThreadTargets:{total:0, nodes:0}} | ok {agentChatThreadTargets:{total:0, nodes:0}} |

#### System objects

**agentChatThreadParticipant**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `fixture` | DENIED | - | - | - | - |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `read.findmany` | ok | ok | ok | ok | ok |
| `read.findone` | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND |
| `read.total` | ok | ok | ok | ok | ok |
| `rest.delete-soft` | 403 | 403 | 403 | 403 | 403 |
| `rest.list` | ok | ok | ok | ok | ok |
| `rest.one` | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `rest.patch` | 403 | 403 | 403 | 403 | 403 |
| `rest.post` | 403 | 403 | 403 | 403 | 400 BadRequestException |
| `write.create` | DENIED | DENIED | DENIED | DENIED | INVALID_SHARE_WITH BAD_USER_INPUT |
| `write.delete` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.destroy` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.restore` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.update` | DENIED | DENIED | DENIED | DENIED | DENIED |

**agentTurn**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `fixture` | DENIED | - | - | - | - |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `read.findmany` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `read.findone` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `read.total` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `rest.delete-soft` | 403 | 403 | 403 | 403 | 403 |
| `rest.list` | 403 | 403 | 403 | 403 | 403 |
| `rest.one` | 403 | 403 | 403 | 403 | 403 |
| `rest.patch` | 403 | 403 | 403 | 403 | 403 |
| `rest.post` | 403 | 403 | 403 | 403 | 403 |
| `write.create` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.delete` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.destroy` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.restore` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.update` | DENIED | DENIED | DENIED | DENIED | DENIED |

**calendarChannelEventAssociation = messageChannelMessageAssociation**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `fixture` | DENIED | - | - | - | - |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `read.findmany` | ok | ok | ok | ok | ok |
| `read.findone` | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND |
| `read.total` | ok | ok | ok | ok | ok |
| `rest.delete-soft` | 403 | 403 | 403 | 403 | 403 |
| `rest.list` | ok | ok | ok | ok | ok |
| `rest.one` | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `rest.patch` | 403 | 403 | 403 | 403 | 403 |
| `rest.post` | 403 | 403 | 403 | 403 | 403 |
| `write.create` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.delete` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.destroy` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.restore` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.update` | DENIED | DENIED | DENIED | DENIED | DENIED |

**noteTarget**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `fixture` | ok | - | - | - | - |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `read.findmany` | ok | ok | ok | ok | ok |
| `read.findone` | ok | ok | ok | ok | ok |
| `read.total` | ok | ok | ok | ok | ok |
| `rest.delete-soft` | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `rest.list` | ok | ok | ok | ok | ok |
| `rest.one` | ok | ok | ok | ok | ok |
| `rest.patch` | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `rest.post` | ok | ok | ok | ok | ok |
| `write.create` | ok | ok | ok | ok | ok |
| `write.delete` | ok | ok | ok | ok | ok |
| `write.destroy` | ok | ok | ok | ok | ok |
| `write.restore` | ok | ok | ok | ok | ok |
| `write.update` | ok | ok | ok | ok | ok |

**workflowRun**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `fixture` | NOTALLOWED | - | - | - | - |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `read.findmany` | ok | DENIED | DENIED | ok | ok |
| `read.findone` | NOTFOUND | DENIED | DENIED | NOTFOUND | NOTFOUND |
| `read.total` | ok | DENIED | DENIED | ok | ok |
| `rest.delete-soft` | 400 | 400 | 400 | 400 | 400 |
| `rest.list` | ok | 403 | 403 | ok | ok |
| `rest.one` | 404 NotFoundException | 403 | 403 | 404 NotFoundException | 404 NotFoundException |
| `rest.patch` | 400 | 400 | 400 | 400 | 400 |
| `rest.post` | 400 | 400 | 400 | 400 | 400 |
| `write.create` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |
| `write.delete` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |
| `write.destroy` | NOTFOUND | DENIED | DENIED | NOTFOUND | NOTFOUND |
| `write.restore` | NOTFOUND | DENIED | DENIED | NOTFOUND | NOTFOUND |
| `write.update` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |

**workflowVersion**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `fixture` | NOTALLOWED | - | - | - | - |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `read.findmany` | ok | DENIED | DENIED | ok | ok |
| `read.findone` | NOTFOUND | DENIED | DENIED | NOTFOUND | NOTFOUND |
| `read.total` | ok | DENIED | DENIED | ok | ok |
| `rest.delete-soft` | 400 | 400 | 400 | 400 | 400 |
| `rest.list` | ok | 403 | 403 | ok | ok |
| `rest.one` | 404 NotFoundException | 403 | 403 | 404 NotFoundException | 404 NotFoundException |
| `rest.patch` | 400 | 400 | 400 | 400 | 400 |
| `rest.post` | 400 | 400 | 400 | 400 | 400 |
| `write.create` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |
| `write.delete` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |
| `write.destroy` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |
| `write.restore` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |
| `write.update` | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED | NOTALLOWED |

**workspaceMember**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `fixture` | DENIED | - | - | - | - |
| `invalid.update-bad-id` | QINPUT | QINPUT | QINPUT | QINPUT | QINPUT |
| `read.findmany` | ok | ok | ok | ok | ok |
| `read.findone` | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND |
| `read.total` | ok | ok | ok | ok | ok |
| `rest.delete-soft` | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException | 400 BadRequestException |
| `rest.list` | ok | ok | ok | ok | ok |
| `rest.one` | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `rest.patch` | 404 NotFoundException | 403 | 403 | 404 NotFoundException | 404 NotFoundException |
| `rest.post` | 403 | 403 | 403 | 403 | 403 |
| `write.create` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.delete` | BADREQ | BADREQ | BADREQ | BADREQ | BADREQ |
| `write.destroy` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.restore` | DENIED | DENIED | DENIED | DENIED | DENIED |
| `write.update` | NOTFOUND | DENIED | DENIED | NOTFOUND | NOTFOUND |


### 1.1 What the tables show, in words (each with its recordings)

**The refusal's whole form.** A GraphQL refusal is **HTTP 200**; `errors` holds **one** entry `{ "message", "extensions": { "userFriendlyMessage", "subCode", "code" } }`

> **Correction 2026-11-22 (WP-067, recordings `A-fields/F.company.linkedinLink.read.filter.demo`, `read.order.demo`, `read.filter-via-relation.demo`):** the field is named in the refusal only when the field is *selected, aggregated, grouped, or written*. A refusal for **filtering or ordering** by an unreadable field is the plain object message with no field named (`Entity performing the request does not have permission`); and a field both written and selected in the answer is named as a *read* (`F.company.linkedinLink.write.create-with-field-select.demo`). The sentence above that the field rule is "the same" with the field appended is true only for those uses.
(no `path`, no `locations`); `data` is an object with the operation's root field `null` (`{"rockets":null}`, `{"updateRocket":null}`), except `search`, whose answer is
`{"errors":[..],"data":null}` (key order: `errors` first). Object rule: message "Entity performing the request does not have permission", `subCode` `PERMISSION_DENIED`,
`code` `FORBIDDEN`, user-facing "User does not have permission." (`A-records/A.rocket.read.findmany.demo`, `...write.update.demo`, `...read.search.demo`,
`A.note.write.update.guest`). Field rule: the same entry with the message extended to `Entity performing the request does not have permission: no permission to read field
"linkedinLink" on "company"` (or `write field "jobTitle" on "person"`) (`A-fields/F.company.linkedinLink.read.findmany-select.demo`,
`F.person.jobTitle.write.update-field-only.demo`). A REST refusal is **HTTP 403** `{"statusCode":403,"error":"Error","messages":["Entity performing the request does not have
permission"],"code":"PERMISSION_DENIED"}`; the field message is appended in the same way (`F.person.jobTitle.rest.patch-field-only.demo`). The whole request is refused: no
partial `data`, no partial write (`write.update-field-among-allowed`: the allowed field was not written either, see 1.3).

**Refusals follow the operation, not the object's name.** Guest on every ordinary object and the demo user on `pet`: every read kind is answered (find-many, find-one, total,
aggregate, group-by, search, the trash list, REST list, one and group-by); every write kind is refused, GraphQL and REST: create (one, many, batch), update (one, many), upsert,
soft-delete (one, many), restore (one, many), destroy (one, many), merge. **The two dry reads are answered**: `mergeX(dryRun: true)` (GraphQL and REST) and `POST /rest/<o>/duplicates`
(`A.pet.write.mergedry.guest`, `A.pet.rest.mergedry.demo`, `A.pet.rest.duplicates.demo`). The demo user on `rocket` ("nothing"): **every** operation is refused, including the dry
merge, the duplicates read and the search that names it; `search` with no object list is refused whole for the demo user because `rocket` is in scope (`A-relations/X.search.all-objects.demo`,
`X.search.rocket-named.demo`: `data: null`), while `search` that names an allowed object is answered (`A.note.read.search.demo`).

**Validation comes before permission; permission comes before existence.** For every caller, including those refused: an id that is not a UUID (`QINPUT`), a field the object does
not have (`ARGS`), a value of the wrong type (`ARGS`) are `BAD_USER_INPUT`, the same answer as Admin gets (`A.<o>.invalid.update-bad-id|update-unknown-field|update-bad-type|create-unknown-field|delete-bad-id|destroy-bad-id`, all five callers equal; REST: `400 BadRequestException`).
A valid UUID that no row has: Admin, Member, the key and the demo user (where allowed) get `NOT_FOUND`; Guest, and the demo user on `pet` and `rocket`, get `DENIED`
(`A.pet.invalid.update-missing.demo`, `A.note.invalid.update-missing.guest`; REST `404` against `403`). The field rule too: `invalid.update-field-bad-id`, `-unknown-among`, `-bad-type` answer `QINPUT`/`ARGS` for the demo user
though the same request with valid arguments is `DENIED` (`A-fields/F.*.invalid.*.demo`).

**What a refused write leaves behind: nothing.** For each of the 312 refused writes, Admin read the target back (`<case>.after`; `readbacks.json`, from `--part readbacks`): 312 of 312 show the
fixture rows present, not soft-deleted, unchanged; 60 of them (an invalid-argument refusal after the same caller's own earlier valid update) show only that caller's earlier update; a refused create left no
row with its label. Merges that were refused kept both rows.

### 1.2 What is silently shaped (an answer that is not an error and is not the whole truth)

1. **REST read without a `fields` parameter drops an unreadable field.** `GET /rest/companies?limit=1` and `GET /rest/companies/<id>` answer 200 with 18 keys for the demo user and 19 for Admin: the key
   `linkedinLink` is **absent**, not `null` (`A-fields/F.company.linkedinLink.rest.list-all-fields.demo|admin`, `rest.one-all-fields`). Naming it in `fields=` is `400 BadRequestException`
   "'fields' parameter invalid. Unknown or unreadable fields on 'company': linkedinLink" (`rest.fields-select.demo`). Through `depth=1` a related company inside a person is shaped the same
   (`rest.depth1-via-relation.demo`: no `linkedinLink` in `company`).
2. **REST with `depth=1` drops a relation to a forbidden object, keeping the foreign-key column.** The demo user's `GET /rest/pets/<id>?depth=1` has `polymorphicOwnerRocketId` but neither `polymorphicOwnerRocket` nor
   `polymorphicHelperRockets`; the noteTargets of a note have `targetRocketId` and no `targetRocket` key while `targetPerson` and `targetPet` are inlined (`A-relations/X.pet-rocket.rest.depth1-pet.demo`,
   `X.noteTarget-rocket.rest.depth1.demo`; Admin gets all of them).
3. **A filter that reaches a forbidden object only through a relation matches nothing, without an error.** `pets(filter: {polymorphicOwnerRocket: {name: {eq: ...}}})` answers `totalCount` 1 for Admin, Member, Guest and the key and
   **0** for the demo user; `noteTargets(filter: {targetRocket: {name: ...}})` answers 0 for the demo user while the key sees 5 (rows the demo user itself made are among them)
   (`X.pet-rocket.read.filter-to-one`, `X.noteTarget-rocket.read.filter`). The same filter on the **foreign-key column** (`polymorphicOwnerRocketId: {eq: ...}`) is answered for everyone (`read.filter-fk`),
   and the column is selectable (`read.fk-column`): the id of a forbidden record is readable.
4. **A write that points at a forbidden object is accepted.** The demo user created a `noteTarget` whose `targetRocketId` is a `rocket` it cannot read (`X.noteTarget-rocket.write.create-pointing-at-forbidden.demo`:
   `ok`): the object written to is open, the object pointed at is not consulted. (It cannot update a pet's `polymorphicOwnerRocketId`, but that is the object rule of `pet`: `X.pet-rocket.write.update-fk.demo`.)
5. **Everything else is all-or-nothing.** Selecting a relation to a forbidden object, to-one or to-many, from an allowed object (`X.pet-rocket.read.to-one|to-many`, `X.noteTarget-rocket.read.to-one|nested`) is `DENIED` with the root null:
   the allowed fields of the same selection are not returned either. No count changes for an object-level refusal: a count is refused, not shrunk (the totals of a refused object are never answered).

### 1.3 The restricted fields

`company.linkedinLink` (the demo user: cannot read nor update) and `person.jobTitle` (cannot update; can read), tables above. Read side: **any** use of an unreadable field is refused with the field named - selecting it
(find-many, find-one, through a to-one or a to-many relation), filtering, ordering, aggregating (`countNotEmptyLinkedinLink`), grouping, filtering a related object by it (`people(filter: {company: {linkedinLink: ..}})`), selecting it in the answer of
a mutation (`create-with-field-select`, `create-without-field-select`, `update-allowed-select-field`: a write that does not touch the field but selects it in its answer is `DENIED`); the same request without it is answered (`read.findmany-control`,
`read.via-relation-control`). REST: `fields=` 400, `filter`, `order_by`, `group_by` 403, a plain read omits the field (1.2). Write side, the field `jobTitle` (and `linkedinLink`): **any write that names it is refused whole** - create, create with `upsert`,
update, update-many, REST POST, batch and PATCH, alone or among allowed fields; a create that does not name it is answered and the answer carries the field's default (`write.create-without-field-select.demo`: `jobTitle: ""`); an update of other
fields is answered (`write.update-allowed-select-field.demo`). `person.jobTitle` is **readable** for the demo user in every use (`read.*` all `ok`).
Guest cells in these tables are the object rule (read-only), not the field rule.

### 1.4 The system objects (one per class)

> **Correction 2026-11-22 (WP-067 Part A, `A-system/S.calendarChannelEventAssociation.write.update.admin` and the 24 other system objects recorded since):** the refusal of a write to a read-only system object is not the plain object message but `... does not have permission: records of "<object>" are not writable through the API` (the same form as the denied class, writes), and an `upsert` of a denied or read-only object is refused as *not readable*; the plain "DENIED" of the tables below is the class, not the message. The merge of any system object, dry or not, is `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` "Merge is not available on system object '<o>'." to every caller (`A-system/S.<o>.write.merge.<c>`, `write.mergedry.<c>`), before permission. The full table is in `docs/notes/permissions-enforced.md` and `compat/permission-intrinsics.json`.

Tables above. **denied** (`agentTurn`): every read and every write is refused for every caller, **Admin and the key included**, with the object-named message `records of "agentTurn" are not readable through the API` / `are not writable through the API`
(`A-system/S.agentTurn.read.findmany.admin`... all five; REST 403). **read-only** (`agentChatThreadParticipant`, `calendarChannelEventAssociation`, `messageChannelMessageAssociation`): reads answered for everyone, every write `DENIED` for everyone
including Admin; the key differs only in two cells (`S.agentChatThreadParticipant.write.create.key`: `BAD_USER_INPUT` / `INVALID_SHARE_WITH`, "Creating a record of a private object requires the shareWith argument", and the REST POST `400`) - Admin and the key are otherwise equal in **423 of 425** compared cells of part A.
**open** (`noteTarget`): every operation answered for every caller, Guest included (create, update, soft-delete, restore, destroy; `rest.patch` and `rest.delete-soft` answer 404 only because the caller's own `write.destroy` had just removed the fixture).
**gated, workflow objects** (`workflowRun`, `workflowVersion`; flag `WORKFLOWS`): reads answered to Admin, the demo user and the key, `DENIED` to Member and Guest (REST 403); **writes are refused to everybody with a different answer**, `FORBIDDEN` / `FORBIDDEN` "Method not allowed." (`NOTALLOWED`) for create, update, soft-delete (and for `workflowVersion` also restore and destroy), whoever asks, flag or not; `workflowRun` destroy and restore reach `NOT_FOUND` for the flag holders and are `DENIED` for Member and Guest (and a destroy of real runs by Admin worked: section 8).
**gated, `workspaceMember`** (`WORKSPACE_MEMBERS` for writes): reads answered for everyone; `update` reaches `NOT_FOUND` for Admin, the demo user and the key (flag held) and is `DENIED` for Member and Guest (flag absent), REST PATCH likewise (404 against 403); `create`, `destroy` and `restore` are `DENIED` for **everyone, Admin included**; soft-delete is `BAD_USER_INPUT` / `BAD_REQUEST` "Please use /deleteUserFromWorkspace to remove a workspace member." for everyone.


## 2. Part B: the viewer-scoped objects (`agentChatThread`, `agentChatThreadParticipant`)

184 cases under `B-viewer-scoped/` (the tool's `viewer` part: 162; `viewerdm`: 22); the generated tables of this part are at the end of this section. The aim: **which rows does a caller see**.

**How the threads were made.** Admin, Member and the demo user each made one thread with `createChatThread` (no channel; Guest's call is `DENIED`: `B.thread.create.createChatThread.guest`), Member made one in the workspace's channel
(`createChatThread(channelId: <General>)`) and one **direct message** to Admin's member (`openDirectMessage`); then every caller asked for all of them, by id and in lists. Each caller's thread was destroyed by its maker
(the only caller that can: below). The seeded threads (17 in all) were read as every caller, with the fields that could decide visibility (`B.thread.read.rich.<caller>`: `conversationType`, `channelId`, the two direct-message members,
`writerWorkspaceMemberIds`, `workspaceMemberId` = the creator, `assigneeId`).

### 2.1 What came back

**The seeded threads, as each caller sees them** (creator, assignee and writers are members: Admin `..7a2711`, Member `..a85d61`, Guest `..cce07f`, the demo user `..a972a7`):

| thread | title | type | channel | creator | assignee | writers | seen by |
|---|---|---|---|---|---|---|---|
| `..000011` | Explore your workspace | STANDARD | none | demo user | - | demo user | admin, member, demo, key |
| `..000013` | Prepare a company import | STANDARD | none | demo user | - | demo user | admin, member, demo, key |
| `..000014` | Plan customer follow-ups | STANDARD | none | demo user | - | demo user | admin, member, demo, key |
| `..000015` | Plan the Q3 customer webinar | STANDARD | none | demo user | - | demo user | demo |
| `..000016` | Follow up with Airbnb after the de | STANDARD | none | demo user | - | Member | member, demo |
| `..000017` | Send the renewal quote to Stripe | STANDARD | none | demo user | - | demo user | guest, demo |
| `..000018` | Assign the Linear onboarding | STANDARD | none | demo user | - | demo user | guest, demo |
| `..000019` | Welcome this week’s new customers | STANDARD | none | demo user | - | demo user | demo |
| `..00001a` | Open the Airbnb expansion deal | STANDARD | none | demo user | - | demo user | demo |
| `..00001b` | Log the Figma kickoff call | STANDARD | none | demo user | - | demo user | demo |
| `..00001c` | Close the iPad deployment deal | STANDARD | none | demo user | - | demo user | guest, demo |
| `..00001d` | Add Google’s new IT director | STANDARD | none | demo user | - | demo user | demo |
| `..00001e` | Clean up stale deals | STANDARD | none | demo user | - | demo user | demo |
| `..00001f` | Weekend support coverage | STANDARD | General | Guest | Guest | Guest | admin, member, guest, demo, key |
| `..000020` | This week's new deals | STANDARD | General | demo user | - | demo user | admin, member, demo, key |
| `..000023` | October newsletter | STANDARD | General | Member | Member | Member | admin, member, demo, key |
| `..ee4b11` | Qualify the lead | STANDARD | none | demo user | - | - | demo |

Totals before this package touched the reference: Admin 6, Member 7, Guest 4, demo user 17, key 6; participant rows: Admin 0, Member 1, Guest 1, demo user 15, key 0. The union of what the five see is 17 seeded
threads; a total is always the length of the list the same caller gets (`B.thread.read.total.<c>` = `B.thread.read.findmany.<c>` length; REST list the same: `B.thread.rest.list.<c>`).

**The threads this package made, as every caller asks for them** (`findone` by id / update of the title / REST one / `recordPermissions` as `canRead canUpdate canDelete canSoftDelete`):

| thread made by this package | find-one | title update | REST one | recordPermissions (canRead canUpdate canDelete canSoftDelete) |
|---|---|---|---|---|
| private-of-admin | admin: sees; member: not found; guest: not found; demo: not found; key: not found | admin: ok; member: not found; guest: not found; demo: not found; key: not found | admin: 200; member: 404; guest: 404; demo: 404; key: 404 | admin: 1111; member: 0000; guest: 0000; demo: 0000 |
| private-of-member | admin: not found; member: sees; guest: not found; demo: not found; key: not found | admin: not found; member: ok; guest: not found; demo: not found; key: not found | admin: 404; member: 200; guest: 404; demo: 404; key: 404 | admin: 0000; member: 1111; guest: 0000; demo: 0000 |
| private-of-demo | admin: not found; member: not found; guest: not found; demo: sees; key: not found | admin: not found; member: not found; guest: not found; demo: ok; key: not found | admin: 404; member: 404; guest: 404; demo: 200; key: 404 | admin: 0000; member: 0000; guest: 0000; demo: 1111 |
| channel-of-member | admin: sees; member: sees; guest: not found; demo: sees; key: sees | admin: ok; member: ok; guest: not found; demo: ok; key: ok | admin: 200; member: 200; guest: 404; demo: 200; key: 200 | admin: 1100; member: 1111; guest: 0000; demo: 1100 |
| dm-member-admin | admin: sees; member: sees; guest: not found; demo: not found; key: not found | admin: ok; member: ok; guest: not found; demo: not found; key: not found | admin: 200; member: 200; guest: 404; demo: 404; key: 404 | admin: 1100; member: 1100; guest: 0000; demo: 0000 |

**Participant rows** are scoped the same way: a caller sees the participant rows of threads it sees **and** of its own membership - the demo user 15 (then 16 with its new thread), Guest 1, Member 1 (then 2), Admin 0 (then 1); the key 0;
the participant rows of a thread another caller made are never visible (`B.thread-<label>.read.participants.<c>`: total 0).

**`recordPermissions`** (a `/metadata` query, session only: the key gets `FORBIDDEN` "This endpoint is not available to this caller", `B.thread.recordPermissions.key`): for a thread the caller does not see: `0000`; for one it made: `1111`;
for a visible thread made by someone else: `1100` (Admin, Member and the demo user, on the channel thread and on the direct message), Guest `1000` (on the seeded threads it sees). The answer agrees with every read and write
recorded here (a write by someone who sees but did not make a thread: the title update is accepted, destroy and soft delete are `RECORD_NOT_FOUND`).

### 2.2 The rule as far as the evidence goes

1. **A thread made with no channel is private to its maker**: only the maker finds it by id, lists it, counts it, updates its title (`1111`); every other caller - the key included - gets `RECORD_NOT_FOUND` on find-one,
   update and destroy, REST 404, an empty participant list, `0000` (`B.thread-private-of-admin|member|demo.*`).
2. **A thread in the workspace channel is visible to Admin, Member, the demo user and the key, not to Guest**; every caller that sees it may update its title (`1100`), only its maker has `1111`
   (`B.thread-channel-of-member.*`). Guest cannot read the channel itself (`agentChatChannels` is `DENIED` to Guest, `B.channel.read.list.guest`) and does not see the thread; the three seeded threads in the channel are seen by the same four.
   A thread that Guest created itself in the channel (seeded `..00001f`: creator, assignee and writer Guest) **is** seen by Guest and by all the others.
3. **A direct message is visible to its two members only** (here Admin and Member): find-one, list, title update, REST one; invisible to Guest, the demo user and the key (`B.thread-dm-member-admin.*`). Neither member can delete it
   (destroy, soft delete, REST delete: `RECORD_NOT_FOUND`; `canDelete` false): **only a thread's creator can delete it, and a direct message has no creator** (`workspaceMemberId` null). Setting `workspaceMemberId` is refused
   (`no permission to write field "workspaceMember"`): the field list of `agentChatThread` allows only `title` to be written, as `crm-perm` tells.
4. Counts and lists agree for every caller, and the REST list equals the GraphQL list.

### 2.3 What the evidence leaves open

- **The seeded private-looking threads.** `..000011`, `..000013`, `..000014` (no channel, created and written by the demo user, one participant row: the demo user) are seen by Admin, Member and the key, but `..000015`, `..000019`...
  `..00001e` (the same in every field this tool could read) are seen by the demo user only; `..000016` is seen by Member (it is the only one whose writers list names Member), `..000017`, `..000018`, `..00001c` by Guest, whose name
  appears in none of the fields read. Neither the channel, the participant rows, the creator, the assignee, the direct-message members, the writers nor the conversation type separates these cases. What decides them is in rows the API does
  not serve to these callers (messages, mentions: `agentMessage` is denied to everybody) or in a rule not visible here; **the visibility of a thread with no channel that someone else made is not derived**, and WP-067 must not invent it. The
  threads this package made show only the maker's rule (1).
- **Assignment.** `assignAgentChatThread` of a private thread to Admin's or Guest's member was refused with `BAD_USER_INPUT` / `CHAT_THREAD_ASSIGNEE_CANNOT_REPLY` ("The assignee cannot reply in the chat") (`B.assign.write.assign-admin.member`,
  `...assign-guest.member`): whether an assignment by itself makes a thread visible was therefore **not observed**. (The seeded channel threads with an assignee are the creator's own.)
- **`groupBy`** of threads was asked with a day granularity and refused for a missing time zone (`B.thread.read.groupby.<c>`: `MISSING_TIMEZONE_FOR_DATE_GROUP_BY`); it was not asked again: not observed.
- **A thread in a channel made by Guest**: Guest cannot make one (`createChatThread` `DENIED`), so only the seeded `..00001f` shows that case.
- **A seeded direct message** does not exist in this workspace, so the direct-message rule rests on the one made here, between two members.

#### Tables: the generated rows of part B

**assign**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.findone-after-assign` | NOTFOUND | - | NOTFOUND | NOTFOUND | NOTFOUND |
| `read.total-after-assign` | ok {agentChatThreads:{totalCount:9}} | - | - | - | - |
| `write.assign-admin` | - | CHAT_THREAD_ASSIGNEE_CANNOT_REPLY BAD_USER_INPUT (data null) | - | - | - |
| `write.assign-guest` | - | CHAT_THREAD_ASSIGNEE_CANNOT_REPLY BAD_USER_INPUT (data null) | - | - | - |

**channel**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.list` | ok {agentChatChannels:[1]} | ok {agentChatChannels:[1]} | DENIED (data null) | ok {agentChatChannels:[1]} | - |

**participant**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.findmany` | ok {agentChatThreadParticipants:{total:1, nodes:1}} | ok {agentChatThreadParticipants:{total:3, nodes:3}} | ok {agentChatThreadParticipants:{total:1, nodes:1}} | ok {agentChatThreadParticipants:{total:16, nodes:16}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} |
| `read.total` | ok {agentChatThreadParticipants:{totalCount:1}} | ok {agentChatThreadParticipants:{totalCount:3}} | ok {agentChatThreadParticipants:{totalCount:1}} | ok {agentChatThreadParticipants:{totalCount:16}} | ok {agentChatThreadParticipants:{totalCount:0}} |
| `rest.list` | ok {agentChatThreadParticipants:[1]} | ok {agentChatThreadParticipants:[3]} | ok {agentChatThreadParticipants:[1]} | ok {agentChatThreadParticipants:[16]} | ok {agentChatThreadParticipants:[]} |

**thread-channel-of-member**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.findone` | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", w | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", w | NOTFOUND | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", w | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", w |
| `read.participants` | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:1, nodes:1}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} |
| `rest.one` | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", c | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", c | 404 NotFoundException | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", c | ok {agentChatThread:{id:"a86c92b2-3d94-4b8a-aa1..", title:"", c |
| `write.update-title` | ok | ok | NOTFOUND | ok | ok |

**thread-dm-member-admin**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.findone` | ok {agentChatThread:{id:"3ee7f1ae-91ad-492c-baa..", title:"", w | ok {agentChatThread:{id:"3ee7f1ae-91ad-492c-baa..", title:"", w | NOTFOUND | NOTFOUND | NOTFOUND |
| `read.participants` | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} |
| `rest.delete-hard` | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `rest.one` | ok {agentChatThread:{id:"3ee7f1ae-91ad-492c-baa..", title:"", c | ok {agentChatThread:{id:"3ee7f1ae-91ad-492c-baa..", title:"", c | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `write.delete` | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND |
| `write.destroy` | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND |
| `write.destroymany` | ok | ok | ok | ok | ok |
| `write.update-owner` | DENIED | DENIED | - | - | - |
| `write.update-title` | ok | ok | NOTFOUND | NOTFOUND | NOTFOUND |

**thread-private-of-admin**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.findone` | ok {agentChatThread:{id:"786ec7ab-ab2d-4b89-9ef..", title:"", w | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND |
| `read.participants` | ok {agentChatThreadParticipants:{total:1, nodes:1}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} |
| `rest.one` | ok {agentChatThread:{id:"786ec7ab-ab2d-4b89-9ef..", title:"", c | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `write.update-title` | ok | NOTFOUND | NOTFOUND | NOTFOUND | NOTFOUND |

**thread-private-of-demo**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.findone` | NOTFOUND | NOTFOUND | NOTFOUND | ok {agentChatThread:{id:"b3686844-090c-4359-b61..", title:"", w | NOTFOUND |
| `read.participants` | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:1, nodes:1}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} |
| `rest.one` | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException | ok {agentChatThread:{id:"b3686844-090c-4359-b61..", title:"", c | 404 NotFoundException |
| `write.update-title` | NOTFOUND | NOTFOUND | NOTFOUND | ok | NOTFOUND |

**thread-private-of-member**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `read.findone` | NOTFOUND | ok {agentChatThread:{id:"8387a3ef-118b-42ef-96d..", title:"", w | NOTFOUND | NOTFOUND | NOTFOUND |
| `read.participants` | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:1, nodes:1}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} | ok {agentChatThreadParticipants:{total:0, nodes:0}} |
| `rest.one` | 404 NotFoundException | ok {agentChatThread:{id:"8387a3ef-118b-42ef-96d..", title:"", c | 404 NotFoundException | 404 NotFoundException | 404 NotFoundException |
| `write.update-title` | NOTFOUND | ok | NOTFOUND | NOTFOUND | NOTFOUND |

**thread**

| operation | admin | member | guest | demo | key |
|---|---|---|---|---|---|
| `create.createChatThread-in-channel` | - | ok | - | - | - |
| `create.createChatThread` | ok | ok | DENIED (data null) | ok | - |
| `create.openDirectMessage` | - | ok | - | - | - |
| `read.findmany` | ok {agentChatThreads:{total:9, nodes:9}} | ok {agentChatThreads:{total:10, nodes:10}} | ok {agentChatThreads:{total:4, nodes:4}} | ok {agentChatThreads:{total:19, nodes:19}} | ok {agentChatThreads:{total:7, nodes:7}} |
| `read.groupby` | MISSING_TIMEZONE_FOR_DATE_GROUP_BY BAD_USER_INPUT | MISSING_TIMEZONE_FOR_DATE_GROUP_BY BAD_USER_INPUT | MISSING_TIMEZONE_FOR_DATE_GROUP_BY BAD_USER_INPUT | MISSING_TIMEZONE_FOR_DATE_GROUP_BY BAD_USER_INPUT | MISSING_TIMEZONE_FOR_DATE_GROUP_BY BAD_USER_INPUT |
| `read.rich` | ok {agentChatThreads:{total:9, nodes:9}} | ok {agentChatThreads:{total:10, nodes:10}} | ok {agentChatThreads:{total:4, nodes:4}} | ok {agentChatThreads:{total:19, nodes:19}} | ok {agentChatThreads:{total:7, nodes:7}} |
| `read.total` | ok {agentChatThreads:{totalCount:9}} | ok {agentChatThreads:{totalCount:10}} | ok {agentChatThreads:{totalCount:4}} | ok {agentChatThreads:{totalCount:19}} | ok {agentChatThreads:{totalCount:7}} |
| `recordPermissions` | ok | ok | ok | ok | FORBIDDEN FORBIDDEN (data null) |
| `rest.list` | ok {agentChatThreads:[9]} | ok {agentChatThreads:[10]} | ok {agentChatThreads:[4]} | ok {agentChatThreads:[19]} | ok {agentChatThreads:[7]} |

## 3. Part C: stored values that claim what our engine does not serve

No request was sent for this part. Sources: the recorded workspace parts
(`contract/v2.59.3/non-record-state/currentWorkspace.part-*.session.json`: `featureFlags`, `billingEntitlements`, the AI settings) and the
frontend's source at `C:\Users\Dmytro\twenty-crm\packages\twenty-front\src` (read-only). Every file named below was checked first against
`eck/docs/enterprise-files.txt` and for an `@license Enterprise` header (the program that read them skipped 56 files on those two tests; none
of the files cited below is one of them). Paths are relative to `packages/twenty-front/src/`; `:n` is the line.

**What is stored (recorded, workspace of the reference).** Feature flags ON (9): `IS_CALENDAR_EVENT_SHARED_ACROSS_CHANNELS_ENABLED`,
`IS_AI_CHAT_INBOX_ENABLED`, `IS_MCP_SERVERS_ENABLED`, `IS_AGENT_CHAT_DIRECT_MESSAGE_IDENTITY_ENABLED`, `IS_GETTING_STARTED_ENABLED`,
`IS_MESSAGE_ATTACHMENT_ENABLED`, `IS_AI_DATA_POLICY_ENABLED`, `IS_RECORD_GROUP_TABS_ENABLED`, `IS_INTERNAL_IMPORT_COLUMN_ENABLED` (9 more are OFF,
the six permission ones among them). Entitlements: `CUSTOM_ROLES` true (`SSO`, `CUSTOM_DOMAIN`, `RLS`, `RECORD_SHARING`, `AUDIT_LOGS`, `USAGE_LIMIT`,
`VALIDATION_RULES` false). AI settings: `aiChatModelTier` and `aiAgentModelTier` `fast`, `aiModelIdByTier` `{}`, `aiEvaluationModelId` null,
`aiChatDirectMessageAssistantMode` `MENTION_ONLY`, `aiChatInboxAssistantMode` `AUTOMATIC`, `aiAdditionalInstructions` null, `aiChatAssistantProfile`
("Ada"), `aiDataPolicy` (no residency requirement). `workspaceDiscoverability` `PUBLIC`. `isInternalImportEnabled` **false** (so it claims nothing).

**What our engine serves, for the column "serves it?"**: records (read and write), the stored state reads (the roots of `non-record-state`),
sign-in and sign-out, the caller's start-up, the event-stream sinks. It serves **no** workspace mutation (`updateWorkspace`), no role mutation, no
MCP-server mutation, no chat (`agentChatThread`, `agentChatThreadParticipant`: refused by name since WP-052; `GetAgentChatChannels`,
`GetAgentChatChannelSummaries`, `GetAgentChatOpenThreadsSummary`, `createChatThread`, `sendChatMessage`: refused by name or not built), no mailbox
or calendar sync. Its client configuration says `aiModels: []`, `billing.isBillingEnabled: false`, `isMultiWorkspaceEnabled: false`.

| value | what the frontend does with it (file:line) | chooses between two implementations of something we serve, or only opens a door? | recommendation |
|---|---|---|---|
| `IS_AI_CHAT_INBOX_ENABLED` | Picks the drawer content, `NavigationDrawerInboxContent` or `LegacyAiChatNavigationDrawerContent` (`modules/navigation/components/NavigationDrawerTabbedContent.tsx:34`); the tab's label and icon, Inbox or AI (`modules/navigation/hooks/useNavigationDrawerTabs.ts:54`); turns on the inbox's channel, summary and open-thread reads (`modules/inbox/components/InboxChannelsEffect.tsx:33`, `modules/inbox/hooks/useInboxOpenThreadsSummary.ts:32`); redirects the legacy chat route to the inbox (`modules/legacy-ai-chat/hooks/useLegacyAiChatInboxRedirectPath.ts:14`). The tab itself is shown by the `AI` **permission flag**, not by this flag (`useNavigationDrawerTabs.ts:33`, `:64`). | **Two implementations of something we do not serve**: both the inbox and the legacy chat need the chat operations above, all refused. Neither works; with the flag off the page goes down the legacy path no recording covers. Door: the `AI` permission flag. | **Leave as stored.** Flipping it only moves from one refused implementation to another, unrecorded one. The lever that closes the door is the `AI` permission flag that `crm-perm` tells (open question for the supervisor: answer it off for every caller until chat is served). |
| `IS_AGENT_CHAT_DIRECT_MESSAGE_IDENTITY_ENABLED` | Inside the chat/inbox only: `modules/ai/hooks/useAiChat.ts:108`, `modules/inbox/components/NavigationDrawerInboxContent.tsx:54`, `modules/side-panel/pages/search-ai-chats/components/SidePanelAiChatPickerSearchResults.tsx:36`. | Reached only through the AI door above. | **Leave as stored** (dead while the AI door is shut). |
| `IS_MCP_SERVERS_ENABLED` | Gates the MCP settings route (`modules/app/components/SettingsRoutes.tsx:1201`, `requiredFeatureFlag`), skips the `mcpServers` query when off (`modules/mcp-servers/hooks/useFindManyMcpServers.ts:14`), hides the section (`modules/settings/mcp-servers/components/SettingsMcpServersSection.tsx:23`). | **Only opens a door.** The list is a stored root (recorded empty: `mcpServers.session.json`, `[]`); the door leads to "Add MCP server", whose mutations our engine refuses. | **Answer off** (named difference): the section and the route disappear and nothing that works is lost. |
| `IS_MESSAGE_ATTACHMENT_ENABLED` | Lets the composer attach files when replying through an app sender (`modules/activities/emails/hooks/useEmailComposerState.ts:135`, `canAttachFiles = !isSendingThroughAppSender \|\| flag`); read in the thread hooks (`modules/activities/emails/hooks/useEmailThread.ts:29`, `:51`; `useSubscribeToMessageThreadMessages.ts:29`; `modules/page-layout/widgets/email-thread/components/ChatThreadWidgetContent.tsx:76`). | An app sender is a connected account; we serve none (`MyConnectedAccounts` refused), so the flag decides nothing observable. Sending itself is refused. | **Leave as stored** (inert). |
| `IS_AI_DATA_POLICY_ENABLED` | Shows the privacy card and the security section (`modules/settings/privacy/hooks/useHasPrivacySettings.ts:17`, `modules/settings/privacy/components/SettingsPrivacyAiDataPolicyCard.tsx:30`, `modules/settings/security/components/SettingsSecuritySettings.tsx:65`) - but only when the policy is configurable, i.e. the **client configuration** lists AI models (`modules/settings/privacy/hooks/useIsAiDataPolicyConfigurable.ts:9`, `useAvailableAiDataPolicyOptions.ts:8` reads `aiModelsState`). | Our `aiModels` is `[]`, so the card is already hidden: **inert**. | **Leave as stored.** |
| `IS_RECORD_GROUP_TABS_ENABLED` | Chooses how a grouped record index is drawn, as tabs or as lanes (`modules/object-record/record-group/states/selectors/isRecordGroupTabsDisplayedComponentSelector.ts:19`, `:25`; `modules/object-record/object-options-dropdown/components/ObjectOptionsDropdownRecordGroupsContent.tsx:112`). | **Chooses between two implementations of something we serve** (the grouped record reads). Turning it on and off is saved on the view (a view update, refused), so only the stored view state selects. | **Leave as stored** (switching it off would send the page down a drawing path no recording covers). |
| `IS_GETTING_STARTED_ENABLED` | `modules/getting-started/hooks/useIsGettingStartedEnabled.ts:13`: `flag && billing.isBillingEnabled`. | Our client configuration has billing off, so the guide never opens: **inert**. | **Leave as stored.** |
| `IS_CALENDAR_EVENT_SHARED_ACROSS_CHANNELS_ENABLED`, `IS_INTERNAL_IMPORT_COLUMN_ENABLED` | The frontend names them only in the admin panel's list of labels (`modules/settings/admin-panel/constants/SettingsAdminFeatureFlagMetadata.ts:23`, `:31`); the behaviour they switch (how calendar events and the internal-import setting are stored) is the server's. | Neither implementation is ours or the frontend's: **inert for the frontend**. | **Leave as stored.** |
| `CUSTOM_ROLES` (entitlement, true) | Enables the "Create role" button and removes the "Upgrade to Organization" adornment (`modules/settings/roles/components/SettingsRolesList.tsx:72`, `:198`, `:208`). | **Only opens a door**: creating a role is a role mutation our engine refuses (and WP-067's permissions are read from stored roles, not edited here). | **Answer off** (named difference): the button is disabled with the upgrade hint; no dead button remains. (The hint's wording, "Upgrade to Organization", is upstream's; ours has no tiers.) |
| the AI settings (`aiChatModelTier`, `aiAgentModelTier`, `isAutoModelSelectionEnabled`, `aiModelIdByTier`, `aiEvaluationModelId`, `aiChatDirectMessageAssistantMode`, `aiChatInboxAssistantMode`, `aiAdditionalInstructions`, `aiChatAssistantProfile`, `aiDataPolicy`) | Read by the model picker and the AI settings pages (`modules/ai/hooks/useWorkspaceAiModelTiers.ts:18`, `modules/ai/hooks/useAiModelTiers.ts:48`-`:61`, `pages/settings/ai/components/SettingsAiModelsTab.tsx:60`, `modules/settings/ai/hooks/useSettingsAiBehavior.ts:37`-`:38`, `modules/settings/ai/hooks/useSettingsAiAssistantProfile.ts:30`, `modules/ai/states/selectors/aiChatAssistantProfileSelector.ts:19`); changed only by `updateWorkspace`. | **Only values behind a door** (the AI chat and the AI settings pages, both needing refused operations and a model list we do not have). They claim no capability by themselves. | **Leave as stored.** |
| `workspaceDiscoverability` (`PUBLIC`) | The control is drawn only when several workspaces are enabled (`modules/settings/security/components/SettingsSecurityAuthProvidersOptionsList.tsx:248`); changing it is `updateWorkspace` (`:182`). | Our `isMultiWorkspaceEnabled` is false: the control is never drawn: **inert**. | **Leave as stored.** |
| `isInternalImportEnabled` (**false**) | Changes a sentence of the blocklist section (`modules/settings/accounts/components/SettingsAccountsBlocklistSection.tsx:26`-`:27`, `:72`) and is the checked state of a sync switch whose write is `updateWorkspace` (`modules/settings/workspace/components/SettingsWorkspaceEmailSyncSection.tsx:28`-`:59`). | The stored value is false: it claims nothing. The switch is a door to a refused write. | **Leave as stored** (false). |

**Summary of the recommendation**: answer **off** two values that merely open a door to a refused operation - `IS_MCP_SERVERS_ENABLED` and the
`CUSTOM_ROLES` entitlement - each as a named difference; leave the others as stored. The one door that matters more than any flag is the `AI`
permission flag (it shows the whole chat/inbox tab, which our engine cannot serve): that belongs to the `crm-perm` rule, not to this table.


## 4. The rules the evidence settles

> **Correction 2026-11-22 (WP-067):** rule 1 and rule 6 below say the refusal names the field for every use; it does not for a filter or an order by an unreadable field (see the correction in 1.1), and rule 11's "read-only ... refuses every write" is worded as in the correction in 1.4. Rule 6's "first field" order is recorded only as read before write for the same field.

Each rule names the recordings (directory `eck/contract/v2.59.3/permissions/`; `<c>` stands for the five callers). A rule holds for the callers and objects it names; nothing is extended to a shape that was not run.

| # | Rule | Recordings |
|---|---|---|
| 1 | A permission refusal on `/graphql` is HTTP 200, one `errors` entry `{message, extensions:{userFriendlyMessage:"User does not have permission.", subCode:"PERMISSION_DENIED", code:"FORBIDDEN"}}` with no `path` and no `locations`, and `data` an object whose root field is null; for `search` `data` is null (and `errors` comes first). The message is "Entity performing the request does not have permission" with `: no permission to read\|write field "<f>" on "<o>"` appended for a field rule. | `A-records/A.rocket.read.findmany.demo`, `A.rocket.write.update.demo`, `A.rocket.read.search.demo`; `A-fields/F.company.linkedinLink.read.findmany-select.demo`, `F.person.jobTitle.write.update-field-only.demo` |
| 2 | On `/rest` a permission refusal is HTTP 403 `{"statusCode":403,"error":"Error","messages":[..same text..],"code":"PERMISSION_DENIED"}` (no `data`); an unreadable `fields=` name is 400 `BadRequestException` ("Unknown or unreadable fields on '<o>': <f>"). | `A.rocket.rest.list.demo`, `A.note.rest.patch.guest`, `F.company.linkedinLink.rest.fields-select.demo` |
| 3 | A refusal is of the **whole request**: nothing partial is returned or written. Every kind of operation is refused or answered by its own kind: a role without update refuses create, update, upsert, soft-delete, restore, destroy and the real merge, one and many, GraphQL and REST; the **dry-run merge and the duplicates read are answered** to a caller who may read. | `A.pet.write.*.guest\|demo`, `A.pet.write.mergedry.guest`, `A.pet.rest.mergedry.demo`, `A.pet.rest.duplicates.demo` |
| 4 | An object a role cannot read refuses **every** read kind (find-many, find-one, total, aggregate, group-by, search naming it, trash list, REST list/one/group-by) and, with it, every write kind and the dry merge. A `search` over objects that include it (no list, or its name) is refused whole, not shrunk. | `A.rocket.*.demo`, `A-relations/X.search.*.demo` |
| 5 | Order of checks: argument validation (a non-UUID id, an unknown field, a wrong type) answers `BAD_USER_INPUT` to every caller before permission is looked at; permission is looked at before the row is looked for (a valid id with no row: `NOT_FOUND` to a caller who may, `PERMISSION_DENIED` to one who may not). | `A.<o>.invalid.*.<c>` (all five callers), `F.*.invalid.*.demo` |
| 6 | A field that cannot be read is refused wherever it appears: selected (also through a to-one or to-many relation, and in the answer of a mutation), filtered, ordered, aggregated, grouped, used to filter a related object. REST: filter, order, group 403; `fields=` 400. | `A-fields/F.company.linkedinLink.read.*.demo`, `F.company.linkedinLink.write.*select*.demo`, `rest.filter\|order\|groupby\|fields-select.demo` |
| 7 | A field that cannot be updated refuses **any** write that names it, alone or among allowed fields, in create (with or without `upsert`), update, update-many, REST POST/PATCH/batch; a write that does not name it is answered, and a field that cannot be updated can still be read in every use. | `F.person.jobTitle.write.*.demo`, `F.person.jobTitle.read.*.demo`, `F.person.jobTitle.rest.*.demo` |
| 8 | **Silent shapes** (not errors): a REST read without `fields` omits an unreadable field's key; REST `depth=1` omits a relation to a forbidden object (and the unreadable field of a related object) and keeps the foreign-key column; a filter that reaches a forbidden object only through a relation matches nothing (`totalCount` 0). All other refusals are errors. | `F.company.linkedinLink.rest.list-all-fields\|one-all-fields\|depth1-via-relation.demo`, `X.pet-rocket.rest.depth1-pet.demo`, `X.noteTarget-rocket.rest.depth1.demo`, `X.pet-rocket.read.filter-to-one.demo`, `X.noteTarget-rocket.read.filter.demo` |
| 9 | Selecting a relation to a forbidden object (to-one or to-many) from an allowed object is refused whole; the foreign-key column is readable and filterable; a write that points at a forbidden object is accepted when the written object allows it (`noteTarget` is open). | `X.pet-rocket.read.to-one\|to-many\|fk-column\|filter-fk.demo`, `X.noteTarget-rocket.write.create-pointing-at-forbidden.demo` |
| 10 | A refused write leaves nothing behind (312 of 312 read-backs). | `*.after`, `readbacks.json` |
| 11 | System objects: **denied** (`agentTurn`) refuses every read and write to every caller (Admin and key too) with `records of "<o>" are not readable\|writable through the API`; **read-only** (three objects) answers reads and refuses every write to every caller; **open** (`noteTarget`) answers everything to everyone, Guest included; **workflow objects** answer reads to Admin, demo user and key and refuse them (`DENIED`) to Member and Guest, and refuse create, update and soft-delete to everyone with `FORBIDDEN`/`FORBIDDEN` "Method not allowed." (restore and destroy of `workflowRun` pass for the flag holders and are `DENIED` to Member and Guest; `workflowVersion` refuses all five); **`workspaceMember`**: reads open to all, update by flag (`WORKSPACE_MEMBERS`: Admin, demo user, key reach `NOT_FOUND`; Member, Guest `DENIED`), create, destroy, restore `DENIED` to all, soft-delete `BAD_REQUEST` "Please use /deleteUserFromWorkspace" for all. | `A-system/S.<o>.*.<c>` |
| 12 | The import key behaves as Admin everywhere in part A (423 of 425 compared cells equal; the two others: creating a participant row, where the key meets the private-object `shareWith` rule first). Member behaves as Admin on every object except the workflow objects (reads) and `workspaceMember` (the update gate): 14 of the 425 compared cells differ, all in those three tables. | `index.json` (all `A-*` cases), `S.agentChatThreadParticipant.write.create.key` |
| 13 | Viewer scope (part B): a thread with no channel is private to its maker (every other caller, the key included: not found, 404, empty participants, `0000`); a thread in the workspace channel is visible to Admin, Member, the demo user and the key and not to Guest; a direct message is visible to its two members only; only the maker of a thread can delete it and a direct message has no maker, so nobody can; a caller who sees a thread may update its title (`1100`); `recordPermissions` is `0000`, `1100` or `1111` accordingly, and is refused to the key. | section 2, `B.thread-<label>.*`, `B.thread.recordPermissions.<c>`, `B.thread-dm-member-admin.write.destroy\|delete\|rest.delete-hard.<c>` |
| 14 | The reference answers alike to a bearer token and to the frontend's session cookie (the four requests tried). | `check/check.cookie-control.*` |

## 5. What the evidence leaves open (nothing below is a rule)

1. **Which seeded no-channel threads another caller sees** (section 2.3): not derived. The rule for a thread with no channel that someone else made is open.
2. **Assignment as a way to share a thread**: refused (`CHAT_THREAD_ASSIGNEE_CANNOT_REPLY`) for both targets tried; not observed.
3. **Group-by on threads**: not observed (time-zone argument missing).
4. **Create versus update** as separate permissions: the flag that separates them is off in all recorded answers; not observable without a metadata change.
5. **Row-level, record-sharing and private-record rules** (their feature flags are off): not observable.
6. **A role with a field that can be updated but not read**, or an object that can be updated but not read, and a role that grants object permissions to a *system* object: no such role exists; not observable.
7. **Updating an existing `workflowRun` or `workflowVersion`**: the writes answer "Method not allowed" before looking for the row (Admin cannot make a fixture either), so an existing row was not updated; a random id gave the same answer as a real one would, as far as the check order of rule 5 shows. A destroy of real runs by Admin worked (section 8).
8. **The `AI` permission flag and the chat tab** (what the frontend shows) is a question about the told rule, not about records: the reference lets Guest read the chat threads it can see (section 6), though `GetCurrentUser` says Guest has no read on `agentChatThread`.
9. **Merging and duplicate detection with real data** are asked on fixtures; their *results* (which row survives, what is merged) are not part of this package.
10. **Counts of a role's partial visibility inside one object** (row-level) cannot occur here; for the viewer-scoped objects the totals equal the lists (rule 13), which is the only count shaping seen.

## 6. Where the reference differs from what `crm-perm` tells the frontend

From `--part told` (`told-vs-enforced.json`): the recorded `GetCurrentUser` booleans of Admin, Member, Guest and the demo user for 13 objects (the five of part A and eight system objects), set against what the
recordings enforce (a write that reached `RECORD_NOT_FOUND` on a UUID with no row counts as allowed). **46 of 52 (caller, object) pairs agree** on all five booleans. The six that do not are **defects of the told rule** (the reference enforces less than it says):

| object | caller | what `crm-perm` tells | what the reference enforces |
|---|---|---|---|
| `workflowRun` | Admin, demo user | create, update, soft-delete: allowed | refused to everybody: `FORBIDDEN` / `FORBIDDEN` "Method not allowed." (restore and destroy pass) |
| `workflowVersion` | Admin, demo user | create, update, soft-delete, destroy: allowed | all five writes (and restore) refused to everybody, "Method not allowed." |
| `workspaceMember` | Admin, demo user | create, soft-delete, destroy: allowed (the told "four writes" gated by `WORKSPACE_MEMBERS`) | create, destroy, restore `DENIED` to everybody, soft-delete `BAD_REQUEST` "use /deleteUserFromWorkspace"; update is the only write the flag opens |

Two more disagreements the pair test cannot show:

- **`agentChatThread` for Guest.** Told: all five false (gated by `AI`). Enforced: Guest **reads** the threads it can see (4 seeded, `B.thread.read.findmany.guest`: the one it made and three whose visibility is not derived), and `recordPermissions` says `canRead` for them; only create is refused (`createChatThread` `DENIED`).
  For the other three callers told is all true while the reference's rule is per thread (section 2): `canDelete` only for a thread's maker. The object-level booleans do not carry viewer scope; `recordPermissions` does.
- **Dry-run merge and duplicates** are reads for the reference (answered to a read-only caller); `crm-perm` has no booleans for them.

  > **Correction 2026-11-22 (WP-067 Part A):** that holds for ordinary objects only (`A.pet.write.mergedry.guest`, `A.pet.rest.duplicates.demo`); on every system object the merge, dry or not, is refused by validation for everybody (`A-system/S.<o>.write.mergedry.<c>`: "Merge is not available on system object"), so no caller reads through it. Duplicates were observed through REST on ordinary objects only.

Agreements worth keeping: `pet` read-only and `rocket` nothing for the demo user; `person.jobTitle` uneditable and `company.linkedinLink` unreadable (the refused cases name exactly those fields); Guest read-only on every ordinary and every system object it was told; the open, denied and read-only system classes; the `WORKFLOWS` gate on workflow reads (Member and Guest refused).


## 7. What the observation did to the reference, and what it left (counts)

Counts are taken with the import key (an Admin-role caller), live and soft-deleted, per object, `counts/counts-before.json` and `counts-after.json` (`--part counts --label before|after`; `counts-compare.json`).
Nine objects are refused to the key by name ("not readable through the API") and are not counted.

| object | before (live / deleted) | after | |
|---|---|---|---|
| agentChatThread | 6 / 0 | 6 / 0 | equal |
| agentChatThreadParticipant | 0 / 0 | 0 / 0 | equal |
| agentChatThreadTarget | 0 / 0 | 0 / 0 | equal |
| attachment | 400 / 0 | 400 / 0 | equal |
| blocklist | 0 / 0 | 0 / 0 | equal |
| calendarChannelEventAssociation | 800 / 0 | 800 / 0 | equal |
| calendarEvent | 800 / 0 | 800 / 0 | equal |
| calendarEventParticipant | 2059 / 0 | 2059 / 0 | equal |
| calendarEventTarget | 1776 / 0 | 1776 / 0 | equal |
| callRecording | 0 / 0 | 0 / 0 | equal |
| company | 599 / 0 | 599 / 0 | equal |
| dashboard | 3 / 0 | 3 / 0 | equal |
| device | 6 / 0 | 6 / 0 | equal |
| eckProbe | 325 / 2 | 325 / 2 | equal |
| eckProbeReq | 0 / 0 | 0 / 0 | equal |
| employmentHistory | 5 / 0 | 5 / 0 | equal |
| message | 600 / 0 | 600 / 0 | equal |
| messageCampaign | 2 / 0 | 2 / 0 | equal |
| messageChannelMessageAssociation | 600 / 0 | 600 / 0 | equal |
| messageChannelMessageAssociationMessageFolder | 0 / 0 | 0 / 0 | equal |
| messageList | 2 / 0 | 2 / 0 | equal |
| messageListMember | 182 / 0 | 182 / 0 | equal |
| messageParticipant | 1831 / 0 | 1831 / 0 | equal |
| messageThread | 300 / 0 | 300 / 0 | equal |
| messageThreadTarget | 3647 / 0 | 3647 / 0 | equal |
| note | 1800 / 0 | 1800 / 0 | equal |
| noteTarget | 1800 / 0 | 1800 / 0 | equal |
| opportunity | 150 / 0 | 150 / 0 | equal |
| person | 1200 / 0 | 1200 / 0 | equal |
| pet | 1 / 0 | 1 / 0 | equal |
| petCareAgreement | 3 / 0 | 3 / 0 | equal |
| rocket | 3 / 0 | 3 / 0 | equal |
| surveyResult | 3 / 0 | 3 / 0 | equal |
| task | 1800 / 0 | 1800 / 0 | equal |
| taskTarget | 1800 / 0 | 1800 / 0 | equal |
| timelineActivity | 22904 / 0 | 22902 / 0 | **different, see below** |
| workflowRun | 662 / 0 | 662 / 0 | equal |
| workflowVersion | 0 / 0 | 0 / 0 | equal |
| workspaceMember | 1005 / 0 | 1005 / 0 | equal |

**Equal for all 39 counted objects but one: `timelineActivity`, before 22,904, after 22,902.** The 2 are rows of this package's own: the `before` snapshot was taken after the exploration probe that made and destroyed one note (18:45 UTC), and the
reference's worker had written its two timeline entries; both were destroyed with the rest (below), so the true baseline is **22,902** and the count now equals it.

**Rows the reference made by itself because of these writes, found and removed.** The reference's worker writes a timeline entry for every create, update, soft delete and restore, and **keeps it, with its target nulled, when the record
is destroyed**: 291 entries (10 linked to notes by `linkedRecordId`, 281 `recordCreated|Updated|Deleted|Restored` with no target, made by the four members and the key between 18:30 and 20:30 UTC). And the workspace's workflow "Create company
when adding a new person" started a run (all `FAILED`) for each of the **116** persons made: `workflowRun` went from 662 to 778. All 116 runs' stored `state` names a person this package made. Both sets were destroyed by Admin (`destroyTimelineActivities`,
`destroyWorkflowRuns`; scratch scripts for this run, now the tool's `sweepSideEffects`, tested afterwards on `core --callers guest --objects person` (6 runs swept) and `core --callers admin,member --objects note` (32 entries swept): counts back to
662 and 22,902). A tool run that writes therefore ends with: its ledger destroyed (live and soft-deleted), then the sweep, with the line "swept the reference's own side effects: n workflow run(s), m timeline entries".

**One thing was left behind and cannot be removed through the API.** The direct message that Member opened to Admin's member (`openDirectMessage`, 19:59 UTC, id `3ee7f1ae-91ad-492c-baa4-c1704c811cd1`; title changed to `x` by an exploration request) and its two participant rows: a
direct message has no maker and only a thread's maker can delete it, so destroy, soft delete and REST delete answer `RECORD_NOT_FOUND` to both members and to everybody else (`B.thread-dm-member-admin.write.destroy|delete|destroymany`, `rest.delete-hard`). It is visible to
Admin's and Member's sessions only (the key's counts do not show it): Admin sees 7 threads, Member 8, one more than their seeded 6 and 7. It needs the reference's database to remove. The tool does **not** make a direct message unless `--allow-dm` is given.
Nothing else is left: every other row (about 480 fixture, created and merge rows, listed in the ledger) was destroyed live and soft-deleted and checked absent; the reference's metadata (objects, fields, roles, permissions, views, settings) was never changed.

## 8. Sessions, requests

Every session was signed out by its cookie at the end of its chunk, **except**: four sessions of Admin made by early exploration scripts that signed in and out by bearer (which leaves the session open), one session each of Admin and Guest left by a chunk I stopped (a second copy of the batch
had been started by mistake and was killed; its fixtures were destroyed by `--part cleanup`). and one Admin session left by the `check` part, which signed Admin in a second time and lost the first session's cookie (a defect of the tool, found after an interruption and fixed: a caller is never signed in twice). All seven were revoked by id (`revokeUserSession`); other sessions that were already in the reference's list (created before this package) were not touched.
The first run of the Guest chunks, made while the duplicate batch ran, was discarded and run again alone (the recordings under `A-records` for Guest are the second run). Requests: 3,766 in the logged chunks plus about 700 of exploration, counting and clean-up; never more than 50 in a minute by the shared hit file;
nothing slow was recorded as a finding (0 retries); **0 failed sign-ins**.

## 9. The tool

`eck/corpus/tools/permissions-observe.mjs --key-file <api key file> --part <check|counts|core|fields|relations|system|viewer|viewerdm|cleanup|index|readbacks|told>` with `perm-lib.mjs` (paced client, sign-in, cookie sign-out, recording with the secrets left out).
Run order and what each does is in the header of the file. `--part core --callers <c> --objects <o,...>` is one chunk of at most a few minutes; a chunk makes its fixtures, observes, destroys its ledger (live and soft-deleted) and sweeps the reference's own side effects. The tables of sections 1 and 2 are
`--part index --tables-out <file>`; section 6 is `--part told`; the read-backs of 1.1 are `--part readbacks`. The API key is read inside the program only; a recording that would hold a token, a cookie or a key stops the run.
