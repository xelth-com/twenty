# Decision: how the Rust engine keeps and serves files (WP-078, stage 2)

## Context
`eck/` replaces the Node backend of a CRM (upstream release v2.74.0) with one Rust service and an embedded SurrealDB store. The stock frontend stays
untouched. What the reference does with files was recorded: `eck/docs/upstream/28-files-observed.md` (50 rules; read sections 1, 3 to 6, 8). No engine code
exists yet: today a files field that holds a value is refused by name. Existing code to build on or to copy the care of:
`eck/crates/crm-gateway/src/files.rs` (static files, strict paths), `eck/crates/crm-auth` (secrets, tokens), `eck/crates/crm-migrate` (replaces the store's
directory on an upgrade), `eck/crates/crm-import` (reads a reference once), `eck/crates/crm-exec/src/write.rs` (record writes).
House rules: an answer equals the reference's or is refused by name; a deliberate difference is allowed when it is written down and is stricter.

## Proposal, to be attacked
1. **Bytes**: one directory beside the store, never inside it (an upgrade swaps the store), `files/<workspace id>/<two hex>/<file id>`; no part of a request, no
   name and no extension in a path. Upload streams to `pending/<file id>.<random>`, counts and hashes on the way, `fsync`, then `rename` at the completion. The
   file's row (id, workspace, field, size, type, sha256, state) is in the database. Order: bytes in place first, then the row turns `UPLOADED`; a record write that
   names a file and turns it permanent is one transaction with the record. A crash leaves at worst bytes without a row, which a sweep takes.
2. **Addresses**: a token of our own over (workspace, file, kind, expiry), signed with a secret of the store, one day, bound to nothing else, as the reference's
   (rules 16, 17, 22). Pictures (member, logo, person): the reference's never expire (rule 18, read from source only). Proposal: they do expire here too, since every read signs anew;
   the frontend stores a member's address without its token (rule 5).
3. **Addresses inside a note's text**: the reference signs any file address it finds, so whoever may write a note and knows a file id reads the file (rule 31).
   Proposal: sign only a file that the note's own `files` holds, or one this caller may read through another record that names it; leave any other address unsigned.
4. **Removal**: in the reference `null` in a files field, or destroying a parent record, leaves the file for ever, and its old address works (rule 44).
   Proposal: a file no record names any more stops being served at once and its bytes go later, with a sweep that keeps them 14 days for a mistake.
5. **Import**: the importer brings records but no bytes. Proposal: it fetches every file that a record, a member or the workspace names, through the reference's signed
   addresses, checks size and type, writes them beside the new store, and the import report lists what it could not fetch; an import with missing files needs an explicit flag to be accepted.
6. **Upload**: `PUT` with up to 1 GB raw, streamed, never in memory; bound to the declared size; a quota for the workspace and a floor of free disk space, both refused by name.
7. **SVG**: the reference cleans an svg with DOMPurify in jsdom at the completion (rule 40). Proposal: accept only an svg that our strict allow-list parser finds nothing to remove from, stored as
   sent; refuse any other by name; serve every svg as `attachment` with `nosniff` (rule 25) and a `Content-Security-Policy: sandbox`.
8. A note saved without `files` keeps the files it has (rule 32): the page does this while an upload still runs.

## Questions
A. For each of 1 to 8: keep, change or drop, and the concrete failure you see. The cases we care about most: two writers on one file; a crash between any two steps; a file named by
   two records of which one is destroyed; a soft-deleted record restored after its file was swept; a note copied with its images; a store carried to the next release; a backup taken while uploads run.
B. In 3 and 4: is "which records name this file" to be kept as rows of its own (written in the record's transaction), or searched for when asked? What does each break?
C. What is missing: an attack on the serving route or the upload that none of this stops, or an answer of the reference (section 1 to 8 of the document) that this design cannot give?

Answer with findings ordered by severity, each with the rule or point it is about, the failure in one concrete sequence of steps, and the smallest change that removes it. No praise, no summary of the brief.
