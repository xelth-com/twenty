# WP-020  GraphQL operation classifier

Phase: 2    Depends on: WP-010    Executor: code worker

## Objective

Decide, for one GraphQL request to `/graphql`, which of three things it is:
record operations we serve, something the Node server can answer, or
something that must be refused. Pure code in `crm-core`.

## Read first

- `eck/docs/ARCHITECTURE.md` - decisions D2 and D4, and section 5.
- `eck/docs/wp/WP-010-metadata-model.md` - section 3, the
  `WorkspaceMetadata::lookup_operation` contract.
- `eck/crates/crm-core/src/metadata/model.rs`,
  `eck/crates/crm-core/src/metadata/naming.rs`.

## Deliverable

```
eck/crates/crm-core/src/lib.rs        pub mod classify;
eck/crates/crm-core/src/classify.rs
```

## Specification

### Where this runs

In production there is no Node server: `Forward` then simply means "not a
record operation", and the request goes to our own handlers for static
fields. In **development mode** (ARCHITECTURE D11, section 5a) a Node server
with empty record tables stands behind our service, `Forward` means "send it
there", and that is the case the rules below are written to keep safe. The
module is the same in both.

### Why three outcomes

Records exist only in our store. The Node server behind us has the same
record API, pointed at tables that are empty. So for a request that touches
records there are exactly two honest answers: ours, or an error. Sending it
to Node would produce a well-formed, plausible, **wrong** answer - an empty
list. Node may only receive requests that cannot touch records.

That makes the dangerous mistake of this module very specific: returning
`Forward` for a request that upstream would treat as a record operation.
Every rule below is shaped to make that impossible, and where the request is
merely unusual the answer is `Refuse`, never `Forward`.

This module looks only at the root of the document. Arguments, nested
selections, permissions and capability modes are other modules' business.

### Types

```rust
pub type Document = graphql_parser::query::Document<'static, String>;

pub const DEFAULT_MAX_ROOT_FIELDS: usize = 20;

pub fn parse(query: &str) -> Result<Document, RefuseReason>;   // Err(ParseError)

pub struct ClassifyOptions<'a> {
    pub max_root_fields: usize,
    /// Names of upstream's STATIC root fields whose answers are computed from
    /// records (for example `search`). Node would answer them from empty
    /// tables, so they must never be forwarded.
    pub record_derived_static_fields: &'a [&'a str],
}

pub fn classify(
    document: &Document,
    operation_name: Option<&str>,
    metadata: &WorkspaceMetadata,
    options: &ClassifyOptions<'_>,
) -> Classification;

pub enum Classification {
    /// Every root field is a record operation we serve.
    Records(RecordRequest),
    /// No root field can be a record operation. Safe to hand to Node.
    Forward,
    /// Involves record operations in a form we do not serve. Answer with an error.
    Refuse(RefuseReason),
}

pub struct RecordRequest {
    pub kind: OperationKind,            // Query or Mutation
    pub definition_index: usize,        // index of the chosen operation in document.definitions
    pub operations: Vec<RecordOperation>,   // one per root field, in document order
}

pub struct RecordOperation {
    pub root_index: usize,      // index of the field in the operation's root selection set
    pub response_key: String,   // the alias if the field has one, otherwise its name
    pub field_name: String,
    pub object_id: Uuid,
    pub method: ResolverMethod,
}

pub enum OperationKind { Query, Mutation }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefuseReason {
    ParseError,
    NoOperation,
    AmbiguousOperation,
    OperationNotFound,
    Subscription,
    OperationDirective,
    RootFragment,
    RootDirective,
    TooManyRootFields,
    MixedRootFields(String),        // the first root field that is not a record operation
    MixedOwnership(String),         // the first root field on a Node-owned object, next to ours
    UnsupportedOperation(String),   // the first root field whose lookup is Refused
    RecordDerivedStaticField(String),   // a static field listed in the options
    MethodKindMismatch(String),
    DuplicateRootField(String),
    DuplicateResponseKey(String),
}
```

`RefuseReason` also gets `pub fn label(&self) -> &'static str` returning a
short stable snake_case name without the payload (`"mixed_root_fields"`), for
use as a metric label and in the error body later.

`parse` uses `graphql_parser::query::parse_query::<String>` and converts the
result to the `'static` form with the parser's own `Document::into_static`.
It must not keep or leak the request text - it runs once per request. (The
first code written from this package leaked a copy of every query to obtain
the `'static` lifetime; the worker could not see that the parser offers the
conversion.) A document that does not parse is refused, not forwarded: we
cannot show that it touches no records.

The parser's syntax tree, for a worker that cannot open the crate
(`graphql-parser` 0.4, module `query`): `Document { definitions }`;
`Definition::Operation(OperationDefinition)` or
`Definition::Fragment(FragmentDefinition)`; `OperationDefinition` is an enum
of `SelectionSet(SelectionSet)`, `Query(Query)`, `Mutation(Mutation)`,
`Subscription(Subscription)`, where the last three carry `name:
Option<String>`, `directives`, `selection_set`; `SelectionSet { items }`;
`Selection::Field(Field)`, `Selection::FragmentSpread(FragmentSpread)`,
`Selection::InlineFragment(InlineFragment)`; `Field { alias, name,
arguments, directives, selection_set }`; `FragmentSpread { fragment_name,
directives }`; `FragmentDefinition { name, selection_set, .. }`.

### "Record-ish"

Some objects are **Node-owned** (ARCHITECTURE section 5a): the Node server
keeps their records itself, in its own database, so a request for them is
correctly answered by Node. `ObjectMetadata::node_owned` carries the flag.

A root field name is **record-ish** - it touches, or may touch, records that
only we hold - when one of these is true:

- `metadata.lookup_operation(name)` is `Found` for an object that is **not**
  Node-owned;
- the lookup is `Refused`;
- the name is listed in `options.record_derived_static_fields`.

A name whose lookup is `Found` for a Node-owned object is a **Node record
field**: not record-ish, safe to forward.
The list is supplied by the caller; which of upstream's static fields belong
on it is established in `eck/docs/upstream/06-what-node-needs-from-records.md`
and is not this module's knowledge.

The **root field names** of an operation are collected by walking its root
selection set and following fragment spreads and inline fragments
recursively (a fragment may contain further fragments; guard against cycles
with a visited set of fragment names; an unknown fragment name contributes
nothing). Directives are ignored for this collection. Upstream flattens
fragments at the root, so a record operation can hide inside one.

### Rules, applied in this order

1. **Choose the operation.** Consider the document's operation definitions
   (queries, mutations, subscriptions, and the bare `{ ... }` shorthand,
   which is a query). Fragment definitions are not operations.
   - `operation_name` given: the operation with that name. An empty string
     is a name like any other.
   - not given: the document must contain exactly one operation.

   If no operation can be chosen, look at **all** operations in the
   document: if any of them has a record-ish root field name, the result is
   `Refuse` with `OperationNotFound` (a name was given), `AmbiguousOperation`
   (several operations, no name) or `NoOperation` (none). Otherwise the
   result is `Forward`.
2. Collect the chosen operation's root field names. **If none is record-ish,
   the result is `Forward`** - whatever else is unusual about the request.
   This is the path of every request for upstream's static fields.
3. From here on at least one root field is record-ish, and the request must
   be plain to be served. The first rule that fails decides the reason:
   1. a subscription is `Subscription`;
   2. an operation that carries directives is `OperationDirective`;
   3. a root selection that is a fragment spread or an inline fragment is
      `RootFragment`;
   4. more than `max_root_fields` root fields is `TooManyRootFields`
      (upstream's limit is `GRAPHQL_MAX_ROOT_RESOLVERS`, default 20);
   5. then, for each root field in order:
      - a field with one or more directives is `RootDirective`;
      - lookup `NotARecordOperation` and the name is listed in
        `record_derived_static_fields`: `RecordDerivedStaticField(name)`;
      - lookup `NotARecordOperation` otherwise: `MixedRootFields(name)`
        (upstream refuses to mix its static fields with record operations);
      - lookup `Found` for a Node-owned object: `MixedOwnership(name)` - one
        request would need both stores;
      - lookup `Refused` is `UnsupportedOperation(name)`;
      - the method must fit the operation kind: a read method
        (`ResolverMethod::is_read`) in a query, any other method in a
        mutation; otherwise `MethodKindMismatch(name)`;
      - the field **name** must not repeat one already seen, even under a
        different alias, else `DuplicateRootField(name)` (upstream refuses
        `{ a: people {..} b: people {..} }`);
      - the response key (alias or name) must not repeat one already seen,
        else `DuplicateResponseKey(key)`.
4. Every root field passed: return `Records`.

Two things upstream does that this module deliberately does not copy:
upstream does not care whether a read operation stands in a `query` or a
`mutation`, and it executes record operations found inside root fragments.
We refuse both. One thing this module cannot see: a document that
`graphql-parser` accepts and upstream's parser (graphql-js) rejects. The
differential tester covers that; do not try to pre-empt it here.

## Acceptance

`cargo test -p crm-core` from `eck/`, plus `fmt`, `clippy -D warnings`, the
`cargo tree` check of WP-001 and `check-fork-diff.sh`.

Tests use a `WorkspaceMetadata` fixture with two active objects, `person` /
`people` and `company` / `companies`, one **inactive** object `rocket` /
`rockets`, and one active **Node-owned** object `workspaceMember` /
`workspaceMembers`, each with an `id` field. Unless the row says otherwise the options
are `max_root_fields = DEFAULT_MAX_ROOT_FIELDS` and
`record_derived_static_fields = ["search"]`.

| # | Document (operation name) | Expected |
|---|---|---|
| 1 | `{ people { edges { node { id } } } }` | `Records`, kind Query, one operation: `people`, FindMany, response key `people`, root index 0 |
| 2 | `query Q { people { edges { node { id } } } company(filter: {id: {eq: "x"}}) { id } }` | `Records` with two operations in order: FindMany on person, FindOne on company |
| 3 | `{ list: people { edges { node { id } } } }` | response key `list`, field name `people` |
| 4 | `mutation { createPerson(data: {}) { id } }` | `Records`, kind Mutation, CreateOne |
| 5 | `{ peopleGroupBy(groupBy: []) { __typename } }` | `Records`, GroupBy |
| 6 | `{ search(searchInput: "a") { edges { node { recordId } } } }` | `Refuse(RecordDerivedStaticField("search"))` |
| 6a | the same document, `record_derived_static_fields = []` | `Forward` |
| 6b | `{ currentUser { id } }` | `Forward` |
| 7 | `{ __typename }` | `Forward` |
| 8 | `{ ...F } fragment F on Query { currentUser { id } }` | `Forward` (fragments are followed; nothing record-ish) |
| 9 | `{ currentUser @include(if: true) { id } }` | `Forward` |
| 10 | `subscription { onEvent { id } }` | `Forward` |
| 11 | `query A { currentUser { id } } query B { clientConfig { id } }`, no name | `Forward` (cannot choose, nothing record-ish anywhere) |
| 12 | `{ people { id } currentUser { id } }` | `Refuse(MixedRootFields("currentUser"))` |
| 12a | `{ people { id } search(searchInput: "a") { edges { node { recordId } } } }` | `Refuse(RecordDerivedStaticField("search"))` |
| 12b | `{ ...F } fragment F on Query { search(searchInput: "a") { edges { node { recordId } } } }` | `Refuse(RootFragment)` (a listed static field is record-ish, also inside a fragment) |
| 12c | `{ workspaceMembers { edges { node { id } } } }` | `Forward` (Node holds these records) |
| 12d | `mutation { updateWorkspaceMember(id: "x", data: {}) { id } }` | `Forward` |
| 12e | `{ workspaceMembers { id } currentUser { id } }` | `Forward` (nothing record-ish; Node applies its own rule about mixing) |
| 12f | `{ people { id } workspaceMembers { id } }` | `Refuse(MixedOwnership("workspaceMembers"))` |
| 12g | `{ workspaceMembers { id } people { id } }` | `Refuse(MixedOwnership("workspaceMembers"))` |
| 12h | `{ ...F } fragment F on Query { workspaceMembers { id } }` | `Forward` |
| 13 | `{ rockets { id } }` | `Refuse(UnsupportedOperation("rockets"))` |
| 14 | `{ People { id } }` | `Refuse(UnsupportedOperation("People"))` |
| 15 | `subscription { people { id } }` | `Refuse(Subscription)` |
| 16 | `query A { people { id } } query B { companies { id } }`, no name | `Refuse(AmbiguousOperation)` |
| 17 | same document, name `B` | `Records`, FindMany on company, definition index 1 |
| 18 | same document, name `C` | `Refuse(OperationNotFound)` |
| 19 | same document, name `""` | `Refuse(OperationNotFound)` |
| 20 | `query A { currentUser { id } } query B { people { id } }`, no name | `Refuse(AmbiguousOperation)` (record-ish in another operation) |
| 21 | `{ ...F } fragment F on Query { people { id } }` | `Refuse(RootFragment)` |
| 22 | `{ ... on Query { ...F } } fragment F on Query { people { id } }` | `Refuse(RootFragment)` (nested fragments are followed) |
| 23 | `{ ...A } fragment A on Query { ...B } fragment B on Query { ...A }` | `Forward`, and the test terminates (cycle guard) |
| 24 | `{ people @include(if: true) { id } }` | `Refuse(RootDirective)` |
| 25 | `query @live { people { id } }` | `Refuse(OperationDirective)` |
| 26 | `query { createPerson(data: {}) { id } }` | `Refuse(MethodKindMismatch("createPerson"))` |
| 27 | `mutation { people { id } }` | `Refuse(MethodKindMismatch("people"))` |
| 28 | `{ a: people { id } a: companies { id } }` | `Refuse(DuplicateResponseKey("a"))` |
| 29 | `{ a: people { id } b: people { id } }` | `Refuse(DuplicateRootField("people"))` |
| 30 | `{ people { id } people { id } }` | `Refuse(DuplicateRootField("people"))` |
| 31 | 21 root fields `f1: people { id }` ... `f21: people { id }`, limit 20 | `Refuse(TooManyRootFields)` - the limit is checked before the fields are examined |
| 32 | the same document, limit 21 | `Refuse(DuplicateRootField("people"))` |
| 33 | `{ people { ` (truncated) | `parse` returns `Err(ParseError)` |
| 34 | `fragment F on Person { id }` only | `Forward` (no operation, nothing record-ish) |
| 35 | `fragment F on Query { people { id } }` only | `Forward` - a fragment that no operation uses is not a root field of any operation |

Also test that every `RefuseReason` variant has a distinct, non-empty
`label()`.

## Out of scope

Arguments, variables, nested selections, fragments below the root - the
planners read those from the same parsed document using `definition_index`
and `root_index`. HTTP, JSON bodies, batching, the shape of the error sent to
the client. Capability modes and permissions.

A note for those later packages, recorded here so it is not lost: upstream
executes all root fields of one request **in parallel**, mutations included,
and assembles the result by response key. Nothing downstream may assume the
GraphQL rule that mutations run one after another.
