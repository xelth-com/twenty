# What the reference answers in another language, observed (WP-083)

Facts about the reference (Twenty v2.74.0), read on 2026-12-25 from runs of `eck/corpus/tools/locales-observe.mjs` against the read clone on
3590 (queries and sign-ins only) and of `locales-write-observe.mjs` and `locales-index-view.mjs` against the clone on 3700 (writes). The recordings are
under `eck/contract/v2.74.0/locales/`. Where something is **from source, not run**, it says so; no file with the Enterprise marker was opened.

## 1. Which language an answer is in

There are 35 locales (`APP_LOCALES`, twenty-shared): English, `pseudo-en` and 33 translations.

| who asks | the language | evidence |
|---|---|---|
| a signed-in member | the member's own (`userWorkspace.locale`), **whatever `x-locale` says** | `callers.json` (5 members, all `en`: the header changes nothing), `writes.json` `member` (one member set to `fr-FR`: reads, refusals, the answers of writes and the event stream are French at once, with no header, `en` and `de-DE`) |
| an API key | the header | `reads/`, `refusals.json` |
| nobody (sign-in, no token) | the header | `refusals.json` |

`updateWorkspaceMemberSettings` moves the locale of the member's record and that of the user workspace together. All of the first 200 members of the demo workspace have `en`.

How the header is read (`header.json`): absent, empty or unknown is English; letters of either case are taken; otherwise the part before the first `-`
picks the first locale of that language. So `de`, `de-AT`, `de-DE;q=0.9` and `de-DE,fr-FR` are `de-DE`, `pt` is `pt-BR`, `zh-HK` is `zh-CN`,
`sr-latn-RS` is `sr-Cyrl`, `pseudo` is `pseudo-en`, and `de_DE`, `fr;q=1`, `nb-NO`, `xx` are English. A repeated header is one text joined with `, `. A header is never an error.

## 2. The state reads

83 requests (every root of `compat/workspace-state.json` with `serve: true` that needs no id, `currentWorkspace` in its parts, the forms the
frontend asks) in 34 locales, each compared with English; in `de-DE` also every form by id (2,136 requests: no entity
differs there that the lists do not show). Nothing differs but texts: no order, no id, no
number, no error. 36 of the 83 answers differ in every locale, in 8,200 to 9,400 places, 1,710 to 1,803 different texts (`reads/summary.json`; three locales are kept whole).

| type | translated fields |
|---|---|
| `Object` | `labelSingular`, `labelPlural`, `description` |
| `MinimalObjectMetadata` | `labelSingular`, `labelPlural` |
| `Field` | `label`, `description` |
| `View`, `MinimalView` | `name` |
| `ViewFieldGroup`, `PageLayout`, `NavigationMenuItem` | `name` |
| `PageLayoutTab`, `PageLayoutWidget` | `title` |
| `CommandMenuItem` | `label`, `shortLabel` |
| `TimelineActivityType` | `label` |
| `Skill` | `label`, `description` |

The same fields differ wherever the entity is reached (through `findManyApplications`, `currentWorkspace.installedApplications`, a relation of a field). Roles,
permission flags, agents, applications, functions and marketplace entries are English everywhere, and so are **the labels of a field's options** (`Field.options`:
130 options of 32 fields asked in five locales, 0 differ, while 636 to 779 field labels do).

- **The translation belongs to the entity, not to the English text.** Two views called "All Campaigns" are translated differently in most locales: one name is
  the message `All Campaigns`, the other `All {objectLabelPlural}` filled with the object's label.
- `currentUser` differs only in what it holds of the above, and for a member never by the header.
- `metadataTranslations` (an object's or a field's texts, `metadata-translations.json`): without `locale` one row per locale and property, 105 for an object
  and 70 for a field; with an exact locale 3 and 2. `de` or `zz` there is an internal error (`Cannot read properties of undefined (reading '_')`), no id is `metadataTranslations
  requires an objectMetadataId or a fieldMetadataId`, an unknown id is an empty list. The header changes nothing in it.

## 3. The names of views, and writes

`writes.json`, `index-view.json`.

- The name a client gives a view is stored as typed and **looked up in the reference's own catalog in every answer**, the write's included: a view called "Open" is
  "Öffnen" to a German key and "Ouvert" to a French member. Only an exact match counts ("open" stays "open"). The catalog of view names has 15 entries.
- `{objectLabelPlural}` and `{objectLabelSingular}` in a name are filled with the label of the view's object, first letter in capitals, in the caller's language, **in
  English too**: `All {objectLabelPlural}` reads "All Companies", "Alle Unternehmen", "Tous Entreprises"; `{objectLabelSingular} list` reads "Unternehmen list". `{objectIcon}` stays as typed. "All Companies" typed as such stays in every locale.
- A default (INDEX) view keeps `All {objectLabelPlural}` as its name and gets the new one as an override. **An override is shown as written in every locale**, also when the
  view is renamed back to the very text it had: "Alle Dashboards" is "All Dashboards" for good, and the entry in `overrides` stays.
- Event frames: a member's stream gets `before.name` and `after.name` translated in the member's language **with the placeholders left in** ("Tous
  {objectLabelPlural}"), `diff` as typed. From source, not run: the language is taken once, when the stream is opened.
- `stream.json`: a member's stream opens the same under every header (none, `en`, `de-DE`, an unknown one): an empty first frame, then it stays open. An API key
  is refused at the opening ("This endpoint is not available to this caller", status 500), the same under every header.
- Nothing else of a write depends on the language, and a write does the same under every locale.

## 4. Refusals

`refusals.json`, `writes.json` `refused`: 39 cases (reads and sign-ins, five callers, four headers) and 18 refused writes, from validation, permissions, missing rows and values.

- Only `extensions.userFriendlyMessage` is translated, at every depth (a validation refusal holds one per entry). `message` is always English.
- Most are the general "An error occurred."; a message with a value keeps the value as it is (`Ungültiger Wert: "'nope'"`).
- An error of the GraphQL layer itself (syntax, unknown field, wrong type) has no such text and is the same in every locale. A missing variable has one.
- A guard's refusal (`Authentication required`, `Invalid token type`) holds the message's descriptor, an object with `id` and `message`, always English. `Missing
  authentication token` on `/metadata`, a wrong password, an unknown user and a bad login token are translated by the header.
- **A sign-in refused while a session is sent along is told in that member's language**: a wrong password and a bad login token as an English member with
  `x-locale: de-DE` are in English, with an API key or nothing they are in German.
- The texts are the server's message catalogs (`packages/twenty-server/src/engine/core-modules/i18n/locales`, AGPL). `locales/messages.json` holds the
  view names and the 175 messages the engine can say, taken by `derive-locale-messages.mjs`.
