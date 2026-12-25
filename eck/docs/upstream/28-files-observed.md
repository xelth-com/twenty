# What the reference does with files: observed (WP-078, stage 1)

Facts about stock Twenty v2.74.0, read from runs of `eck/corpus/tools/files-observe.mjs` and of its own page in a browser (`files-browser.mjs`) against the clone on
port 3700. Nothing here is a design; section 10 lists what the engine stage has to decide.

**Recordings**: `eck/contract/v2.74.0/files/<part>/<case>.json`, cited below as `part/case`. Each holds its steps (request, status, headers, whole answer), and for a write its
`effect`: the rows of `core.file`, the files and empty folders of the server's storage, and the stored value of the record, before and after, compared. `effectLater` is what a
job of the worker changed after that. `tokens` says what each token in the case claims; `names` says what an id is. Tokens are cut out and their length kept
(`<redacted:jwt:444 characters>`), a cookie is only named. The uploaded bytes are described by length and sha256.

**Marks**: a rule without a mark is shown by the case it cites. **[source]** is read from upstream's code and was not seen in a run.

**The reference**: `STORAGE_TYPE=local`, one workspace mode (`IS_MULTIWORKSPACE_ENABLED` false), production mode, own address `http://localhost:3700`.

## 1. The three calls every upload is made of

1. **`createFileUpload`** on `/metadata` with `filename`, `size`, `fileFolder` and, for a files or rich text field, `fieldMetadataId` answers `fileId`, `uploadUrl`, `contentType`
   (always `application/octet-stream`) and `expiresAt`, 900 seconds later (`attachment/create-upload`, `expiry/upload-address`). It writes a `core.file` row with `status` `PENDING`, the declared size, `mimeType` `application/octet-stream`,
   `settings` `{"toDelete": false, "isTemporaryFile": true}` and the final path; nothing is on the disk yet.
2. **`PUT <uploadUrl>`** sends the raw bytes, no form, `content-type: application/octet-stream`. No session is needed, the token in the address is enough. Answer: 204 without a body (`attachment/put-bytes`). The row does not change; the bytes
   lie under `.pending` (rule 9).
3. **The completion** on `/metadata`, `($fileId: String!)`, answers `id path size createdAt url`; `url` is a readable address with a token. The row becomes `UPLOADED` with the type found in the bytes, and the file moves to its final
   path (`attachment/complete`). Three mutations, by folder:

   | Folder | Completion | Temporary after it |
   |---|---|---|
   | `FilesField` (files and rich text fields) | `completeFileUpload` | yes, until a record holds the file |
   | `CorePicture`, profile picture | `completeWorkspaceMemberProfilePictureUpload` | no (`profile-picture/upload`) |
   | `CorePicture`, workspace logo | `completeWorkspaceLogoUpload` | no, and the logo is set by it (`logo/upload`) |

4. The file is readable as soon as it is completed, before anything points to it (`attachment/get-before-attaching`).
5. **What follows the completion**, per upload:

   | Upload | Field given to `createFileUpload` | The call after the completion | Case |
   |---|---|---|---|
   | profile picture | none | `UpdateWorkspaceMemberSettings` with `avatarUrl` = the address without its query | `profile-picture/set` |
   | workspace logo | none | none, the completion writes `workspace.logoFileId` | `logo/upload` |
   | attachment | `attachment.file` | `CreateOneAttachment` with `file: [{fileId, label}]`, `name`, `target<Object>Id` | `attachment/create-attachment` |
   | FILES field | that field | `UpdateOne<Object>` with the whole list `[{fileId, label}]` | `files-field/add-first`, `add-second` |
   | picture of a person | `person.avatarFile` | `UpdateOnePerson` with `avatarFile: [{fileId, label}]` | `person-avatar/set` |
   | image in a note | `note.bodyV2` | `UpdateOneNote` with the document and `files` (rule 32) | `rich-text/paste-image` |

6. The API key can do all of it for an attachment (`attachment/by-api-key`), and can upload a picture (`limits/callers`).

## 2. What the page really sends

7. The stock page (v2.74.0, headless Chromium, signed in as tim@apple.dev), per upload. In every upload its own three calls are as in section 1, with the same variables; it adds `__typename` to each selection. **It sends no multipart form anywhere.**

   | Upload | Requests, in order | Where the document read from source differed | Case |
   |---|---|---|---|
   | profile picture | `CreateFileUpload`, `PUT`, `CompleteWorkspaceMemberProfilePictureUpload`, `UpdateWorkspaceMemberSettings`, `GET` of the picture | nothing: the address goes back without its query | `browser/profile-picture` |
   | its removal | `UpdateWorkspaceMemberSettings` with `avatarUrl: null` | nothing | `browser/profile-picture-removed` |
   | logo | `CreateFileUpload`, `PUT`, `CompleteWorkspaceLogoUpload`, `GET` | nothing: no fourth call | `browser/logo` |
   | its removal | `UpdateWorkspace` with `logo: null` | selects the whole workspace, not `id logo` | `browser/logo-removed` |
   | attachment on a person | `CreateFileUpload`, `PUT`, `CompleteFileUpload`, `CreateOneAttachment`, `GET` | **the page makes the `id` of the attachment itself** and sends it; it sends no `fileCategory`, so `OTHER` is stored for a png | `browser/attachment` |
   | picture of a person | `CreateFileUpload`, `PUT`, `CompleteFileUpload`, `UpdateOnePerson`, `GET` | nothing in the calls; it reads the person again beside them | `browser/person-avatar` |
   | FILES field | `CreateFileUpload`, `PUT`, `CompleteFileUpload`, `UpdateOneEckProbe` | nothing; the timeline and the record are read again | `browser/files-field` |
   | image pasted into a note | `CreateFileUpload`, `PUT`, **`UpdateOneNote` without the image**, `CompleteFileUpload`, `GET`, `UpdateOneNote` with the image and `files` | **the note is saved once while the upload still runs**, without the image and without `files` (seen once, on a note that had been made with markdown only; whether every paste does it is not known). The image node is `{src, alt, title: null, width: null, height: null, align: "left", fileId: null, href: ""}`: it has `height`, and its `fileId` is null, where our document had none and the id. `attrs` of the document comes after `content` | `browser/rich-text` |

8. **How it sends them.** The API calls carry the cookie `twenty-session` with `x-twenty-session-cookie: 1`, no `authorization`; `content-type: application/json`, `accept: application/graphql-response+json,application/json;q=0.9`, `x-locale`, `x-app-version`. The `PUT` is a `fetch` with
   `content-type: application/octet-stream`, `accept: */*`, a `content-length`, and nothing of the above but the cookies (same origin). The pictures are fetched by `<img>`, with the signed address and nothing more (`browser/*`). Chromium reports the 204 of the `PUT` as `net::ERR_ABORTED` after its status,
   since the page never reads the empty body. Where a request in the recordings names no cookie, the browser had not yet told its final headers.

## 3. What is stored

9. **Layout** below the storage root: `<workspace id>/<universal identifier of an application>/<folder>/...` (`attachment/complete`, `files-field/add-first`, `profile-picture/upload`):

   | What | Path |
   |---|---|
   | files and rich text fields | `files-field/<universal identifier of the field>/<file id>.<extension>` |
   | profile pictures, logo | `core-picture/<file id>.<extension>`, under the custom application |
   | before the completion | `<folder>/.pending/<file id>/<rest of the final path>` |

   The application is that of the field: a standard field's files lie under the standard application, a custom field's under the workspace's own. The empty folder below `.pending` stays behind after every completion.
10. **The name of the file is not in the path**: only its extension is, as written (`a.TXT` gives `.TXT`, `a.tar.gz` gives `.gz`, `limits/names`). The name lives as `label` in the record, and an attachment has it again in `name`.
11. **The value of a FILES field** is JSON, `[{"label", "fileId", "extension"}]`; the server adds `extension` with the dot (`attachment/create-attachment`). The seed's rows have it without the dot (`reads/seeded`). An attachment made without
    `fileCategory` gets `OTHER`, whatever the type, and `fullPath` `""`.
12. **Attaching** turns `isTemporaryFile` to false (`attachment/create-attachment`). Another label or another order changes nothing but the record (`files-field/rename`).
13. `size` and `mimeType` of the row are those of the stored bytes. `contentSha256` stays null on this way; only the deprecated form uploads fill it (`multipart/files-field`, `multipart/picture`).
14. A member's picture is the text `avatarUrl`; the logo is `workspace.logoFileId`, and the older text column `workspace.logo` keeps what it had (`profile-picture/set`, `logo/upload`). `userWorkspace.defaultAvatarFileId` was not touched.
15. The timeline keeps the change of a files field as `diff` with the stored values, no address (`files-field/timeline`).

## 4. The address of a file

16. `<SERVER_URL>/file/<folder>/<file id>?token=<token>`, folder `files-field` or `core-picture`. It is made at every read, by GraphQL and REST alike: `url` beside each entry of a files field (`files-field/read`, `reads/rest`), `avatarUrl` of a member
    (`profile-picture/read`), `logo` of `currentWorkspace` and of `getPublicWorkspaceDataById`, the latter without a session (`logo/read`), `imageUrl` of a search result (`person-avatar/read`), and the addresses in a rich text (section 6). Every file of a
    list and every read gets a token of its own (`serve/signed-twice`).
17. **The token** is a JWT (ES256, 444 characters here) that claims `type` `FILE`, `workspaceId`, `fileId` and `sub` (the workspace again): no user, no session, no record, no folder. It lives 86,400 seconds (`serve/signed-twice`, `tokens`). The
    upload's token has the same claims, `type` `FILE_UPLOAD`, and lives 900 seconds.
18. **[source]** The expiry of a token is not checked for `core-picture` (and `email-image`), so the address of a picture works for ever. For the other folders an expired token is a token that does not fit: 403.
19. **The stored member address is served signed only if it is one of a core picture**. Any other text reads as `""` (`profile-picture/set-foreign-address`). `avatarUrl` is stored as sent, a token included (`profile-picture/set-with-token`).
20. The logo of the seed, an address elsewhere in `workspace.logo`, is given by `getPublicWorkspaceDataById` and is `""` in `currentWorkspace` (`logo/before`).
21. **All six callers get an address** for a record they may read: admin, member, guest, the object-restricted user, the impersonate-only user, the API key (`reads/as-*`).

    A files field can be filtered as text (`like` over the stored JSON), by `is: NULL`, and ordered by (`reads/filters`).

## 5. `GET` of an address

22. **The token alone decides.** Without a session 200; a signed-in caller's own rights are not asked (`serve/valid`, `serve/callers`); after the reader has signed out the address still works (`serve/signed-out`).
23. What a request gets:

    | Request | Answer | Case |
    |---|---|---|
    | valid | 200 | `serve/valid` |
    | no token, an empty one; with a session cookie, a bearer token or the API key instead | 403 `{"message":"Forbidden resource","error":"Forbidden","statusCode":403}` | `serve/no-token` |
    | nonsense, a changed payload, the token of another file, an access token, an upload token on another file, `token` twice | 403, the same | `serve/bad-token` |
    | an upload token on its own pending file | 404 | `serve/bad-token` |
    | another folder that exists | 404 `{"statusCode":404,"error":"Error","messages":["File not found"],"code":"FILE_NOT_FOUND"}` | `serve/paths` |
    | a folder that does not exist, `Files-Field`, the id in capitals, with an extension, no uuid, climbing (`..%2F`) | 403 | `serve/paths` |
    | more in the query, a slash at the end | 200 | `serve/paths` |
    | a name behind the id, the folder alone, `POST` | 404 `Cannot GET ...`, `Cannot POST ...` | `serve/paths`, `serve/valid` |
    | the file of another workspace with a token of ours | 403 | `serve/other-workspace` |
    | the file is deleted | 404, as above | `deletion/field-remove-one` |
24. **Headers of a 200**: `content-type` of the row; `content-disposition` `inline` or `attachment`, without a name; `cache-control: private, max-age=86400, immutable`; `x-content-type-options: nosniff`; `accept-ranges: bytes`; `vary: Origin`,
    `access-control-allow-origin: *`; chunked, **no `content-length`, no `etag`, no `last-modified`** (`serve/valid`). `If-Modified-Since` and `If-None-Match` are ignored, nothing is compressed (`serve/conditional`). `HEAD` answers the same headers.
25. **`inline`** were png, txt and pdf; **`attachment`** html, svg, zip, csv, json, md, js, docx (served as `application/zip`) and an unknown kind (`application/octet-stream`) (`serve/content-types`). **[source]** The list of `inline`: jpeg, png, gif, webp, avif, bmp, tiff,
    x-icon, pdf, text/plain, audio mpeg wav ogg, video mp4 webm ogg.
26. **Ranges** (`serve/ranges`): one range `a-b`, `a-` or `-n` is 206 with `content-range` and `content-length`, an end past the file is cut. A start past the file and `bytes=-0` are 416 "Requested range not satisfiable" with `content-range: bytes */<size>`. Several ranges, a
    reversed or malformed one and another unit are ignored: 200 with everything. `HEAD` with a range is 206.
27. **Files without a token**: `/public-assets/<workspace>/<application id>/<path>` and `/files/application-registrations/<id>/<path>`, `cache-control: public, max-age=3600`, no `accept-ranges`, 404 as in rule 23 (`serve/public-asset`).

## 6. Files in a rich text

28. The body of a note has a list `files` of the same shape beside `tiptap`, `markdown` and `blocknote`; a file for it is uploaded for the field `note.bodyV2` (`rich-text/paste-image`).
29. **At every read** the `src` of an image and the `url` of a file node in `tiptap` get a new token if they point to `/file/files-field/<id>`; `files[].url` too. The addresses inside `markdown` get none (`rich-text/read`, `rich-text/file-node`).
30. **The server does not take a token out of a text it is given**: it is stored in `tiptap` and in `markdown`, and read again from `markdown` as it was (`rich-text/save-with-token`). The page takes them out itself before it saves.
31. **An address in the text is signed whatever file it names**: a document that names a file never given to this note gets a valid address for it, and a file elsewhere stays as it is (`rich-text/foreign-image`). Who may write a note and knows a file id reads the file.
32. A file is bound to the note by `files`, not by the text. One that is only in the text stays temporary, and its address works (`rich-text/unlisted`). Taking the image out of the text without sending `files` leaves the file as it is
    (`rich-text/image-removed-from-text`); `files: []` removes it (`rich-text/files-emptied`).

## 7. Limits and refusals

A refused mutation is HTTP 200 with `errors[0]` (400 only if the document itself does not fit the schema, as an unknown `fileFolder`, `limits/folders`); code and subcode are `extensions.code` and `extensions.subCode`, the last column is `userFriendlyMessage`.

33. **Asking for an upload**:

    | Tried | Code / subcode | Message | For the user | Case |
    |---|---|---|---|---|
    | 0, -1, 1.5 bytes, one byte over a gigabyte | `BAD_USER_INPUT` / `FILE_TOO_LARGE` | "Invalid file size 0 (max 1073741824 bytes)" | "The file is empty or exceeds the maximum allowed size." | `limits/sizes` |
    | a picture over 10 MB | same | "Invalid file size 10485761 (max 10485760 bytes)" | same | `limits/sizes` |
    | an svg over 3 MB | same | "SVG cannot be sanitized: declared size 3145729 exceeds the 3145728 byte limit" | "This SVG is too large to be processed." | `limits/sizes` |
    | no extension: `""`, `no-extension`, `a.`, `a.../b` | `BAD_USER_INPUT` / `INVALID_FILE_PATH` | "Filename must have an extension" | "Invalid file path." | `limits/names` |
    | an odd extension: `a.t%t`, `a.t t`, `a.ä` | same | "A path segment contains invalid characters. Only alphanumeric, dots, dashes and underscores are allowed" | same | `limits/names` |
    | an extension of 300 characters | same | "A path segment exceeds the maximum length of 255 characters" | same | `limits/names` |
    | `FilesField` without a field | `BAD_USER_INPUT` / `BAD_REQUEST` | "fieldMetadataId or fieldMetadataUniversalIdentifier must be provided" | the same words | `limits/fields` |
    | a field of another type | same | "Field <universal identifier> of type TEXT does not hold files" | "Files cannot be uploaded to this field." | `limits/fields` |
    | a field that does not exist | `INTERNAL_SERVER_ERROR` | "Could not find any entity of type "FieldMetadataEntity" matching: ..." | "An error occurred." | `limits/fields` |
    | no uuid for a field | `INTERNAL_SERVER_ERROR` | "invalid input syntax for type uuid: "nothing"" | same | `limits/fields` |
    | a folder of the server (`Source`, `PublicAsset`, `RecordExport`, ...) | `BAD_USER_INPUT` / `BAD_REQUEST` | "Direct upload is not supported for file folder source" | "Direct upload is not supported for this file type." | `limits/folders` |
    | guest, impersonate-only | `FORBIDDEN` / `PERMISSION_DENIED` | "Entity performing the request does not have permission" | "User does not have permission." | `limits/callers` |
    | no session | `UNAUTHENTICATED` / `UNAUTHENTICATED` | "Missing authentication token" | "You must be authenticated to perform this action." | `limits/callers` |

34. **Every other name is accepted**, since only its extension is used: spaces, umlauts, an emoji, quotes, a slash, `../../etc/passwd.txt`, `..\..\x.txt`, a null byte, a line break, 300 characters, `.png` (`limits/names`). No name escapes the folder.
35. **Sending the bytes** (`limits/put`):

    | Tried | Answer |
    |---|---|
    | more than declared | 413 `{"statusCode":413,"error":"Error","messages":["Upload exceeds declared size of 52 bytes"],"code":"FILE_TOO_LARGE"}` |
    | fewer, or none | 400 "Uploaded 51 bytes but 52 were declared", `FILE_SIZE_MISMATCH` |
    | no token, nonsense, the token of another upload | 403 "Forbidden resource" |
    | after the completion | 400 "File <id> is not awaiting an upload", `BAD_REQUEST` |
    | `POST` | 404 "Cannot POST ..." |
    | `content-type: text/plain` | 400 "Uploaded 0 bytes but 52 were declared": the server's text parser has eaten the body |
    | `content-type: application/json` | 400 "Unexpected token 'g', ... is not valid JSON" |
    | no content type; chunked without a length | 204 |
    | a second time before the completion | 204, the later bytes count |

36. **Completing** (`limits/complete`, `limits/content`, `limits/picture-kinds`):

    | Tried | Code / subcode | Message | For the user |
    |---|---|---|---|
    | before the bytes | `BAD_USER_INPUT` / `FILE_NOT_UPLOADED` | "File "files-field/...txt" has not been uploaded to storage yet." | "The file has not been uploaded yet. Please upload it before confirming." |
    | bytes of no known kind under a known extension (`text-in.png`, `text-in.pdf`) | `BAD_USER_INPUT` / `INVALID_EXTENSION` | "File content does not match its extension. The file has extension 'png' (expected mime type: image/png), but the file content could not be detected as this type. The file may be corrupted, have the wrong extension, or be a security risk." | "The file extension doesn't match the file content. Please check that your file is not corrupted and has the correct extension." |
    | a picture that is txt, pdf or bmp | `BAD_USER_INPUT` / `BAD_REQUEST` | "MIME type text/plain is not allowed in file folder core-picture" | "This file format is not supported." |
    | a picture by `completeFileUpload` | same | "File <id> in folder core-picture is completed by its dedicated mutation" | "This file must be completed with its dedicated mutation." |
    | a file already held by a record; a picture twice | same | "File <id> is not awaiting an upload confirmation" | "This file upload has already been finalized." |
    | no such file; a files field's file by the picture's mutation | `NOT_FOUND` / `FILE_NOT_FOUND` | "File not found: <id>" | "File not found." |
    | no uuid | `INTERNAL_SERVER_ERROR` | "invalid input syntax for type uuid: "nothing"" | "An error occurred." |
    | the logo, by member, guest or impersonate-only | `FORBIDDEN` / `PERMISSION_DENIED` | as in rule 33 | |

    After a refusal of the content the row stays `PENDING` and the bytes stay under `.pending`.
37. **Twice is allowed while the file is temporary**: the same answer with a new token (`limits/complete`). The current logo may be completed again (`logo/complete-again`). Another member may complete an upload he did not start (`limits/complete`).
38. **A known kind of content wins over the extension**: a png named `.txt` or `.jpg` is stored as `image/png`, a zip named `.pdf` as `application/zip`, and the path keeps the wrong extension. HTML in a `.txt` is `text/plain` (`limits/content`).
39. **Pictures** may be png, gif and svg; **[source]** jpeg and webp too (`limits/picture-kinds`). A picture of exactly 10,485,760 bytes is accepted (`limits/picture-of-ten-megabytes`).
40. **An svg is cleaned at the completion**: `<script>`, `onclick` and the `javascript:` address are gone, an image elsewhere stays, the row has the new size (`limits/svg-cleaned`).
41. **Writing a files field** (`limits/attach`); the code is `BAD_USER_INPUT`. "Invalid value", "Max number" and "It should be" have the subcode `INVALID_ARGS_DATA`, the others none:

    | Tried | Message |
    |---|---|
    | a file uploaded for another field | "File <id> was not uploaded for this field" |
    | an upload not completed | "File <id> upload has not been completed" |
    | no such file, or one that was removed from a record | "File not found: <id>" (also `deletion/field-put-back`) |
    | one file twice | "File <id> is listed more than once in the request" |
    | a file another record holds | "File <id> is already associated with a permanent files field" (also `deletion/duplicate`) |
    | without `label` | "Invalid value "..." for FILES field "fFiles" - 0.label: Invalid input: expected string, received undefined" |
    | with `extension` or another key | "... - 0: Unrecognized key: "extension"" |
    | more files than the field allows | "Max number of files is 5 for field "fFiles"" |
    | a text | "Invalid value "'a.txt'" for FILES field "fFiles" - It should be an array of objects with "fileId" and "label" properties." |
    | one new file for two records in one `updateMany` | "Cannot update multiple records with files field at once"; `[]` for two records is accepted |
    | two files where the field takes one | "Max number of files is 1 for field "file"" |
42. **An upload never completed** keeps its `PENDING` row and its bytes. After 900 seconds its address answers 403 like a wrong token, and the completion says `FILE_NOT_UPLOADED` for ever (`expiry/upload-address`).
    **[source]** An hourly job removes rows, and their bytes, that have been `PENDING` for more than a day. A completed file that no record ever held is not touched: that job looks for `settings.expiresAt`, and these rows have none.
43. **The older mutations with the bytes in the request** are still there, marked deprecated: `uploadWorkspaceMemberProfilePicture`, `uploadFilesFieldFileByUniversalIdentifier`, `uploadWorkspaceLogo`. They take the usual GraphQL form (parts `operations`, `map`, `0`); the first two were called. Over 5 MB:
    `INTERNAL_SERVER_ERROR` "Stream exceeds maximum allowed size of 5242880 bytes". The picture's one does not check the type: a text became a core picture (`multipart/*`).

## 8. Deletion

44. What happens to the file:

    | What is done | The file | Case |
    |---|---|---|
    | attachment or record deleted (soft), restored | stays, its address works | `deletion/attachment-delete`, `attachment-restore`, `record-delete` |
    | attachment, record or note destroyed | the worker removes the bytes and the row: gone at the first look for the attachment, within the eight seconds waited for the others | `deletion/attachment-destroy`, `record-delete`, `note-destroy` |
    | **a person destroyed that has attachments** | the attachment rows go with the person, **the files and their rows stay and can still be read**; nothing had removed them 50 minutes later | `deletion/person-destroy`, `state/left` |
    | one file taken out of a list that keeps others | the row gets `deletedAt`, the address is 404 at once, the bytes stay; no job removes them within 30 seconds | `deletion/field-remove-one` |
    | **a files field set to `null` or `[]`** | `[]` is stored as null; **the row is not touched, the file can still be read and nothing removes it**, not even destroying the record | `deletion/field-null`, `person-avatar/remove`, `deletion/record-with-removed-files` |
    | `files: []` of a rich text | stored as `[]`; the row gets `deletedAt`, the bytes stay | `rich-text/files-emptied` |
    | profile picture replaced, removed, or set to an address elsewhere | the old picture is removed at once, bytes and row | `profile-picture/replace`, `remove`, `set-foreign-address` |
    | logo replaced or removed | the same. Removing also empties the older column `workspace.logo` | `logo/replace`, `logo/remove` |
    | member removed from the workspace | the picture is removed at once; the user, who had no other workspace, gets `deletedAt` | `member/removed` |
    | a picture completed and never used | stays: its row is not temporary | `profile-picture/upload` **[source]** for "nothing collects it" |
45. A removed file cannot come back: writing it into a list again is "File not found" (`deletion/field-put-back`).
46. The empty folders below `.pending` are never removed (every `effect.storage`).

## 9. Pictures that are no uploads

47. **The logo of a company** is `https://twenty-icons.com/<host of domainName.primaryLinkUrl>`, computed, stored nowhere: the search answers it as `imageUrl` (`icons/seeded-company`), the page computes it itself. No file is made (`icons/no-file`).
48. The host is the stored one: writing the company makes `HTTP://WWW.Eck-Files-D.Example:8080/` into `eck-files-d.example` (scheme, `www.`, port, path and capitals go, a subdomain stays). Without a domain `imageUrl` is `""`. A text that is no domain is refused, ""not a domain" is not a domain
    name, for domain-typed links field "domainName.primaryLinkUrl"" (`icons/forms-of-a-domain`).
49. The browser of the user fetches it, not the server: opening the list of companies made 60 requests to `twenty-icons.com`, without cookies, with the reference's address as `Referer` (`browser/company-icons`). **[source]** The page asks for it only if `allowRequestsToTwentyIcons` in `/client-config` is true (it is here, `icons/seeded-company`); the search does the same with the server's `ALLOW_REQUESTS_TO_TWENTY_ICONS`. A new workspace takes its first logo from the same
    place, by the domain of the founder's e-mail address, and keeps it as a core picture.
50. The picture of a person is the first entry of `avatarFile`, an upload (`person-avatar/read`). Without one the answer is `""` and the page draws the initials.

## 10. What the engine stage needs to decide

- **Where the bytes live**: the reference's layout hangs on the universal identifiers of the application and the field; a store that is to take over a copy of its folder has to read this layout, a new one need not write it.
- **What a token is bound to**: here to file and workspace only, for a day, and for pictures without an end. An address given to one reader is good for everybody, and survives sign-out and the loss of the right to read. Whether our address may be narrower without the page noticing.
- **An address in a text is signed whatever it names** (rule 31), and a token in `markdown` is kept (rule 30). Same or stricter.
- **What is removed after a delete**: whether to repeat the files the reference forgets (a person's attachments, `null` and `[]`, a removed entry's bytes, unused pictures) or to remove them, and after how long.
- **The PUT**: the raw body must be taken before any body parser, with the declared size as the limit while it streams (up to 1 GB). The odd answers for `text/plain` and JSON bodies are accidents of the parser.
- **Type detection and the svg cleaner**: which kinds must be recognised, and what the cleaned svg has to look like byte by byte (size and sha are visible).
- **The deprecated form mutations**: the page of v2.74.0 used none of them (rule 7).
- **The empty save of a note while an upload runs** (rule 7) must not remove the files the note has: `files` is absent there, not `[]`.
- **`twenty-icons.com`**: every user's browser asks it, which tells that host the domains of the customers.

## 11. What could not be observed

- **An expired token of a file**: it lives a day. From source: rule 18. The expired token of an upload was observed (`expiry/upload-address`).
- **A reader of the second workspace**: the reference runs in one workspace mode and refuses to enter YCombinator from either address, "Token is not valid for this workspace" (`serve/other-workspace`). So a token of the other workspace was never held; that a token is bound to its workspace is read from its
  claims and from source.
- **The hourly job for abandoned uploads**: its age limit is a day. The `PENDING` rows left on 3700 (section 12) show it to whoever looks after that.
- **A file of a gigabyte**: only the refusal one byte above it was asked for.
- **S3 storage**: this reference stores on its disk. **[source]** With `STORAGE_S3_PRESIGNED_URL_ENABLED` (off by default) addresses may be presigned ones of the bucket.
- **Bytes that arrived in time and are completed after the 900 seconds**: not tried. The completion asks for a session, not for the token.
- **Uploads for e-mails, AI chat, workflows and application packages** (folders `EmailAttachment`, `EmailImage`, `AgentChat`, `Workflow`, `AppTarball`): not in the scope of this stage, and what is completed there cannot be removed again.
- **A new workspace's logo** (`createNewWorkspaceLogoUpload`): needs a second workspace to be founded.

## 12. Run it again, and what it leaves

On the server, `~/eck-build`, one job at a time; `<tree>` is a tree of `wt.sh`, `<out>` a directory name under its `out/`:

```bash
./wt.sh runfree <tree> <label> bash corpus/round/files.sh <part>[,<part>] <out>        # or: all
./wt.sh runfree <tree> <label> bash corpus/round/files-browser.sh <out> [--only <upload>[,<upload>]]
node eck/corpus/tools/files-observe.mjs --compare <out 1> <out 2>
```

- **Parts**: `ready`, `attachment`, `files-field`, `person-avatar`, `profile-picture`, `logo`, `rich-text`, `serve`, `reads`, `limits`, `multipart`, `deletion`, `member`, `icons`, `expiry` (waits 15 minutes), `state` (reads only). `all` skips the parts that `<out>/.done` names; a part named by itself runs again.
  Uploads of the browser: `profile-picture`, `logo`, `attachment`, `person-avatar`, `files-field`, `rich-text`, `company-icons`.
- **No part needs what another one left.** Each makes its own records, named `eck-files ...`, and removes those of an earlier run first. Within a part the cases build on each other in the order they are printed. Three cases read what the seed has: `reads/seeded`, `icons/seeded-company`, `rich-text/foreign-image`; `serve/other-workspace` and `serve/public-asset` read
  the seeded file of YCombinator and the assets of installed applications.
- `ready` asks only whether the reference answers a record call. When its cache is cold on a busy machine every record call ends in "Query read timeout"; the tool waits, it never records that as an observation.
- `files-browser.sh` refuses to start with less than 6000 MB available and ends after ten minutes.
- **What the recordings are from**: one run of each part; `limits` and `icons` are from the second run. `attachment`, `serve`, `reads` and `limits` were run twice and agree but for ids, times and the order of keys in one REST answer. `files-field`, `person-avatar`, `profile-picture`, `logo`, `rich-text`, `multipart`, `deletion`, `member` and `expiry` ran once to the end.

**What a run changes and puts back**: Jane's picture and the logo of Apple (`logo/put-back`); the browser run changes Tim's picture and the logo, and puts both back.

**What is on 3700 after these runs** (`state/left`; it also counts what was there before):

- rows of `core.file` with their bytes on the disk that no call can remove: `1c397fb4`, `441d5197`, `cf8d3460`, `35460b9e` (lists emptied with `[]` or `null`), `0d997b66`, `58b880b6` (attachments of a destroyed person, the second from the browser run); and with `deletedAt` `d85f8962`, `b5b2bcd3`, `ed09805b`;
- 15 `PENDING` rows, 14 of them with bytes below `.pending`: uploads whose content was refused, and `9813304d` from `expiry`. From source the hourly job takes them a day after they were made;
- 156 empty folders below `.pending`, a soft-deleted user `14a36fb5`, 73 timeline rows whose records are destroyed;
- no records, no pictures: `logo`, `logoFileId` and every `avatarUrl` are as before.

A run of all parts adds seven such permanent rows and eight `PENDING` ones, a run of the browser's `attachment` one more. (`441d5197` is from a first run of `limits`, whose recordings the second replaced.) Not from these runs, found before the first write: 7 temporary and 3 soft-deleted files of 5 bytes, and 76 empty folders.
