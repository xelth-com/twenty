# Corpus v2.59.3, other callers (WP-061)

The sessions `01-navigation` and `03-record-pages` of `../tools/sessions/`, recorded as other members of the seeded workspace, with
the same recorder as `../v2.59.3/` (format: `../FORMAT.md`), by `../tools/record-caller.mjs` (the gateway binary `eck-crm-052` as a
plain recording proxy, no native store, on `127.0.0.1:3440`; the browser opens `http://localhost:3440`).

One directory per role, named by the role, not by the person: `admin`, `guest`, `member`, and `object-restricted-rerun`
(the demo user, whose role is "Object-restricted", recorded again as the control of the comparison). The baseline is `../v2.59.3/`
(the same demo user, recorded earlier). `sessions.json` in each directory says, per session, whether the script ran to the end
(`completed`), the number of requests, and the script's own error where it stopped; a session that stopped is a prefix of the
session. `sign-in-check.json` is the result of asking each candidate member to sign in (no e-mail in it, roles only).

What the recordings show, and the comparison of them: `../../docs/upstream/11-schema-and-callers.md` and
`../../contract/v2.59.3/callers/`.

The recordings are of a reference that holds demo data only. The recorder keeps no `Authorization` or `Cookie` header; the
sign-in answers carry `[redacted]` where a token was.
