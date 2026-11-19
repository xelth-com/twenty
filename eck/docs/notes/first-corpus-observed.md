# The first corpus: what was observed (WP-007)

Recorded 2026-11-19 on the reference stack (stock Twenty **v2.59.3**, seeded demo workspace "Apple", plus the probe
objects and the device application of earlier packages), through the gateway `eck-crm` (debug build of the branch
`eck-wp/007`), with Chrome 157 headless driven over the DevTools protocol (`eck/corpus/tools/`). Five sessions,
1,078 recorded requests (`eck/corpus/v2.59.3/`, README there). Everything below is measured from those files, from
the gateway's debug log (method, path, status of every request it forwarded) and from the browser's own network log.

Note on the version: `eck/UPSTREAM_VERSION` says `twenty/v2.60.0`; the stack that was recorded runs v2.59.3 (the
frontend sends `x-app-version: v2.59.3`). The corpus directory is named after the stack, not after the file.

## 1a. Does the frontend work through the proxy exactly as directly?

**Yes. No difference was found, and no request had to be worked around.** The evidence, in three layers:

1. **The scripted sessions ran to the end through the proxy.** Sign-in, 19 navigation entries plus Home, the inbox and the settings, both tables with paging,
   sorts, column changes, 6 record pages with 7-8 tabs each, global search, four kinds of filter, board regrouping: every
   click found its target and every API request was answered `200` (one answer carries a GraphQL error, see 1b; it is the
   server's, and identical without the proxy). The only non-2xx answers the browser saw are `404`s for company logos, which
   the browser fetches from a third party (`twenty-icons.com/<domain>`) and which never pass the gateway.
2. **The same five sessions through a plain TCP relay (a byte pipe, what the owner's SSH tunnel is) instead of the
   gateway** (`record.mjs --mode direct`, compared with `compare-net.mjs`): 8,203 requests through the proxy against
   8,144 directly, 88 / 54 / 67 / 55 / 55 distinct (method, path, operation, status, content type) identities per
   session, **the same identities in both**, with two exceptions that are not the proxy's:
   - Counts differ by a few where the frontend's own timing does (aggregates re-asked while typing, aborted requests,
     third-party logos).
   - `FindAllViews` and `ObjectMetadataItems` come back with `Content-Type: application/json` in some runs and
     `application/graphql-response+json` in others, **in both modes and for the same request** (`FindAllViews`
     through the proxy: json, json, graphql-response+json, json, json; directly: graphql-response+json, json,
     graphql-response+json, json, json). It is the server's (it varies between two runs through the same path); the cause
     was not established. It is why the recorder must accept both types (2, below).
3. **Replay of the corpus against the node and against the gateway** with `crm-difftest` (WP-007 acceptance 3 and 4):
   807 requests replayed, `equal 807`, `different 0`, `errors 0`, twice in a row (README of the corpus has the summaries).
   The differences the replay *did* find were all between two calls to the same server (below, 1d), none between node and gateway.

What this covers and does not: the gateway forwarded the cookie session (`twenty-session`, HttpOnly), the CSRF origin
check (it passes only when `Origin` equals the origin derived from `Host`, which the gateway keeps as the client sent
it - the replay depends on it), gzip'd JavaScript bundles (1,100+ files per cold load), and kept the
server-sent-event stream open (`POST /metadata`, `OnEventSubscription`, `text/event-stream`) for the length of every
session. **Not checked:** that an event actually arrives through the stream and updates the page (no record was changed
during recording, so nothing was pushed), `Expect: 100-continue`, uploads.

## 1b. What the frontend sends

Numbers are from the files; the tables at the end of this section are the generated inventory
(`node eck/corpus/tools/inventory.mjs`: every distinct operation name, per endpoint and per session file, with counts).

**In the corpus (JSON in, JSON out):** `/graphql` 50 distinct operations, 530 requests; `/metadata` 39 distinct operations,
540 requests; `GET /manifest.json` 5; `GET /rest/devices` 3 (the device application's list, called by its "Warehouse" tab).
No `/graphql` operation is a mutation: **all record traffic of these sessions is read-only** (the corpus has no record
creation, as required). The `/metadata` mutations are the frontend's own bookkeeping.

**Seen by the gateway but skipped by the recorder's rules** (gateway debug log, 5 sessions together):

| Request | Count | Why skipped / what it is |
|---|--:|---|
| `GET /assets/*.js` | 5,124 | static; ~1,000 files per cold load (the app is not bundled into a few chunks) |
| `GET /assets/*.css` | 758 | static |
| `GET /assets/*.woff2` | 16 | fonts |
| `GET /` | 5 | the HTML shell (one per session) |
| `GET /images/*` | 30 | icons, placeholders |
| `POST /metadata` with `Accept: text/event-stream` | 5 (one per session, open for its whole length) | `subscription OnEventSubscription($eventStreamId...)` - the live-update stream; the page then registers/unregisters what it watches with `AddQueryToEventStream` / `RemoveQueryFromEventStream` (those are recorded) |
| `GET /rest/sdk-client/metadata/<hash>` and `GET /rest/sdk-client/<application id>/core/<hash>` | 5 + 5 | JavaScript (`application/javascript`): the generated client SDK the front components load |
| `GET /rest/front-components/<id>` | 6 | JavaScript of the "Warehouse" front component |
| `GET /file/*` | 2 | file bytes behind the signed URLs of attachments |
| `GET /manifest.json` | 5 | recorded (JSON); listed here because the gateway's log counts it |

All of these were served with status `200` (the 404s are third-party). Nothing the recorder skips was an error.

**The People and Companies tables.** The table is a `FindManyPeople` / `FindManyCompanies` with **`limit` and `offset`**,
not cursors: the GraphQL arguments are `first: $limit after: $lastCursor offset: $offset`, but the table sends only `limit`
and `offset` (`lastCursor` is never set by it; it is set by one other operation, `FindManyAgentChatThreads`).
There is no `last` and no `before`. The first page is `{"filter":{},"limit":60,"orderBy":[{"position":"AscNullsFirst"}]}`
(no `offset`); the following pages are `{"filter":{},"orderBy":[{"position":"AscNullsFirst"}],"limit":L,"offset":O}` where the
frontend virtualises the table and asks for **windows of 10-140 rows at offsets that depend on how fast the user scrolls**
(`limit` 40, 50, 30, ... `offset` 60, 70, 90, 100, ...; windows overlap). The total in the header ("1,200") and the
footer aggregates come from separate requests: `AggregatePeople` = `people(filter) { totalCount }`.
- `orderBy` always ends with the tie-breaker `{"position":"AscNullsFirst"}`. A sort click puts its column in front of it.
  People by name: `[{"name":{"firstName":"AscNullsLast"}},{"name":{"lastName":"AscNullsLast"}},{"position":"AscNullsFirst"}]`
  (and `Desc...`); by Linkedin: `[{"linkedinLink":{"primaryLinkUrl":"AscNullsLast"}},{"position":...}]`; Companies by name:
  `[{"name":"AscNullsLast"},{"position":...}]`, by domain: `[{"domainName":{"primaryLinkUrl":"AscNullsLast"}},...]`.
  Nulls always last, whichever the direction.
- Filters, as sent: text on a composite name: `{"or":[{"name":{"firstName":{"ilike":"%Smith%"}}},{"name":{"lastName":{"ilike":"%Smith%"}}}]}`;
  text on a plain field: `{"jobTitle":{"ilike":"%engineer%"}}`; two conditions: `{"and":[<first>,<second>]}`;
  date "is": `{"and":[{"createdAt":{"gte":"2026-11-17T23:00:00Z"}},{"createdAt":{"lt":"2026-11-18T23:00:00Z"}}]}` (the day as a UTC range
  of the **browser's** time zone - here UTC+1); relation: `{"companyId":{"in":["<uuid>"]}}`. The relation picker itself asks
  `FindManyCompanies` with `{"name":{"ilike":"%Go%"}}` per typed letter, and with `{"id":{"in":[...]}}` / `{"not":{"id":{"in":[...]}}}` for the selected / unselected part.
- **The selection follows the view's visible columns.** Showing "Intro" added `intro`, hiding "Linkedin" removed
  `linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url } }`; for Companies, hiding "Address" removed the
  `address { ... }` block and showing "Employees" added `employees`. The text below is the one the seeded view sends
  (39 of 60 People requests, 28 of 49 Companies requests); the others are variants of it (the toggled columns above) and
  the same operation used elsewhere (a record page's "previous / next" neighbours, which are
  `limit 1` with a keyset filter `{"or":[{"position":{"gt":P}},{"and":[{"position":{"eq":P}},{"id":{"gt":"<uuid>"}}]}]}` and a
  `DescNullsLast` order for "previous"; relation lists on company pages: `{"companyId":{"eq":"<uuid>"}}`, `limit` only).
  The variants are listed after each text.

#### FindManyPeople: the query as the frontend sends it (60 requests, 6 distinct texts)

The most frequent text (39 requests; the view as seeded):

```graphql
query FindManyPeople($filter: PersonFilterInput, $orderBy: [PersonOrderByInput], $lastCursor: String, $limit: Int, $offset: Int) {
  people(
    filter: $filter
    orderBy: $orderBy
    first: $limit
    after: $lastCursor
    offset: $offset
  ) {
    edges {
      node {
        __typename
        avatarFile {
          fileId
          label
          extension
          url
          __typename
        }
        company {
          __typename
          domainName {
            primaryLinkUrl
            primaryLinkLabel
            secondaryLinks {
              label
              url
              __typename
            }
            __typename
          }
          id
          name
        }
        companyId
        createdAt
        createdBy {
          source
          workspaceMemberId
          name
          context {
            provider
            applicationId
            __typename
          }
          __typename
        }
        deletedAt
        emails {
          primaryEmail
          additionalEmails
          __typename
        }
        id
        jobTitle
        linkedinLink {
          primaryLinkUrl
          primaryLinkLabel
          secondaryLinks {
            label
            url
            __typename
          }
          __typename
        }
        name {
          firstName
          lastName
          __typename
        }
        phones {
          primaryPhoneNumber
          primaryPhoneCountryCode
          primaryPhoneCallingCode
          additionalPhones {
            number
            callingCode
            countryCode
            __typename
          }
          __typename
        }
        position
        updatedAt
      }
      cursor
      __typename
    }
    pageInfo {
      hasNextPage
      hasPreviousPage
      startCursor
      endCursor
      __typename
    }
    totalCount
    __typename
  }
}
```

A variant (9 requests), against the text above - the selection follows the view's visible columns:  removes avatarFile { fileId label extension url company { domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } id name companyId createdAt createdBy { source workspaceMemberId name context { provider applicationId __typename } deletedAt jobTitle linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } name { firstName lastName phones { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode __typename } position updatedAt

A variant (7 requests), against the text above - the selection follows the view's visible columns:  removes avatarFile { fileId label extension url __typename } company { __typename domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } id name } companyId createdAt createdBy { source workspaceMemberId name context { provider applicationId __typename } __typename } deletedAt emails { primaryEmail additionalEmails __typename } jobTitle linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } name { firstName lastName __typename } phones { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode __typename } __typename } position updatedAt

A variant (3 requests), against the text above - the selection follows the view's visible columns:  removes avatarFile { fileId label extension url __typename } company { __typename domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } id name } companyId createdAt createdBy { source workspaceMemberId name context { provider applicationId __typename } __typename } emails { primaryEmail additionalEmails __typename } jobTitle linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } name { firstName lastName __typename } phones { primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode __typename } __typename } updatedAt

A variant (1 requests), against the text above - the selection follows the view's visible columns: adds intro removes linkedinLink { primaryLinkUrl primaryLinkLabel secondaryLinks { label url

A variant (1 requests), against the text above - the selection follows the view's visible columns: adds avatarUrl intro performanceRating updatedBy { whatsapp { workPreference removes company { domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } id

Variables, with limit and offset replaced by <n> (29 distinct shapes):

- 21x `{"filter":{},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>","offset":"<n>"}`
- 6x `{"filter":{},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 3x `{"filter":{"companyId":{"eq":"20202020-a305-41e7-8c72-ba44072a4c58"}},"limit":"<n>"}`
- 3x `{"filter":{"companyId":{"eq":"20202020-a9b5-48ec-97c0-dbbfcbe8df1b"}},"limit":"<n>"}`
- 3x `{"filter":{"companyId":{"eq":"20202020-af43-44c6-877e-5ad51fe74ff0"}},"limit":"<n>"}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"name":{"firstName":"AscNullsLast"}},{"name":{"lastName":"AscNullsLast"}},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"name":{"firstName":"DescNullsLast"}},{"name":{"lastName":"DescNullsLast"}},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"linkedinLink":{"primaryLinkUrl":"AscNullsLast"}},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"linkedinLink":{"primaryLinkUrl":"DescNullsLast"}},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"and":[{"id":{"eq":"20202020-b305-41e7-8c72-ba44072a4c58"}},{"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"lt":1}},{"and":[{"position":{"eq":1}},{"id":{"lt":"20202020-b305-41e7-8c72-ba44072a4c58"}}]}]},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"gt":1}},{"and":[{"position":{"eq":1}},{"id":{"gt":"20202020-b305-41e7-8c72-ba44072a4c58"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"and":[{"id":{"eq":"20202020-b9b5-48ec-97c0-dbbfcbe8df1b"}},{"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"lt":8}},{"and":[{"position":{"eq":8}},{"id":{"lt":"20202020-b9b5-48ec-97c0-dbbfcbe8df1b"}}]}]},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"gt":8}},{"and":[{"position":{"eq":8}},{"id":{"gt":"20202020-b9b5-48ec-97c0-dbbfcbe8df1b"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"and":[{"id":{"eq":"20202020-bf43-44c6-877e-5ad51fe74ff0"}},{"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"gt":20}},{"and":[{"position":{"eq":20}},{"id":{"gt":"20202020-bf43-44c6-877e-5ad51fe74ff0"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"lt":20}},{"and":[{"position":{"eq":20}},{"id":{"lt":"20202020-bf43-44c6-877e-5ad51fe74ff0"}}]}]},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"name":{"firstName":{"ilike":"%S%"}}},{"name":{"lastName":{"ilike":"%S%"}}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"or":[{"name":{"firstName":{"ilike":"%Smith%"}}},{"name":{"lastName":{"ilike":"%Smith%"}}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"and":[{"createdAt":{"gte":"2026-11-18T23:00:00Z"}},{"createdAt":{"lt":"2026-11-19T23:00:00Z"}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"limit":"<n>"}`
- 1x `{"filter":{"and":[{"createdAt":{"gte":"2026-11-17T23:00:00Z"}},{"createdAt":{"lt":"2026-11-18T23:00:00Z"}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"companyId":{"in":["20202020-a305-41e7-8c72-ba44072a4c58"]}},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"or":[{"name":{"firstName":{"ilike":"%a%"}}},{"name":{"lastName":{"ilike":"%a%"}}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"or":[{"name":{"firstName":{"ilike":"%an%"}}},{"name":{"lastName":{"ilike":"%an%"}}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"and":[{"or":[{"name":{"firstName":{"ilike":"%an%"}}},{"name":{"lastName":{"ilike":"%an%"}}}]},{"jobTitle":{"ilike":"%e%"}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"and":[{"or":[{"name":{"firstName":{"ilike":"%an%"}}},{"name":{"lastName":{"ilike":"%an%"}}}]},{"jobTitle":{"ilike":"%engineer%"}}]},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`

#### FindManyCompanies: the query as the frontend sends it (49 requests, 5 distinct texts)

The most frequent text (28 requests; the view as seeded):

```graphql
query FindManyCompanies($filter: CompanyFilterInput, $orderBy: [CompanyOrderByInput], $lastCursor: String, $limit: Int, $offset: Int) {
  companies(
    filter: $filter
    orderBy: $orderBy
    first: $limit
    after: $lastCursor
    offset: $offset
  ) {
    edges {
      node {
        __typename
        accountOwner {
          __typename
          avatarUrl
          id
          name {
            firstName
            lastName
            __typename
          }
        }
        accountOwnerId
        address {
          addressStreet1
          addressStreet2
          addressCity
          addressState
          addressCountry
          addressPostcode
          addressLat
          addressLng
          __typename
        }
        createdAt
        createdBy {
          source
          workspaceMemberId
          name
          context {
            provider
            applicationId
            __typename
          }
          __typename
        }
        deletedAt
        domainName {
          primaryLinkUrl
          primaryLinkLabel
          secondaryLinks {
            label
            url
            __typename
          }
          __typename
        }
        id
        name
        position
        updatedAt
      }
      cursor
      __typename
    }
    pageInfo {
      hasNextPage
      hasPreviousPage
      startCursor
      endCursor
      __typename
    }
    totalCount
    __typename
  }
}
```

A variant (10 requests), against the text above - the selection follows the view's visible columns: adds annualRevenue { amountMicros currencyCode employees introVideo { tagline updatedBy { visaSponsorship workPolicy removes accountOwner { avatarUrl id name { firstName lastName

A variant (7 requests), against the text above - the selection follows the view's visible columns:  removes accountOwner { __typename avatarUrl id name { firstName lastName __typename } } accountOwnerId address { addressStreet1 addressStreet2 addressCity addressState addressCountry addressPostcode addressLat addressLng __typename } createdAt createdBy { source workspaceMemberId name context { provider applicationId __typename } __typename } deletedAt domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } name position updatedAt

A variant (3 requests), against the text above - the selection follows the view's visible columns:  removes accountOwner { __typename avatarUrl id name { firstName lastName __typename } } accountOwnerId address { addressStreet1 addressStreet2 addressCity addressState addressCountry addressPostcode addressLat addressLng __typename } createdAt createdBy { source workspaceMemberId name context { provider applicationId __typename } __typename } domainName { primaryLinkUrl primaryLinkLabel secondaryLinks { label url __typename } __typename } name updatedAt

A variant (1 requests), against the text above - the selection follows the view's visible columns: adds employees removes address { addressStreet1 addressStreet2 addressCity addressState addressCountry addressPostcode addressLat addressLng

Variables, with limit and offset replaced by <n> (26 distinct shapes):

- 20x `{"filter":{},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>","offset":"<n>"}`
- 5x `{"filter":{},"limit":"<n>","orderBy":[{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"name":"AscNullsLast"},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"name":"DescNullsLast"},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"domainName":{"primaryLinkUrl":"AscNullsLast"}},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{},"limit":"<n>","orderBy":[{"domainName":{"primaryLinkUrl":"DescNullsLast"}},{"position":"AscNullsFirst"}]}`
- 1x `{"filter":{"and":[{"id":{"eq":"20202020-a305-41e7-8c72-ba44072a4c58"}},{"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"lt":1}},{"and":[{"position":{"eq":1}},{"id":{"lt":"20202020-a305-41e7-8c72-ba44072a4c58"}}]}]},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"gt":1}},{"and":[{"position":{"eq":1}},{"id":{"gt":"20202020-a305-41e7-8c72-ba44072a4c58"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"and":[{"id":{"eq":"20202020-a9b5-48ec-97c0-dbbfcbe8df1b"}},{"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"lt":8}},{"and":[{"position":{"eq":8}},{"id":{"lt":"20202020-a9b5-48ec-97c0-dbbfcbe8df1b"}}]}]},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"gt":8}},{"and":[{"position":{"eq":8}},{"id":{"gt":"20202020-a9b5-48ec-97c0-dbbfcbe8df1b"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"and":[{"id":{"eq":"20202020-af43-44c6-877e-5ad51fe74ff0"}},{"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"lt":20}},{"and":[{"position":{"eq":20}},{"id":{"lt":"20202020-af43-44c6-877e-5ad51fe74ff0"}}]}]},"orderBy":[{"position":"DescNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"or":[{"position":{"gt":20}},{"and":[{"position":{"eq":20}},{"id":{"gt":"20202020-af43-44c6-877e-5ad51fe74ff0"}}]}]},"orderBy":[{"position":"AscNullsFirst"}],"limit":"<n>"}`
- 1x `{"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"name":{"ilike":"%G%"}},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"name":{"ilike":"%Go%"}},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"name":{"ilike":"%Goo%"}},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"name":{"ilike":"%Goog%"}},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"name":{"ilike":"%Googl%"}},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"name":{"ilike":"%Google%"}},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"and":[{"name":{"ilike":"%Google%"}},{"id":{"in":["20202020-a305-41e7-8c72-ba44072a4c58"]}}]},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"id":{"in":["20202020-a305-41e7-8c72-ba44072a4c58"]}},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`
- 1x `{"filter":{"and":[{"name":{"ilike":"%Google%"}},{"not":{"id":{"in":["20202020-a305-41e7-8c72-ba44072a4c58"]}}}]},"orderBy":[{"name":"AscNullsLast"}],"limit":"<n>"}`



**Other operations worth knowing about for the native implementation:**
- Counting is its own operation per object (`Aggregate<Plural>`: `{ <plural>(filter) { totalCount } }`), and it is asked
  again for every keystroke of a filter (`AggregatePeople` 175 times; many of those requests are aborted by the browser, the
  gateway sees them cancelled).
- Boards and grouped lists: `<plural>GroupBy` in two shapes - `OpportunitiesGroupByRecords` (`groupBy: {stage: true}`,
  `filter`, `orderByForRecords`, `limit`, `offsetForRecords`; one request per column window) and
  `OpportunitiesGroupByAggregates` (`sumAmountAmountMicros` per group, the figure on top of each column). Regrouping by a
  relation field (Owner, Point of Contact) sends only the `{"or":[{"ownerId":{"is":"NULL"}}]}` group: the frontend does not
  enumerate relation groups.
- One request of the corpus is **answered with a GraphQL error** (HTTP 200): `AggregateOpportunities` with
  `{"and":[{},{"ownerId":{"in":["NEW","SCREENING","MEETING","PROPOSAL","CUSTOMER"]}}]}` ->
  `Invalid UUID value 'NEW' for field "ownerId"`, `BAD_USER_INPUT` / `INVALID_ARGS_FILTER`. It is the stock frontend carrying the
  *Stage* filter over to the *Owner* grouping in the instant of switching; the native server has to answer it the same way
  (it is a compatibility case), and the corpus keeps it.
- Record pages: `FindOne<Singular>` is `{ <singular>(filter: {id: {eq: $objectRecordId}}) { ... } }` - note a **singular root field used with a
  filter**, and for People the frontend also sends `{"and":[{"id":{"eq":...}},{"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]}`;
  the tabs are `FindManyTimelineActivities` (`targetPersonId`/`targetCompanyId`, `happensAt` desc, limit 60), `FindManyTaskTargets`,
  `FindManyNoteTargets`, `FindManyAttachments`, `FindManyAgentChatThreadTargets`, and three custom resolvers
  (`GetTimelineThreadsFromObjectRecord`, `GetTimelineThreadChannelsFromObjectRecord`, `GetTimelineCalendarEventsFromObjectRecord`),
  plus `CombinedFindManyRecords` (several aliased roots in one request - the Messages tab).
- Global search: `Search` (`search(searchInput, limit: 30, filter, includedObjectNameSingulars: [...all objects])`), asked with the empty
  string when the panel opens and after each clear, then once per **typed letter's debounce window** (not per letter).
- The page chrome calls `/metadata` on every page: `MyConnectedAccounts`, `MyMessageChannels`, `MyCalendarChannels`,
  `GetAgentChat*`, `FindOnePageLayout*`, `GetRecordPermissions`, `FindManyTimelineActivityTypes` - and `TrackAnalytics`
  (a mutation, one per page view; 55 in the corpus).
- The "Warehouse" front component's own request is an **anonymous** query on `/metadata`, `{ currentUser { id email currentWorkspace { id displayName } } }`, sent with `Accept: */*`.

**Inventory: every operation, per endpoint and per session file** (columns 01-05 are the session files; `kind` is derived from the root fields of the query).

#### Inventory of v2.59.3 (generated by eck/corpus/tools/inventory.mjs): 1078 recorded requests in 5 files

| file | requests |
|---|---|
| 01-navigation | 209 |
| 02-table-views | 129 |
| 03-record-pages | 431 |
| 04-search-and-filters | 213 |
| 05-kanban-and-groups | 96 |

#### /graphql: 50 distinct operations, 530 requests

| operation | 01 | 02 | 03 | 04 | 05 | total | kind and root fields | answered with errors |
|---|--:|--:|--:|--:|--:|--:|---|--:|
| AggregatePeople | 7 | 7 | 31 | 123 | 7 | 175 | record: aggregate, totalCount (people) |  |
| FindManyPeople | 1 | 27 | 20 | 11 | 1 | 60 | record: find-many (people) |  |
| FindManyCompanies | 1 | 26 | 11 | 10 | 1 | 49 | record: find-many (companies) |  |
| FindOneWorkspaceMember | 16 | 2 | 14 | 3 | 6 | 41 | record: find-one (workspaceMember) |  |
| FindOnePerson |  |  | 29 | 5 |  | 34 | record: find-one (person) |  |
| AggregateCompanies | 3 | 5 | 13 |  | 4 | 25 | record: aggregate, totalCount (companies) |  |
| AggregateOpportunities | 1 |  | 6 |  | 5 | 12 | record: aggregate, totalCount (opportunities) | 1 |
| FindOneCompany |  |  | 9 | 2 |  | 11 | record: find-one (company) |  |
| OpportunitiesGroupByRecords | 2 |  |  |  | 8 | 10 | record: group-by (opportunitiesGroupBy) |  |
| FindOneOpportunity |  |  | 9 |  |  | 9 | record: find-one (opportunity) |  |
| CombinedFindManyRecords |  |  | 6 | 1 |  | 7 | record: combined find-many (messages) |  |
| Search |  |  |  | 7 |  | 7 | search (search) |  |
| FindManyAgentChatThreadTargets |  |  | 6 |  |  | 6 | record: find-many (agentChatThreadTargets) |  |
| FindManyAttachments |  |  | 6 |  |  | 6 | record: find-many (attachments) |  |
| FindManyNoteTargets |  |  | 6 |  |  | 6 | record: find-many (noteTargets) |  |
| FindManyTaskTargets |  |  | 6 |  |  | 6 | record: find-many (taskTargets) |  |
| FindManyTimelineActivities |  |  | 6 |  |  | 6 | record: find-many (timelineActivities) |  |
| GetTimelineCalendarEventsFromObjectRecord |  |  | 6 |  |  | 6 | other (getTimelineCalendarEventsFromObjectRecord) |  |
| GetTimelineThreadChannelsFromObjectRecord |  |  | 6 |  |  | 6 | other (getTimelineThreadChannelsFromObjectRecord) |  |
| GetTimelineThreadsFromObjectRecord |  |  | 6 |  |  | 6 | other (getTimelineThreadsFromObjectRecord) |  |
| FindManyAgentChatThreads | 1 | 1 | 1 | 1 | 1 | 5 | record: find-many (agentChatThreads) |  |
| OpportunitiesGroupByAggregates | 1 |  |  |  | 4 | 5 | record: group-by (opportunitiesGroupBy) |  |
| TasksGroupByRecords | 3 |  |  |  |  | 3 | record: group-by (tasksGroupBy) |  |
| FindManyEckProbeReqs | 2 |  |  |  |  | 2 | record: find-many (eckProbeReqs) |  |
| GetCoreWorkflow | 2 |  |  |  |  | 2 | other (coreWorkflowById) |  |
| AggregateDashboards | 1 |  |  |  |  | 1 | record: aggregate, totalCount (dashboards) |  |
| AggregateDevices | 1 |  |  |  |  | 1 | record: aggregate, totalCount (devices) |  |
| AggregateEckProbeReqs | 1 |  |  |  |  | 1 | record: aggregate, totalCount (eckProbeReqs) |  |
| AggregateEckProbes | 1 |  |  |  |  | 1 | record: aggregate, totalCount (eckProbes) |  |
| AggregateEmploymentHistories | 1 |  |  |  |  | 1 | record: aggregate, totalCount (employmentHistories) |  |
| AggregateMessageCampaigns | 1 |  |  |  |  | 1 | record: aggregate, totalCount (messageCampaigns) |  |
| AggregateMessageLists | 1 |  |  |  |  | 1 | record: aggregate, totalCount (messageLists) |  |
| AggregateNotes | 1 |  |  |  |  | 1 | record: aggregate, totalCount (notes) |  |
| AggregatePetCareAgreements | 1 |  |  |  |  | 1 | record: aggregate, totalCount (petCareAgreements) |  |
| AggregatePets | 1 |  |  |  |  | 1 | record: aggregate, totalCount (pets) |  |
| AggregateSurveyResults | 1 |  |  |  |  | 1 | record: aggregate, totalCount (surveyResults) |  |
| AggregateTasks | 1 |  |  |  |  | 1 | record: aggregate, totalCount (tasks) |  |
| AggregateWorkflowRuns | 1 |  |  |  |  | 1 | record: aggregate, totalCount (workflowRuns) |  |
| FindManyDashboards | 1 |  |  |  |  | 1 | record: find-many (dashboards) |  |
| FindManyDevices | 1 |  |  |  |  | 1 | record: find-many (devices) |  |
| FindManyEckProbes | 1 |  |  |  |  | 1 | record: find-many (eckProbes) |  |
| FindManyEmploymentHistories | 1 |  |  |  |  | 1 | record: find-many (employmentHistories) |  |
| FindManyMessageCampaigns | 1 |  |  |  |  | 1 | record: find-many (messageCampaigns) |  |
| FindManyMessageLists | 1 |  |  |  |  | 1 | record: find-many (messageLists) |  |
| FindManyNotes | 1 |  |  |  |  | 1 | record: find-many (notes) |  |
| FindManyPetCareAgreements | 1 |  |  |  |  | 1 | record: find-many (petCareAgreements) |  |
| FindManyPets | 1 |  |  |  |  | 1 | record: find-many (pets) |  |
| FindManySurveyResults | 1 |  |  |  |  | 1 | record: find-many (surveyResults) |  |
| FindManyWorkflowRuns | 1 |  |  |  |  | 1 | record: find-many (workflowRuns) |  |
| GetCoreWorkflows | 1 |  |  |  |  | 1 | other (coreWorkflows) |  |

#### /manifest.json: 1 distinct operations, 5 requests

| operation | 01 | 02 | 03 | 04 | 05 | total | kind and root fields | answered with errors |
|---|--:|--:|--:|--:|--:|--:|---|--:|
| GET /manifest.json | 1 | 1 | 1 | 1 | 1 | 5 |  |  |

#### /metadata: 39 distinct operations, 540 requests

| operation | 01 | 02 | 03 | 04 | 05 | total | kind and root fields | answered with errors |
|---|--:|--:|--:|--:|--:|--:|---|--:|
| AddQueryToEventStream | 31 | 7 | 52 | 6 | 8 | 104 | mutation: addQueryToEventStream |  |
| RemoveQueryFromEventStream | 29 | 3 | 48 | 2 | 4 | 86 | mutation: removeQueryFromEventStream |  |
| TrackAnalytics | 23 | 5 | 17 | 4 | 6 | 55 | mutation: trackAnalytics |  |
| MyConnectedAccounts | 9 | 3 | 22 | 3 | 3 | 40 | metadata query: myConnectedAccounts |  |
| MyCalendarChannels | 8 | 2 | 21 | 2 | 2 | 35 | metadata query: myCalendarChannels |  |
| MyMessageChannels | 8 | 2 | 21 | 2 | 2 | 35 | metadata query: myMessageChannels |  |
| GetAgentChatChannelSummaries | 3 | 3 | 3 | 3 | 3 | 15 | metadata query: agentChatChannelSummaries |  |
| FindManyTimelineActivityTypes |  |  | 12 |  |  | 12 | metadata query: timelineActivityTypes |  |
| GetAgentChatOpenThreadsSummary | 2 | 2 | 2 | 2 | 2 | 10 | metadata query: agentChatOpenThreadsSummary |  |
| FindOneFrontComponent | 1 | 1 | 4 | 1 | 1 | 8 | metadata query: frontComponent |  |
| GetApplicationSdkClientChecksums | 1 | 1 | 4 | 1 | 1 | 8 | metadata query: applicationSdkClientChecksums |  |
| UpdateViewField |  | 8 |  |  |  | 8 | mutation: updateViewField |  |
| (anonymous) | 1 | 1 | 2 | 1 | 1 | 6 | metadata query: currentUser |  |
| FindOnePageLayout | 2 | 1 | 1 | 1 | 1 | 6 | metadata query: getPageLayout |  |
| FindOnePageLayoutType | 2 | 1 | 1 | 1 | 1 | 6 | metadata query: getPageLayout |  |
| CheckUserExists | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: checkUserExists |  |
| FindAllRecordFormPageLayouts | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: getPageLayouts |  |
| FindAllRecordPageLayouts | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: getPageLayouts |  |
| FindAllViews | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: getViews |  |
| FindFieldsWidgetViews | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: getViews |  |
| FindManyApplications | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: findManyApplications |  |
| FindManyCommandMenuItems | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: commandMenuItems |  |
| FindManyFrontComponents | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: frontComponents |  |
| FindManyLogicFunctions | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: findManyLogicFunctions |  |
| FindManyNavigationMenuItems | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: navigationMenuItems |  |
| FindMinimalMetadata | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: minimalMetadata |  |
| FindTableWidgetViews | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: getViews |  |
| GenerateFrontComponentApplicationTokenPair | 1 | 1 | 1 | 1 | 1 | 5 | mutation: generateFrontComponentApplicationTokenPair |  |
| GetAgentChatChannels | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: agentChatChannels |  |
| getAuthTokensFromLoginToken | 1 | 1 | 1 | 1 | 1 | 5 | mutation: getAuthTokensFromLoginToken |  |
| GetCurrentUser | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: currentUser |  |
| GetLoginTokenFromCredentials | 1 | 1 | 1 | 1 | 1 | 5 | mutation: getLoginTokenFromCredentials |  |
| GetPublicWorkspaceDataByDomain | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: getPublicWorkspaceDataByDomain |  |
| GetRecordPermissions | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: recordPermissions |  |
| ObjectMetadataItems | 1 | 1 | 1 | 1 | 1 | 5 | metadata query: objects |  |
| UpdateView |  |  |  |  | 3 | 3 | mutation: updateView |  |
| CurrentUserSessions | 1 |  |  |  |  | 1 | metadata query: currentUserSessions |  |
| GetAiChatUsage | 1 |  |  |  |  | 1 | metadata query: aiChatUsage, aiChatUserCreditsUsage |  |
| GetIframeWidgetMediaPermissions | 1 |  |  |  |  | 1 | metadata query: getPageLayoutWidget |  |

#### /rest/*: 1 distinct operations, 3 requests

| operation | 01 | 02 | 03 | 04 | 05 | total | kind and root fields | answered with errors |
|---|--:|--:|--:|--:|--:|--:|---|--:|
| GET /rest/devices |  |  | 3 |  |  | 3 |  |  |



## 1c. What the frontend asks for at start-up, before the first list appears

A cold load of `/objects/people` (full navigation, signed in, browser cache disabled; `eck/corpus/tools/coldload.mjs`; times
from the first request). The browser first downloads **1,143 scripts, styles, fonts and images** (the `/assets/*` files: roughly
1,000 JavaScript chunks and 150 stylesheets, through the SSH tunnel about 13 s) and only then starts talking to the API. In order,
leaving out those downloads and the third-party logo requests:

```
cold load of /objects/people: 1168 requests, of which 1143 are scripts, styles, fonts and images (/assets/*, /images/*, ...)
  1  +    0 ms  GET  /objects/people  -> 200 text/html
  2  +  201 ms  GET  /manifest.json  -> 200 application/json
  3  +14241 ms  POST /metadata  {"query":"subscription OnEventSubscription($eventStreamId: S  -> 200 text/event-stream
  4  +14273 ms  POST /metadata  GetCurrentUser  -> 200 application/graphql-response+json
  5  +14274 ms  POST /metadata  FindMinimalMetadata  -> 200 application/graphql-response+json
  6  +14276 ms  POST /metadata  GetPublicWorkspaceDataByDomain  -> 200 application/graphql-response+json
  7  +14277 ms  POST /metadata  FindManyApplications  -> 200 application/graphql-response+json
  8  +14278 ms  POST /metadata  MyConnectedAccounts  -> 200 application/graphql-response+json
  9  +14279 ms  POST /graphql  FindManyAgentChatThreads  -> 200 application/json
 10  +14280 ms  POST /metadata  GetAgentChatChannels  -> 200 application/graphql-response+json
 11  +14281 ms  POST /metadata  GetAgentChatChannelSummaries  -> 200 application/graphql-response+json
 12  +14282 ms  POST /metadata  GetAgentChatOpenThreadsSummary  -> 200 application/graphql-response+json
 13  +14316 ms  POST /metadata  TrackAnalytics  -> 200 application/graphql-response+json
 14  +14349 ms  POST /metadata  AddQueryToEventStream  -> 200 application/graphql-response+json
 15  +14883 ms  POST /metadata  MyMessageChannels  -> 200 application/graphql-response+json
 16  +14883 ms  POST /metadata  MyCalendarChannels  -> 200 application/graphql-response+json
 17  +14884 ms  POST /graphql  AggregatePeople  -> 200 application/json
 18  +14885 ms  POST /graphql  FindManyPeople  -> 200 application/json
 19  +16067 ms  POST /metadata  AddQueryToEventStream  -> 200 application/graphql-response+json
 20  +16968 ms  GET  [twenty-icons.com]/cloudsoftwaregroup.com  -> 404 text/html
 21  +16971 ms  POST /graphql  FindOneWorkspaceMember  -> 200 application/json
 22  +16971 ms  POST /graphql  AggregatePeople  -> 200 application/json
 23  +16972 ms  POST /graphql  AggregatePeople  -> 200 application/json
 24  +16973 ms  POST /graphql  AggregatePeople  -> 200 application/json
 25  +17431 ms  POST /metadata  AddQueryToEventStream  -> null
```

In words: (1) HTML shell, `manifest.json`; (2) the event-stream subscription is opened **first**; (3) a burst of 9-10 metadata
queries in parallel: current user (with the workspaces and the user's own workspace member), the minimal metadata
(objects and fields, names only), the workspace's public data, the installed applications, connected accounts, the agent-chat thread
list (`/graphql`) and channel summaries; (4) `TrackAnalytics`, then the first `AddQueryToEventStream`; (5) the channel lists;
(6) **`AggregatePeople`, then `FindManyPeople` (limit 60) - the first list**; (7) after it: registration of the table's live
query, the signed-in workspace member (`FindOneWorkspaceMember`, three more `AggregatePeople` for the footer cells). The heavy
metadata (`ObjectMetadataItems`, 903 KB; `FindAllViews`, 197 KB; page layouts, command-menu items, field-widget views, 100-230 KB
each) does **not** appear in the reload above (the frontend evidently keeps it in the browser; not investigated); on a first sign-in the order is
`GetPublicWorkspaceDataByDomain`, `CheckUserExists`, `TrackAnalytics`, `GetLoginTokenFromCredentials`, `getAuthTokensFromLoginToken`,
`GetCurrentUser` (344 KB), then `FindMinimalMetadata`, `ObjectMetadataItems`, `FindAllViews`, ... - see `01-navigation.jsonl` lines 1-22.

## 1d. Non-determinism between two replays, and the rules

Replayed twice against the same, unchanged stack. Found, and what was done (all in `eck/corpus/ignore.toml`, each with its reason):

| What | Where | Rule |
|---|---|---|
| a sign-in token minted per call | `GetCurrentUser`: `availableWorkspaces.availableWorkspacesForSignIn[].loginToken` (10 of the 807 replayed requests differ) | **ignore** by path `/data/currentUser/availableWorkspaces/availableWorkspacesForSignIn/*/loginToken` |
| signed file URLs, `/file/files-field/<id>?token=<JWT>` | `FindManyAttachments`: `file[].url` (8 requests) | **normaliser** that replaces the token, so the file path is still compared |
| order of the keys of `data` (`tasks,notes` or `notes,tasks`) | `CombinedFindManyRecords` (3 of 7 requests flipped in the second replay; calling the node alone 8 times gives both orders) | **ignore** at exactly `/data`; without it the pair is `key_order`, which does not fail a run but moves the summary line between `equal` and `key_order` |

The summaries of the two final replays: both `replayed 807 equal 807 key_order 0 unsupported 0 different 0 errors 0`,
`skipped: mutation 271, unparsable 0`; the second line differs only in `ignored differences: 10` and `13` (the three
key-order flips). Not non-deterministic, although it was expected to be: order of rows with equal sort keys (the two sort
columns per table were chosen near-unique and the `position` tie-breaker is always sent). The recording itself is not
reproducible byte for byte: the windows `limit`/`offset` of a scrolled table depend on scroll speed, and the number of
`AggregatePeople` per typed letter on the debounce; replay does not care, every recorded request is replayed as it was.

**A control that found a real problem in the first replay.** The first replay reported `equal 813, different 0`
and was empty: the session was not accepted (see 2c), both servers answered "Authentication required" to everything. It was caught
by sending one recorded request by hand. `eck/corpus/tools/replay.mjs` now refuses to start unless the session reads the
current user from the node.

## 2. Defects and limits found in the recorder, the tester and the proxy

### Recorder (`crm-gateway/src/record.rs`)

1. **It skipped almost everything.** `is_json` accepted only `application/json`; Twenty's server answers a browser that sends
   `Accept: application/graphql-response+json,application/json;q=0.9` with `Content-Type: application/graphql-response+json; charset=utf-8`.
   A first sign-in and one page load recorded **4 requests of about 200 API calls** (37 of the 40 `/metadata` answers and most `/graphql`
   answers were dropped silently). **Fixed**: `is_json` accepts `application/<name>+json`; unit test `media_type_matcher`, integration test
   `a_plus_json_response_type_is_recorded`; FORMAT.md updated.
2. **Once (1) is fixed, the files contain secrets.** The sign-in operations carry the login token, the access token and the
   refresh token (`refreshToken`, valid until 2027-01-18), and the front component's application tokens, as JWTs, in
   response bodies; the password in the request variables of `GetLoginTokenFromCredentials`; signed file URLs carry a token. The
   spec's "never written" list covers headers only. **Fixed**: `render_line` redacts every JWT-shaped substring and the value of any key
   named `password` in both bodies, the path and the query string (`[redacted]`); test `tokens_and_passwords_are_redacted`; FORMAT.md
   updated. Checked on the five files: `grep -rIiE 'sess_|bearer |"cookie"|"authorization"'` finds nothing; no JWT-shaped string; no
   `twenty-session=`; every `"password"` is `[redacted]`; no high-entropy string longer than 31 characters other than UUIDs, cursors (base64 JSON),
   index names and probe record names.
3. Not fixed, noted: a body over 1 MiB is skipped (none was; the largest answer is `ObjectMetadataItems`, about 903 KB, 86 % of the limit -
   **the next upstream release can push it over**, and a corpus without it would silently lose the most important metadata
   request); the SSE stream is not recorded by rule, so the **subscription's request (`OnEventSubscription`) is not in the corpus**
   (its shape is in the table above: the replay tool cannot exercise live updates).
4. The corpus holds the stack's data: names and e-mails of the seeded demo people (`*@example.com`), the probe objects' records.
   Harmless on this stack, as FORMAT.md says; mentioned because the redaction is not a data filter.

### Differential tester (`crm-difftest`)

1. **`--origin` cannot be right for both servers.** The node refuses a cookie-authenticated request whose `Origin` is not the origin
   of its own `Host` (`403 CSRF_ORIGIN_MISMATCH`, "Request origin is not allowed for cookie-authenticated requests": `Host: 127.0.0.1:3411`
   with `Origin: http://localhost:3410` is refused, though 3410 is the configured public address). The tester sends the same `Origin`
   to A and B, each with its own `Host`. Worked around in `replay.mjs`: A is `http://127.0.0.1:3411`, B is the gateway at
   `http://127.0.0.1:3410` **with `--b-header host=127.0.0.1:3411`** (reqwest sends an explicit `Host`; the gateway forwards it
   unchanged, as WP-002 requires), `--origin http://127.0.0.1:3411`. A `--host` / per-target origin option would be cleaner; not done.
2. **A session that is not accepted looks like success.** Both servers answer `200` with `Authentication required` to every request and
   the summary says `equal 813`. The tester cannot know; `replay.mjs` has the control (it reads the current user first).
3. **Secrets in the tester's output.** Differences are printed (truncated to 200 characters) and written untruncated into `--report`;
   where the differing value is a token (the sign-in token of `GetCurrentUser`, signed file URLs) the output and the report hold a live
   token. Seen in this work; the reports were deleted. Suggest masking JWT-shaped values in both, or refusing to write `--report` without
   a flag.
4. It worked as specified otherwise: the normaliser and the path rule with `*`, the exit code, `skipped: mutation`. Replay takes
   about 3 minutes for 807 requests (sequential; the large metadata answers dominate).

### Proxy (`crm-gateway`, WP-002)

No defect found. Observed working with the real server: cookies (one `twenty-session` HttpOnly cookie, set on the answer to
`getAuthTokensFromLoginToken`), `Host` forwarding (decisive for the CSRF check), the event stream held open for the length of a session, 1,100+
parallel-ish asset downloads per cold load without a failed one, gzip'd JavaScript. Not exercised: events
actually flowing, `Expect: 100-continue`, uploads, WebSockets (upstream has none), a restart of the upstream mid-session.

### Other

- Two views of the stack (People columns, the Opportunities board's grouping) were changed while the sessions were being written and **were put back by hand and verified on screen** before the final recordings; the five final sessions
  leave the views as found (each undoes its own changes; `README.md` of the corpus says which mutations they send).
- `eck/UPSTREAM_VERSION` (`twenty/v2.60.0`) does not match the stack under test (v2.59.3).
- The frontend asks for ~1,000 separate JavaScript files on a cold load; behind the owner's SSH tunnel that is 13 s before the first API call.
  Not a gateway matter, but a place where a Rust front can later help (caching headers, HTTP/2); whether the node sends
  long-lived cache headers for them was not checked.
