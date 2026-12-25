# WP-078: files in the engine, the design

What the reference does: `docs/upstream/28-files-observed.md` (rules cited as R1 to R50). Asked: `collab/wp-078/handoffs/01`; answered by Gemini, Mistral and Meta
(31 findings, cited as F02-1 and so on); this is what was decided. A difference from the reference is marked **stricter** and goes into `docs/notes/files.md`.

## 1. What is stored
- **Bytes** lie in a directory of their own, `--files <dir>` (default: `<name>.files` beside the directory `crm-migrate` works on, never under it: an upgrade copies that
  directory whole, F02-3), as `<workspace id>/<first two hex>/<file id>`. No name, extension or other part of a request is ever in a path.
- **`crm_file`**, one row per file: id, workspace, folder, field (universal identifier), extension, declared size, size, type, sha256, `pending` (which upload won), state, `created_at`,
  `released_at` (F02-4).
- **`crm_file_owner`**, one row per place that names a file: a record's files field, a note's `files`, an address embedded in a note's text, a member's picture, the logo (F02-4, F03-3).
  Written in the batch that writes the record (`Store::apply`), by the importer and by `crm-migrate` too. A check (`eck-crm files check`) searches the records and compares: the search
  is the control, never the serving path.

## 2. States
`PENDING` (asked for) -> `UPLOADED` (completed, named by nothing yet: served as the reference does, R4; swept after 24 hours) -> `ATTACHED` (named) -> `RELEASED` (the last owner is gone).
- A **soft-deleted** record still names its files; only destroying it, or taking the file out of the field, removes the owner (F02-1, F03-2, F04-1). Destroying a parent removes the
  owners of the children the destroy takes with it, in the same transaction.
- `RELEASED`: 404 at once, a write that names it again is "File not found" (R45), the bytes go after 14 days. **Stricter** than R44, where a file emptied with `null` or left by a
  destroyed parent stays readable for ever.
- An absent `files` in a note is no change, `[]` takes them out (R32); `null` is first observed, then built (F02-12).
- Every change of state is a compare-and-set inside the record's transaction: of two records that claim one file the second gets R41's refusal (F02-2).

## 3. Upload
- `createFileUpload` checks R33 (kinds, caps of 1 GB, 10 MB and 3 MB, names, roles) and **reserves the declared size** in the workspace's quota; pending uploads are counted and capped (F02-5, F03-4).
- `PUT`: before any body parser; token of 900 seconds (R17); one stream per file at a time; `Content-Length` over the declared size refused at once, the count cut at one byte
  over (R35); the free space of the disk checked while streaming; idle and total time limits. Each `PUT` writes its own temporary file, hashes, `fsync`, and only then becomes the row's `pending` (a later one wins, R35).
- **Completion** under the row's lock: takes the bytes its row names, detects the type from the head (tables ported, R36 to R39), renames, `fsync` of the directory, then the row. After a crash between the two
  the completion runs again and finds the bytes in place by their hash; the sweep never touches final bytes of a row that is `PENDING` (F02-2, F03-1, F03-8, F04-2, F04-3).
- **SVG**: a real XML parser without entities or a doctype, bounded in size and depth, against an allow-list; anything to remove means refused by name (**stricter** than R40, which cleans).

## 4. Addresses and tokens
- Token: a keyed MAC over kind, workspace, file and expiry, separate key per purpose, a key ring in the store with a key id so that a key can be replaced with an overlap; constant-time compare; never logged (F02-7, F04-4).
- Files and notes: one day. Pictures (member, logo; not `person.avatarFile`, which is a files field): no expiry, as R18, since pages stay open for days; the row's state is asked on every request, so
  a removed picture is 404 at once, which the reference's is not.
- **Addresses in a note's text**: decided at the **save**, not at the read. An address found in the text becomes an owner row of the note if the writer may read the file through an owner that exists then (this
  keeps a copied note's images alive when the original is destroyed); otherwise it is stored without its token and never signed. A read signs exactly the note's rows: no search of rights on every read (F02-6, F04-5). **Stricter** than R31.

## 5. Serving
R16, R22 to R26 are tables to be ported row by row, with a test for every row (F04-8). The file is streamed, never read into memory; row state and the size on disk are checked before the first byte.
On every answer `nosniff` and `Referrer-Policy: no-referrer`; `Content-Security-Policy: default-src 'none'; sandbox` on svg, html, xml and every attachment; no `Access-Control-Allow-Origin: *` but the
configured origins (**stricter**); the query is left out of every log and recording (F02-10, F03-5). `isAttachmentPreviewEnabled` turns on with this (F02-4).

## 6. Import and upgrade
- The importer reads the addresses with the records, signs again per file when one has expired, and fetches with a client of its own: only the reference's origin and only `/file/(files-field|core-picture)/<uuid>`, no redirect, no total
  time limit but an idle one, streamed (F02-9, F04-6). An address elsewhere stays as it is and is never fetched. Soft-deleted records count. Size and type are checked, the hash is ours.
  What cannot be fetched is listed; without `--allow-missing-files` the import fails.
- `crm-migrate` carries `crm_file`, the owners and the key ring, checks the owners against the migrated records, and forbids the sweep until the old store is given up.

## 7. Left to others
WP-096: the sweeps as tasks, and the backup (stop the sweep, copy the store, copy the files, start the sweep). WP-081: REST signs by the same function. WP-074: `imageUrl` in search results. Refused by name:
the deprecated multipart mutations (R43), `/public-assets` and `/files/application-registrations` (R27; with WP-094).
