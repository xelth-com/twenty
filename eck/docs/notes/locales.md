# The engine in another language (WP-083)

What the reference does: `docs/upstream/27-locales-observed.md`. Code: `crm-state/src/locale.rs` (the stored texts, the catalog, the rule), `crm-import/src/state.rs`
(`fetch_locales`), `crm-store` (`crm_state_locale`), `crm-gateway/src/locale.rs` (who speaks what, the refusals), `state.rs`, `state/write.rs`, `stream.rs`.

## The stored form, decided before it was built

The state stays stored once, in English. For every other locale the store holds one row with **only the texts that differ, by entity and field**, each with the
English text it stands for. The reader walks the English state and puts the texts in as it goes.

- By entity and not by English text, because the reference shows one English text in two translations (two views called "All Campaigns").
- Nothing else of an answer can differ, so everything else (order, ids, what a write changed) needs no second copy.
- A text is used only while the English one is the one it was imported with. A text the import did not see in a locale is known as such. Both are refused by name.
- **A view named here** is not covered by the import: the reference translates such a name by its own catalog in every answer, and fills in the labels of
  the view's object. The state lists the views named since the import (`named` in the control text), and for them the reader does the same, in English
  too. A name that became an override (a renamed INDEX view) is shown as written.

A navigation menu item's name goes through the catalog whoever gave it (`menu_names` in `messages.json`, five names): the recorded reads show the shipped ones so in
three locales, and the reference has one resolver for all of them, with no override. In a **frame** `before.name` and `after.name` are in the language of the stream and `diff` is not (`23-navigation-writes-observed.md`, section 9).

`STATE_FORMAT` does not change for this. The locale rows have a number of their own (`LOCALE_FORMAT`, 1), the mark lists the locales held, and `named` is written only when there is one.
A store of format 4 imported before this opens as it did, answers in English and refuses any other language until the state is imported again. An import replaces the
locales in the transaction that replaces the state, and with the state every view edit made here: it is not a way to add languages to a store in use. No event says so: the client's language is not part of the live state.

The refusals' texts are not in the store: `contract/<release>/locales/messages.json` is compiled into the gateway, taken from the server's own catalogs by
`corpus/tools/derive-locale-messages.mjs`. Nothing is translated by us.

## A migrated store

`crm-migrate` writes the upgraded seed's locale rows with the state, in one transaction: the texts belong to the new release's state. The check of the result reads them back and
compares names, texts and `named` with what was meant. A live store that holds a locale the upgraded seed lacks is refused before the gate (`locale-lost`); one
that holds none gets what the upgraded seed has, which the report lists (`locales`).

A store of format 2 does not say which views were named here. `named` is therefore every view whose name or override in the result differs from the upgraded seed's, and what the
live store's own list has. A view named here with exactly the text the import had cannot be told from an untouched one; it is shown as the untouched one is.

## Who speaks what

`crm-gateway/src/locale.rs`: a session in the member's own locale (the `locale` of its `workspaceMember` record in our store), a key and nobody by the header, read as the
reference reads it. That holds for a refused sign-in too: sent with a live session it is told in the member's language, otherwise in the header's.
The header is compared by its bytes, letters A to Z without regard to case. An event stream keeps the language it was opened in. Without native identity a credential that is not a key's leaves the language open: English is
answered as before, another language refused.

## Numbers (2026-12-25, the read clone 3590, Twenty v2.74.0)

| what | run | result |
|---|---|---|
| import of the state in 35 locales over a copy of the pinned import | `corpus/round/locales-twin.sh import` | 2,396 requests in 582 s, 272 of them for the 34 other locales (8 each); 2,214 to 2,478 texts a locale, 0 not seen |
| the import asked again and compared | `... verify` | 4,093 entities, 1,126 roots, 866 view rows and 34 locales: 0 differences; eight hours later only the tokens of `collectionHashes`, which the reference makes anew with its cache |
| every state read in every locale | `... replay` | 35 locales x 90 reads (every distinct recorded read, and the full selection of every root): 73 equal, 17 refused, **0 different** in each; the 17 are the same in English (a part of the full selection that is never imported) |
| the recorded reads as they were, English | `... replay corpus` | 92 of 92 equal |
| refused reads and sign-ins, a key, two sessions, nobody | `... refusals` | below |
| a store `crm-migrate` made of an unedited v2.65.1 store with this import as the upgraded seed | `... migrated` | 34 locales held; `en`, `de-DE`, `fr-FR` x 90 reads: 73 equal, 17 refused, **0 different** in each |
| the names of the 97 views of a store made of the edited v2.65.1 store | the same run | 3 named by the workspace; `en`, `de-DE`, `fr-FR`: every name as expected |
| a store imported before this change | `... old` | English: 70 equal, 17 refused, 3 different (its own address, 3460 against 3590); `de-DE`: 90 of 90 refused by name |

Stored: 139 to 168 KB of text a locale, 5.1 MB for the 34. They are read when a locale is first asked for.

The refusals twin asks 44 things in each locale. In English 26 are equal, 12 refused by name (cursors, a depth, forms the engine never served) and 6 differ; the six are
no matter of the language and are left out of the other locales, where the 26 stay equal and nothing differs. Among the 26 are a wrong password and a bad login token
sent by nobody, by a key and with a member's session. The twin raises the engine's own limit of attempts, which ended those comparisons before. An event stream of a
member opens the same as the reference's under `en` and `de-DE`, and for a member whose own language is
French; over a store without French that last one is refused at the opening, by name. For a session the header changes nothing in
`getViews`, `objects` and `currentUser` on either side. The six, found here and not mended here
(the first belongs to the hardening package):

- `getRoles` and `webhooks` for a member without the settings permission: the reference denies them, the engine answered them. Mended in WP-100 (`state-rights.md`).
- A token that is not one of ours is told "Token invalid.", where the reference says "Invalid token type" (2 cases).
- `getView` without a token answers `data: null` against `data: {"getView": null}` (mended in WP-100); a sign-in with an origin that is no address says "Wrong password" against "Invalid URL".

## Refused by name

- Any state read and `currentUser` in a locale the store does not hold, and an event stream at its opening. (Before, the stream opened and was closed at the first
  frame of a view write. That second line stays, for an import that drops the locale while a stream is open.)
- A text whose English form is no longer the imported one, other than a view's name; a text the import did not see in the locale.
- A frame of a view write to a stream in another language, when the view's name is an override or an imported name the catalog does not explain: the stream is closed, as for any frame
  the engine cannot word.
- A refusal of the engine that carries a text for the user which the table does not hold.
- A view whose override holds a placeholder (`{objectLabelSingular}`, `{objectLabelPlural}`): not observed.
- On `/metadata`, another language than English for a credential whose member the engine does not know (native identity off). **On `/graphql` such a caller is answered**: records have
  no language, and only the text of a refusal would. It is sent in English, with a line in the log.

## Left open

- `metadataTranslations` (the form in which a label is translated by hand in settings) is not served; an object or field renamed natively does not exist yet (WP-076), and its overrides by locale
  are written down in `docs/upstream/27-locales-observed.md`.
- `search` shows an object's label in the caller's language, read from the same texts (`Native::handle_search`).
- `Field.options` are not translated by the reference: a definition built from the stored state may take them as they are.
- A member's change of language is a write of the member's record; the record is what the engine reads, so the next request follows. The demo members of 3590 are all
  English, so a session in another language was compared with the reference's key under that header (the verification run), and by `tests/identity.rs` with recorded texts.
- The language of a stream is fixed when it opens. Taken from the reference's source, not from a run.
- An English frame of an imported standard view carries the name as shown ("All Companies"), where the reference sends the pattern (`All {objectLabelPlural}`); as before this package.
- A new release needs `derive-locale-messages.mjs` run again, and an import with its locales.
