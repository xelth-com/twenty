# The settings of people and access, observed (WP-077a)

What the reference (Twenty v2.74.0, the plain build, no licence key) does when somebody changes a profile, the workspace, an invitation, a role, a
key, a session or a password, and when somebody signs up. Read from runs of `eck/corpus/tools/identity-observe.mjs` against the disposable clone
`ref2740i` (`127.0.0.1:3570`, single-workspace mode, mail driver `LOGGER`, the seeded workspaces Apple with 1000 members and YCombinator).

- A case is written `phase/case`: the case `case` in `eck/contract/v2.74.0/identity-writes/phase.json`. A case holds the variables, the answer, the
  rows of `core` and of the workspace schema that were inserted, updated or deleted, what changed in the named reads, what two open event streams
  were told, and the mail.
- The documents are the frontend's own, printed as Apollo sends them: `identity-writes/documents.json`. Where a case has a `document` note it is
  a document of ours.
- Every secret is replaced by a mark with its kind and length; new ids are named or numbered; times are `<now>` or `<now + 30 days>`.
- "Source" marks a sentence read in the reference's code and not run.
- Callers of the "who may" cases: `admin` (role Admin), `member`, `guest`, `demo` (role Object-restricted, which has all settings rights),
  `impersonate-only` (one right, IMPERSONATE), an API key of the role Admin, and nobody.

## 0. What holds everywhere

1. **A refusal is HTTP 200** with one error: `message`, `extensions.code`, `extensions.subCode`, `extensions.userFriendlyMessage`. A value that is
   not of the GraphQL type is HTTP 400 (`workspace/unknown-field`, `workspace/discoverability-bad`).
2. **The words for a missing right** are "Entity performing the request does not have permission" (FORBIDDEN, PERMISSION_DENIED); for a key where only
   a person may ask "This endpoint is not available to this caller" (FORBIDDEN); without a credential "Missing authentication token"
   (`roles/who-create`, `keys/who-create`, `profile/who-email`).
3. **Who may, in one table.** Yes is `+`.

   | right (setting) | admin | demo | member | guest | impersonate-only | API key | cases |
   |---|---|---|---|---|---|---|---|
   | own settings | + | + | + | + | + | + (names the member) | `profile/who-own` |
   | another member's settings | + | + | | | | + | `profile/who-other` |
   | own address | + | + | + | | | | `profile/who-email` |
   | settings of the workspace | + | + | | | | | `workspace/who-general`, `who-security`, `who-role`, `who-ai` |
   | is a subdomain free | + | + | + | + | + | | `workspace/who-subdomain` |
   | a flag of the lab | + | + | | | | + | `workspace/who-lab` |
   | read or take back an invitation | + | + | | | | + | `invitations/who-list`, `who-delete` |
   | invite, send again, role of a member | + | + | | | | | `invitations/who-send`, `who-resend`, `who-role` |
   | roles: read, make, change, delete | + | + | | | | + | `roles/who-list`, `who-create`, `who-update`, `who-delete`, `who-flags`, `who-objects`, `who-fields` |
   | keys: read | + | + | | | | + | `keys/who-list`, `who-get`, `who-roles` |
   | keys: make, token, change, revoke, role | + | + | | | | | `keys/who-create`, `who-token`, `who-update`, `who-revoke`, `roles/who-key-role` |
   | webhooks: everything | + | + | | | | + | `keys/who-webhooks`, `who-webhook-create`, `who-webhook-update`, `who-webhook-delete` |
   | own sessions | + | + | + | + | + | | `sessions/who-sessions`, `who-revoke`, `who-revoke-others` |

4. **The right is asked before the input is looked at**: a member gets the refusal of rule 2 for a role that does not exist, an administrator
   "Role not found" (`roles/who-update`, `roles/who-objects`).
5. **Which writes are told on the event stream.** Writes of metadata (roles, role targets, permissions) are told to every open stream as one metadata
   event a row; the member's record as a record event to the streams that ask for it. The workspace, a user, a session, an invitation, a key and a
   webhook are told to nobody: another browser sees them only at its next read (`workspace/display-name`, `invitations/one`, `keys/create`,
   `keys/webhook-create`, `sessions/revoke`, against `roles/create`, `profile/name`).

## 1. Profile and preferences

6. `UpdateWorkspaceMemberSettings` answers `true` and writes one row, `workspaceMember`; the language also `core.userWorkspace.locale` (`profile/name`,
   `profile/locale`). Everybody may for the own member, `WORKSPACE_MEMBERS` is needed for another's (`profile/other-by-member`, `other-by-admin`).
7. The name is trimmed; half a name keeps the other half; empty texts are taken; more than 50 characters are refused, "Workspace member name exceeds
   its max length" (`profile/name-spaces`, `name-half`, `name-empty`, `name-long`).
8. A value that is there already still writes `updatedAt`, and tells no stream (`profile/name-same`). `name: null` and a name that is a text are taken
   and change nothing (`profile/name-null`, `name-text`).
9. **Most preferences are not checked.** The colour scheme, the place a record opens, the language, the time zone and the first day of the week are
   stored as they come (`profile/color-scheme-bad`, `open-record-in-bad`, `locale-bad`, `time-zone-bad`, `calendar-start-day-bad`). Two of them hurt the
   member itself: with a bad place its `currentUser` answers `workspaceMember: null` and `Enum "OpenRecordIn" cannot represent value`, with a bad language
   every refusal turns into "Cannot read properties of undefined (reading '_')" (`profile/locale-bad-refused`). An engine should refuse both by name;
   the frontend never sends them.
10. The interface scale is checked ("Invalid value for workspaceMember field uiScale: ..."), null included; a bad date format is stopped by the
    database only, as INTERNAL_SERVER_ERROR (`profile/ui-scale-bad`, `ui-scale-null`, `date-format-bad`).
11. An empty change is refused ("Update payload cannot be empty"), and so is every field that is not a setting, the address included ("Cannot update
    custom workspaceMember field via this endpoint: ..."); one such field refuses the whole call (`profile/empty`, `custom-field`, `user-email`, `mixed`).
12. The record write of `workspaceMember` needs `WORKSPACE_MEMBERS`, **also for the own row**, and never takes the address ("Cannot update
    workspaceMember field: userEmail") (`profile/record-name-admin`, `record-own`, `record-other`, `record-email`).
13. `UpdateUserEmail` lower-cases the address and asks no more: `not-an-address` is taken (`profile/email`, `email-bad`). It refuses the same address
    (EMAIL_UNCHANGED), a taken one (EMAIL_ALREADY_IN_USE) and a user of more than one workspace (EMAIL_UPDATE_RESTRICTED_TO_SINGLE_WORKSPACE)
    (`profile/email-same`, `email-taken`, `email-two-workspaces`).
14. Without verified addresses `core.user` is changed in the call and the member's `userEmail` by the worker afterwards; the old address is unknown
    from then on (`profile/email`, `email-sign-in-old`, `email-sign-in-new`). The worker tries three times and
    then gives up: **user and member stay apart** (`sign-up/verify-email-change-done`, `delete-account` still shows the old address). With verified addresses
    see rule 74.
15. `DeleteUserAccount` removes membership, member, role target and sessions, and soft-deletes the user; the only administrator is refused
    (CANNOT_DELETE_LAST_ADMIN_USER) (`sign-up/delete-account`, `delete-account-admin`, `delete-account-read`, `delete-account-sign-in`).

## 2. The workspace

16. `UpdateWorkspace` answers the whole workspace, writes one row and `updatedAt` even for an empty input, and tells no stream (`workspace/empty`,
    `display-name`, `several`).
17. An administrator and the demo user may write every field, a member none (source: name, sign-in, role of new members and assistant each have their own
    right, and one that is missing refuses the call) (`workspace/by-member`, `by-member-two`, `who-general`, `who-security`, `who-role`, `who-ai`). A key
    is refused with "This endpoint requires a token bound to a user workspace.".
18. The name is trimmed, at most 50 characters; empty and null are taken (`workspace/display-name-spaces`, `display-name-long`, `display-name-empty`,
    `display-name-null`). Accent colour and interface scale are lists (`workspace/accent-color-bad`, `ui-scale-bad`).
19. The days of the trash are a whole number from 0 (`workspace/trash`, `trash-negative`, `trash-fraction`). The days of the event logs are refused for want
    of an entitlement: EVENT_LOG_RETENTION_DISABLED, "Changing the event log retention requires the audit logs entitlement"
    (`workspace/event-logs`; none at all is an ordinary refusal, `event-logs-zero`).
20. A subdomain: taken is SUBDOMAIN_ALREADY_TAKEN, reserved or malformed SUBDOMAIN_NOT_VALID, both with the code CONFLICT; two letters are enough,
    capitals are malformed.
    `CheckWorkspaceSubdomainAvailability` says the same without writing and proposes other names (`workspace/subdomain-taken`, `subdomain-reserved`,
    `subdomain-short`, `subdomain-bad`, `subdomain-write-taken`, `subdomain-write-reserved`, `subdomain`).
21. A domain of its own is refused without Cloudflare: "Cloudflare instance is not defined"; the check of its records says "Custom domain not found"
    (`workspace/custom-domain`, `custom-domain-check`).
22. Google and Microsoft can not be switched on without their settings (ENVIRONMENT_VAR_NOT_ENABLED), and the `is...BypassEnabled` fields are refused by name,
    "Field "isPasswordAuthBypassEnabled" is not allowed to be updated" (`workspace/google`, `microsoft`, `password-bypass`).
23. Password sign-in off: the next sign-in is refused, "Email/Password auth is not enabled for this workspace"; open sessions stay
    (`workspace/password-off`, `password-off-sign-in`, `password-off-session`).
24. `editableProfileFields` takes any text and binds **only the address**: names stay editable with the list empty (`workspace/editable-profile-odd`,
    `editable-profile-none-name`, `editable-profile-none-email`).
25. `workspaceDiscoverability: HIDDEN` takes the workspace out of `availableWorkspacesForSignIn` and out of the count of `CheckUserExists`
    (`workspace/discoverability`, `discoverability-exists`); null is an
    INTERNAL_SERVER_ERROR with the database's words (`workspace/discoverability-null`).
26. The role of new members must exist (ROLE_NOT_FOUND) (`workspace/default-role-unknown`). A new hash of the invite link is made by the **screen**
    and stored as sent (`workspace/invite-hash`).
27. A flag of the lab must be one of the public ones, "Invalid feature flag key" (`workspace/lab`, `lab-off`, `lab-unknown`).
28. `DeleteCurrentWorkspace` is **soft**: the workspace gets `deletedAt`, `suspendedAt` and the status SUSPENDED, its memberships `deletedAt`, and the
    users that have no other workspace too; schema, records and sessions stay. Every caller of it is refused from then on, "Workspace not found"
    (UNAUTHENTICATED), its key too, and a member who has no other workspace signs in no more, "User not found" (`new-workspace/delete-first`,
    `deleted-admin-read`, `deleted-member-read`, `deleted-key`, `deleted-sign-in-single`).
29. In single-workspace mode the address of the server then shows the remaining workspace; with none left "Workspace not found" (NOT_FOUND)
    (`new-workspace/deleted-public`, `second-read`, `empty-public`).

## 3. Members and invitations

30. An invitation is one row of `core.appToken`, type INVITATION_TOKEN, 30 days, `context` with the address and the role, its 64 hex token **stored as it
    is** (`invitations/one`, `with-role`). The mail: "Join your team on Twenty", a link `/welcome?inviteToken=...&email=...` on the workspace's address.
31. `SendInvitations` refuses the whole list for one malformed or one doubled address ("each value in emails must be an email", "All emails's elements must
    be unique"); an address already invited or a member's is one entry of `errors`, `success: false`, and the others are sent
    (`invitations/malformed`, `duplicate`, `several`, `one-again`). Addresses are lower-cased. An empty list is a success (`none`).
32. Sending again deletes the row and makes a new one, with a new token and 30 new days (`invitations/resend`); an unknown one is "Invalid appToken"
    (`resend-unknown`). Taking back answers the text `success`, a second time `error` (`invitations/delete`, `delete-again`).
33. The list holds the invitations that have run out too (`invitations/list-run-out`).
34. The public link: its hash names the workspace even while the link is closed; joining by it is refused then, "Public invite link is disabled for this
    workspace" (`invitations/link`, `link-closed-read`, `gina-closed-link`).
35. Joining refuses, in these words: a token of another address "Email does not match the invitation"; no token and no hash "User does not have access to this
    workspace"; a password of five characters "Password too weak"; an unknown hash "New workspace setup is disabled"; a wrong password of a known user
    "Wrong password"; a token that does not exist, was replaced or has run out reads as no token (`invitations/ada-other-token`, `ada-no-token`, `ada-weak`, `ada-token-and-hash`, `ada-known-wrong`,
    `ada-wrong-token`, `ada-old-token`, `ben-run-out`).
36. Joining writes the user (bcrypt, cost 10), the membership, the role target (the invitation's role or the default one), the member, and two user variables,
    ONBOARDING_CONNECT_ACCOUNT_PENDING and ONBOARDING_CREATE_PROFILE_PENDING; it deletes the invitation. `isEmailVerified` is true after a personal
    invitation and false after the link (`invitations/ada-join`, `ben-link`). Told: role target CREATED, member CREATED.
37. The answer is a login token; the exchange of `12-sign-in-observed.md` makes the session (`invitations/ada-session`), and the first read says
    `onboardingStatus: SYNC_EMAIL` (`invitations/ada-first-read`).
38. The role of a member: a new role target, the old one deleted, both told; the same role writes nothing (`invitations/role`, `role-same`). Refused: the own role
    (CANNOT_UPDATE_SELF_ROLE), an unknown role (ROLE_NOT_FOUND) or member (WORKSPACE_MEMBER_NOT_FOUND) (`invitations/role-own`, `role-unknown`,
    `role-unknown-member`). The member's next request has the new rights.
39. Taking a member away deletes membership, member, role target and sessions, and soft-deletes a user who has no other workspace; the open browser is refused
    at its next request, "Session is invalid or has expired." (`invitations/removed-read`; in the first minute, while the session is still cached, "User or user
    workspace not found", seen in earlier runs only); told is only the member's record, DESTROYED (`invitations/remove`). A person who comes back is a **new user**
    (`invitations/removed-returns`). A member may take itself away (`remove-self`), the only administrator not (`remove-last-admin`).

## 4. Roles

40. **Custom roles are not an entitlement**: the plain build makes, changes and deletes them (`roles/create`, `update-label`, `delete`). Only the rules on rows are
    refused, "Row level permission predicate feature is disabled" (FORBIDDEN, ROW_LEVEL_PERMISSION_FEATURE_DISABLED) (`roles/row-rules`).
41. The screen chooses the id. The same id twice is APPLICATION_INSTALLATION_FAILED with the database's words; a taken label
    METADATA_VALIDATION_FAILED with ROLE_LABEL_ALREADY_EXISTS inside `extensions.errors.role`; an empty label "label should not be empty"
    (`roles/create-same-id`, `create-same-label`, `create-empty-label`). A label alone makes a role with no right, assignable to members, agents and keys
    (`create-label-only`).
42. **`canUpdateAllObjectRecords` also sets `canCreateAllObjectRecords`**, a right the API does not show; an object restriction does the same with
    `canCreateObjectRecords` (`roles/update-write`, `object-write`). Writing without reading is refused
    (CANNOT_GIVE_WRITING_PERMISSION_WITHOUT_READING_PERMISSION) (`roles/create-write-without-read`, `update-no-read`). An empty change writes nothing
    (`roles/update-empty`).
43. The system roles are not editable, METADATA_VALIDATION_FAILED with ROLE_NOT_EDITABLE (`roles/update-standard`, `flags-standard`, `delete-own`), **but object
    and field restrictions on them are taken** (`roles/object-standard`, `field-standard`).
44. `UpsertPermissionFlags` replaces the list; doubles count once; an unknown one is INVALID_SETTING_PERMISSIONS (`roles/flags`, `flags-other`, `flags-twice`,
    `flags-none`, `flags-unknown`).
45. `UpsertObjectPermissions` **replaces the list too**: the objects it does not name lose their restriction (`roles/object-other`, `object-standard`, where 15 rows
    go). Null means the role's own right. Refused: writing without reading CANNOT_GIVE_WRITING_PERMISSION_ON_NON_READABLE_OBJECT, an unknown object
    OBJECT_METADATA_NOT_FOUND_PERMISSIONS, an empty list (`object-write-only`, `object-unknown`, `object-none`, `object-null`).
46. `UpsertFieldPermissions` **adds**: it writes the fields it names, answers all restrictions of the role, and removes a row whose two values are null
    (`roles/field-hidden`, `field-second`, `field-clear`). It can only restrict: `true` is ONLY_FIELD_RESTRICTION_ALLOWED; an unknown field
    FIELD_METADATA_NOT_FOUND; a field named twice is refused (`field-allow`, `field-unknown`, `field-twice`).
47. **Every change counts from the member's next request.** A hidden object refuses the read and the write; a hidden field refuses only the requests that name
    it, "Entity performing the request does not have permission: no permission to read field "employees" on "company"" (`probes` of `roles/object-hidden`,
    `field-hidden`, `field-read-only`, `flags`).
48. `AssignRoleToApiKey` replaces the role target of the key; unknown ids are "API Key with id ... not found in workspace" and "Role with id ... not found in
    workspace" (`roles/key-role`, `key-role-unknown`, `key-role-unknown-role`).
49. `canBeAssignedToUsers` may be switched off while a member has the role: the member keeps it; giving it anew is ROLE_CANNOT_BE_ASSIGNED_TO_USERS
    (`roles/update-not-for-users`, `assign-refused`).
50. Deleting a role in use is accepted and **its members get the default role**, one new role target each (`roles/delete`, `delete-bare`). The default role is refused
    (DEFAULT_ROLE_CANNOT_BE_DELETED), an unknown one ROLE_NOT_FOUND (`delete-default`, `delete-again`).

## 5. Keys and webhooks

51. A key is one row of `core.apiKey` (name, end, `revokedAt`) and a role target. **The key itself holds no secret**: the token is made by a second call,
    `GenerateApiKeyToken`, is an ES256 JWT with the id of the key as `jti` and the end the caller asks for, and is stored nowhere (`keys/create`, `token`,
    `token-claims`). It may be made as often as one likes; a revoked or run-out key gets none, as INTERNAL_SERVER_ERROR (`keys/revoked-token`, `token-past`).
52. The role must be one for keys, else METADATA_VALIDATION_FAILED with ROLE_CANNOT_BE_ASSIGNED_TO_ENTITY: Member and Guest are not (`keys/create-role-not-for-keys`,
    `keys/roles`). An unknown role is ENTITY_NOT_FOUND (`keys/create-no-role`). The end may
    lie in the past; a text that is no date is a database error (`keys/create-past`, `create-bad-date`).
53. The key does what its role may, and a change of the role counts for the same token at once (`keys/use`, `use-write`, `role-use-write`).
54. `UpdateApiKey` and `RevokeApiKey` answer **null** for an unknown id, not an error (`keys/update-unknown`, `revoke-unknown`). Revoking writes `revokedAt`, the
    list no longer shows the key, the token is refused at the next request ("This API Key is revoked", FORBIDDEN), and a key does not
    come back (`keys/revoke`, `revoked-use`, `revoked-update`).
55. The playground token is a JWT of the **person** (type PLAYGROUND, 2 hours), not of a key (`keys/playground`, `playground-claims`); it can not make keys
    (`playground-key`).
56. A webhook is one row of `core.webhook` and a role target. The address must be http or https (INVALID_TARGET_URL inside METADATA_VALIDATION_FAILED); a private address,
    an empty list of operations and an operation that does not exist are taken (`keys/webhook-create`, `webhook-create-bad-url`, `webhook-create-ftp`,
    `webhook-create-private`, `webhook-create-no-operations`, `webhook-create-odd-operation`). Without a secret the server makes 64 hex characters; the secret is readable in every later answer
    (`webhook-create-no-secret`, `webhook-get`).
57. Deleting it is a real delete of both rows; an unknown one is WEBHOOK_NOT_FOUND on a write and `null` on a read (`keys/webhook-delete`,
    `webhook-delete-again`, `webhook-get-unknown`).

## 6. Sessions, passwords, impersonation

58. `CurrentUserSessions` lists the user's live sessions of this workspace with address, agent, start, last use and end, and marks the caller's
    (`sessions/list`). Revoking writes `revokedAt` and the reason USER_REVOKED; a second time answers `false`; one that is not the caller's is
    "Session not found" (FORBIDDEN), the same words as for none (`sessions/revoke`, `revoke-again`, `revoke-foreign`, `revoke-unknown`).
    `RevokeAllOtherUserSessions` answers their number (`revoke-others`, `revoke-others-none`).
59. The revoked browser is refused at its next request, "Session is invalid or has expired." on `/metadata`, "Authentication required" on `/graphql`, and its cookie
    is cleared (`sessions/revoked-read`, `revoked-records`). The own session may be revoked (`revoke-own`).
60. `EmailPasswordResetLink` answers `success: true` for any address, and writes and sends only for a known one (`sessions/reset-link`, `reset-link-unknown`). An unknown
    workspace falls back to one of the user's (`reset-link-other-workspace`). The token is 64 hex, **stored as its SHA-256**, 5 minutes, and every earlier one is
    revoked (`reset-link-no-workspace`, `reset-first`).
61. The mail: "Action Needed to Reset Password", from "Felix from Twenty <noreply@yourdomain.com>" (this installation's setting), link
    `/reset-password/<token>` (`sessions/reset-link`).
62. Every bad token is "Token is invalid" (`sessions/reset-first`, `reset-invalid`, `reset-run-out`, `reset-again`). A weak password is refused and the token lives
    on (`reset-weak`). The new password counts at once, the token is spent, **every session of the user is revoked**, and the mail "Your Password Has Been Successfully Changed"
    tells of it (`sessions/reset`, `reset-session`, `reset-sign-in-old`, `reset-sign-in-new`).
63. `Impersonate` answers a login token of the other user for the one workspace; the exchange makes a second session (`isImpersonating`, 24 hours)
    and parks the
    impersonator's own in a second cookie; `StopImpersonation` revokes the one and brings back the other (`sessions/impersonate`,
    `impersonate-session`, `impersonated-read`, `impersonate-stop`, `impersonate-stopped-read`). Meanwhile the settings of the other may be written, but its address, its
    account, a playground token and a further impersonation are refused, "This endpoint is not available to this caller" (`impersonated-settings`,
    `impersonated-email`, `impersonated-delete`, `impersonated-playground`, `impersonated-again`).
64. Refused: itself, a user who is an administrator **of the server** (unless the caller is one), an unknown user (`sessions/impersonate-self`, `impersonate-admin`,
    `impersonate-server-admin`, `impersonate-unknown`). The workspace's `allowImpersonation` does not bind a member with the right IMPERSONATE of the same
    workspace, only the administrators of the server from another one (`impersonate-forbidden`; the second half is source).

## 7. Sign-up and a new workspace

65. **Sign-up is closed by default.** In single-workspace mode it is open only while no workspace exists; after that `SignUp` and
    `SignUpInNewWorkspace` answer SIGNUP_DISABLED, "New workspace setup is disabled", to administrators of the server too (`sign-up/settings`, `closed`,
    `closed-new-workspace`, `new-workspace/second-closed`). People come in by invitation or the link only.
66. `CheckUserExists` tells anybody whether an address is known and in how many workspaces, ignoring case; an open
    invitation counts as one (`invitations/ada-exists`, `sign-up/exists-known`, `exists-upper`,
    `exists-unknown`, `exists-malformed`).
67. The **first user of an empty installation** becomes an administrator of the server (`canImpersonate`, `canAccessFullAdminPanel`) and has a session without
    a workspace, which the session of its workspace replaces, SUPERSEDED (`new-workspace/first-sign-up`, `first-read`, `first-session`).
68. `SignUpInNewWorkspace` needs a name ("Workspace name is required") and makes the workspace with the status PENDING_CREATION, no schema, no default role, the
    application "Custom" with two files, the membership and the user variables (`new-workspace/first-no-name`, `first-workspace` or
    `first-bad-subdomain`).
69. `ActivateWorkspace` makes the schema, the metadata (40 objects, 699 fields, 71 views), the roles Admin, Member and one of the custom application, the default role
    Member, the member with the role Admin, 5 companies, 5 people, 6 opportunities, a dashboard and 2 workflows, and sets ACTIVE
    (`new-workspace/activate`, `contents`). On an active workspace it does nothing and answers the workspace (`activate-again`,
    `sign-up/activate-active`).
70. The steps after it: `onboardingStatus` is worked out from user variables (`ONBOARDING_CONNECT_ACCOUNT_PENDING`, `_CREATE_PROFILE_PENDING`,
    `_INVITE_TEAM_PENDING`): SYNC_EMAIL, PROFILE_CREATION, INVITE_TEAM, COMPLETED. A step is done when its variable is deleted: by the skip, by writing the
    own name, by `SendInvitations` even with **no address** (`new-workspace/activated-read`, `step-skip-sync`, `step-profile`, `step-invite`). Steps done go on a
    list, and going back puts the last one's variable back; an automatic skip (`isAutoSkipped`) is not on the list. With nothing on it: "No previous
    onboarding step to go back to ..." (INTERNAL_SERVER_ERROR) (`step-back`, `step-skip-sync-again`, `step-back-end`, `step-back-first`).

### With verified addresses (`IS_EMAIL_VERIFICATION_REQUIRED`, off by default)

71. The sign-up works and answers a login token, but its exchange and every sign-in are refused, "Email is not verified" (EMAIL_NOT_VERIFIED)
    (`sign-up/verify-sign-up`, `verify-early-session`, `verify-early-sign-in`).
72. The token: `core.appToken`, EMAIL_VERIFICATION_TOKEN, stored as its hash, 60 minutes. The mail: "Welcome to Twenty: Please Confirm Your Email", link
    `/verify-email?emailVerificationToken=...&email=...`. A second one is refused within a minute (RATE_LIMIT_EXCEEDED), later it replaces the first
    (`sign-up/verify-resend`, `verify-resend-later`).
73. Following it answers a login token, sets `isEmailVerified` and deletes the token; again it is EMAIL_ALREADY_VERIFIED, a wrong one INVALID_TOKEN
    (`sign-up/verify`, `verify-again`, `verify-wrong`). `ResendEmailVerificationToken` tells a stranger whether an address is known: "Email already verified" against an
    INTERNAL_SERVER_ERROR (`verify-resend-verified`, `verify-resend-unknown`).
74. A change of address writes nothing but a token until the mail to the **new** address is followed: "Please confirm your updated email", the same
    link with the screen's path as `nextPath`; then the user changes, and the member by the same job as in rule 14 (`sign-up/verify-email-change`,
    `verify-email-change-done`: here the job failed, "Query read timeout"; in the run before it changed the member).

## 8. Not of this package, one call each on the plain build

| thing | answer | case |
|---|---|---|
| single sign-on: list, OpenID Connect, SAML | INTERNAL_SERVER_ERROR "Cannot read properties of undefined (reading 'headers')" | `not-here/sso-list`, `sso-oidc`, `sso-saml` |
| approved domains | the list is empty; `example.com` "must be a company domain" | `not-here/domains`, `domains-create` |
| billing | INTERNAL_SERVER_ERROR "No metadata for "BillingProductEntity" was found." | `not-here/billing-plans`, `billing-portal`, `billing-checkout` |
| two-factor sign-in | works: a pending method is made, a wrong code "Invalid OTP" | `not-here/two-factor-start`, `two-factor-verify` |
| the first-steps list | FORBIDDEN "Forbidden resource" | `not-here/getting-started` |
| the admin panel | answers a server administrator | `not-here/admin-panel` |

## Repeatability: one comparison against the earlier full run, not a pair of equal runs

The recordings are those of the run `pair1` of 2026-12-25 (07:26 to 10:21 UTC, 505 cases, nine phases in one go from the starting state). There is no second
run of the same tool. It was compared with the full run before it (`run2`, 04:12 to 06:20 UTC, 504 cases), which an earlier state of the tool wrote. That run
was kept only in its recorded form, with ids, times and secrets already replaced, so it could not be written again by the corrected tool; `identity-check.mjs
--earlier` makes those corrections that a finished recording allows on both sides (order of rows, `updatedAt` beside another field, the end of cookies, minutes, the
entries of the hidden role).

| | cases in both | equal | different | in one only |
|---|---|---|---|---|
| as recorded | 504 | 353 | 151 | 1 |
| after these corrections | 504 | 482 | 22 | 1 |

| the 22 (and the one) | cause |
|---|---|
| `roles`: assign, update-write, update-nothing, update-settings, assign-bare, assign-back, delete; `invitations`: role, role-back | the tool: a long list of differences is cut to ten and counted, and the earlier run counted the entries of the hidden role |
| `sessions`: list, revoke-others; `invitations`: remove-self | the tool: the end of a session made hours before was written as a date, now `<now + 180 days>` |
| `invitations`: remove, removed-read (new); `sign-up`: delete-account-read | the tool: these reads now wait until the session has left the cache (rule 39) |
| `keys`: who-webhook-create; `new-workspace`: delete-first | the rig: minute jobs of the worker wrote `workflowRun` and `inboxThread` meanwhile; now left out |
| `sign-up`: verify-email-change-done, delete-account | the rig, by its load: the worker's job that writes the member's address failed three times, "Query read timeout", and was given up (rule 14); and during the wait it filled its list of applications |
| `roles`: field-hidden, field-second, field-clear | the reference: `uneditableFields` and the restrictions of a role come in no fixed order |
| `profile`: number-format | the reference: one of two streams was told the row without the relation `inboxThreadParticipants` |

None of the 22 changes a rule but 14, which they add to. Between the two, two quiet windows and a load of 25 to 45 on the host made requests time out; the tool
repeats those ("Query read timeout") and records none.

## Running a phase again

`bash corpus/round/identity.sh <out name> <phase>` in a server tree (`./wt.sh runfree <tree> <label> bash corpus/round/identity.sh <out name> <phase>`) puts the
stack back to its starting state, about 5 minutes, and runs one phase or a list (`invitations,roles`). The starting state is
`stores/identity/baseline.dump` of the tree; a tree without one makes it from the stack **as it is then**, so the stack is left in its starting state.
The result is compared by `node corpus/tools/identity-check.mjs --recordings <out> --against <dir with the same phases>`.
`IDENTITY_KEEP=1` leaves the stack as the last run left it.

"Ada" is the person who joins in `invitations`. Run without it, the later phases take a seeded member (Oliver Cole) in her place, so to get the committed
recordings again a phase needs the ones before it. Run alone were `new-workspace` (`trial5`) and, in one run without `invitations`, `sessions` and `sign-up` (`alone`); of the
table the rest is read from the code. At times the first request or a write of a role takes minutes, while the server reads the permissions of a thousand members:

The run `alone` (`sessions,sign-up`, 10:22 to 10:41 UTC, the same tool) against the committed recordings: 86 cases in both, 73 equal, 13 different, all for the
missing phases or the rig: Oliver's address, id and the length of his password (`sessions`: reset-link, reset-link-no-workspace, reset-link-other-workspace,
reset-valid, reset, reset-sign-in-old, reset-sign-in-new); the settings `workspace` changes (impersonated-read, impersonate-forbid, impersonate-allow, `sign-up`:
verify-sign-up); the order and number of members in impersonated-read; the worker's list of applications (verify-email-change-done, whose job failed here
too); a time set back to before the start of the run (verify-resend-later, corrected since).

| phase | run | leaves behind (seen by the next only within one run or with `IDENTITY_KEEP=1`) |
|---|---|---|
| `profile` | alone | Jony's job title "Designer" and interface scale Large |
| `workspace` | alone | no logo, Google and Microsoft off, a new hash of the invite link, the assistant's look, instructions, data policy and mode, one embedding origin |
| `invitations` | `workspace,invitations` (settings shown in `currentUser` and in the link's answers) | Ada as a member, two open invitations, the users Ben and Dora soft-deleted |
| `roles` | `workspace,invitations,roles`; about an hour | Ada with the role Member; the 15 seeded object restrictions of the role Admin gone (`object-standard`) |
| `keys` | alone | two roles, four keys (one revoked), five webhooks |
| `sessions` | `workspace,invitations,sessions` | Ada with another password, all her sessions but the last revoked |
| `sign-up` | `workspace,invitations,sign-up` | the user Hugo soft-deleted; broken off in the middle: the verification of addresses still required, until the next restore |
| `not-here` | alone | a pending two-factor method, one origin that may use the microphone |
| `new-workspace` | alone; the counts of `delete-first` need all of them | both seeded workspaces deleted, "Orchard" in their place |

## 9. Open points

- **The sender of an invitation** is not to be seen: this mail driver prints an object. Source: "<first name> <last name> (via Twenty)" at the configured address.
- **The hidden roles.** Behind every membership the worker keeps a role "Individual role of ..." (`isSystemSideEffect`) with rules on rows for mail, calendar and inbox. It is
  written minutes later; the tool leaves these rows and their events out. An engine without those channels needs none of it.
- **The worker of the clone** runs out of memory (its limit is 1.5 GB) every few minutes under these runs and comes back by itself; mails and the member's
  address wait in the queue meanwhile. The tool waits for it.
- **`currentUser` and the hidden role**: `canReadSomeRecords` and `rowLevelRecordsPermissions` of `objectRecordsPermissions` move when that role is written; the
  recorded differences leave the two out.
- The worker also touches inbox threads after a workspace is deleted (seen in one run of three); the tool leaves `inboxThread` out.
- Not run: https cookies, a multi-workspace installation, sign-in by Google or Microsoft, `RESTRICTED` languages of mails (all are `en`), the limits on
  sign-in attempts and mails (seen only as the minute of rule 72), an invited person who already is a user of another workspace.
- The enforcement of a two-factor requirement was switched on and off, not lived through (`workspace/two-factor`).

## 10. Proposal: what each group reads and writes in our store (stage 2)

Today `AuthStore` holds users, memberships (member id, role id), sessions, login tokens, API keys, attempts and the mark, filled by an import
(`replace_identity`); roles, keys and webhooks are also state entities. Two decisions come first:

- **One owner a fact.** The role of a membership and of a key stays in `crm_auth_*` and is written there only; `getRoles` joins it. Role documents
  (rights, restrictions) stay state entities, because their events are metadata events.
- **The import must not undo writes.** Once a write of this package is on, `replace_identity` may run on an empty store only.

| group | reads | writes | new |
|---|---|---|---|
| preferences (6-12) | membership, role | the member's record, through the ordinary record write with its event; membership `locale` | the field `locale` |
| address, password (13, 14, 60-62) | user by e-mail | user `email`, `email_key`, `password_hash`, `verified`; sessions; the member's record in the **same** transaction (no worker) | `crm_auth_token` |
| workspace (16-27) | the workspace row | the workspace row, no event; `crm_auth_mark.public_workspace` follows from it | `crm_auth_workspace`: one document a workspace, moved out of the mark |
| invitations (30-37) | tokens by workspace and kind, user by e-mail | insert, replace, delete a token; on joining, in one transaction: user, membership with role, member record, user variables, token gone | `crm_auth_token`, `crm_auth_variable` |
| role of a member, removal (38, 39, 15) | memberships of the role Admin (the last one stays) | membership `role_id`; removal: membership and member gone, sessions revoked, user soft-deleted without another workspace | methods `set_role`, `remove_membership` |
| roles (40-50) | state entities | state entities `role`, `objectPermission`, `fieldPermission`, `rolePermissionFlag`; on delete also the memberships and keys of the role | nothing |
| keys (51-55) | `crm_auth_api_key` | name, end, `revoked_at`, `role_id` | our key keeps the hash of its secret; a token made later is a second secret of the same key: allow several hashes a key, or sign a JWT with the key's id. To be decided |
| webhooks (56, 57) | state entities | state entity `webhook` with its role; the secret has to be readable | nothing |
| sessions, impersonation (58, 59, 63, 64) | `sessions_of_user` | `revoke_session` with a reason; a session with `impersonator_membership` | two fields of the session; `revoke_other_sessions` |
| sign-up, new workspace (65-70) | count of live workspaces | user with the server flags, workspace, membership; the activation runs the engine's own seeding | the workspace's `status` |

`crm_auth_token`: `kind` (invitation, password reset, e-mail verification), `hash` unique, `user_id` or `email_key`, `workspace_id`, `expires_at`, `data` (role).
We keep the **hash** for all three; the reference keeps an invitation's token readable, which only its own sending again needs, and that makes a new token
anyway. `crm_auth_variable`: `user_id`, `workspace_id`, `key`, `value`. Every write above is one transaction with a guard on what it read (the last
administrator, the live token, the free address), as `apply_exchange` does it.

## 11. What the first stage needs

| write | rules |
|---|---|
| role of a member | 1, 2, 3, 38, 47, 49; the default role 26, 36 |
| a role and its restrictions | 1, 2, 3, 40 to 47, 49, 50 |
| invitation, joining | 1, 2, 3, 30 to 37; 26 (default role), 60 to 61 for the same kind of mail, 65 and 66 (sign-up stays closed), 70 (the variables of the first steps) |
| API key | 1, 2, 3, 47, 48, 51 to 54 |
| webhook | 1, 2, 3, 56, 57 |

To be refused by name at first:

- `DeleteCurrentWorkspace`, `SignUpInNewWorkspace`, `ActivateWorkspace` and `SignUp` on an empty installation (28, 29, 67 to 69): they make or end a whole workspace.
- `Impersonate`, `StopImpersonation` (63, 64) and `GeneratePlaygroundToken` (55): each needs a second kind of session or token.
- `SendInvitations` and `ResendWorkspaceInvitation` while no mail sender is configured; the public link, taking an invitation back and joining work without one.
- `IS_EMAIL_VERIFICATION_REQUIRED` on (71 to 74), and a change of address (13, 14) until user and member are written in one transaction.
- Of `UpdateWorkspace`: own domain (21), Google and Microsoft (22), the assistant, the days of the event logs (19, as the reference), a required two-factor sign-in.
- Rules on rows (40, as the reference), SSO, billing, approved domains, the admin panel (section 8).
- A language or a place to open records that does not exist (9): the reference takes them and breaks the member.
