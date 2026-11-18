# WP-020  GraphQL operation classifier

Phase: 2    Depends on: WP-010    Executor: code worker

## Objective

Decide, for one GraphQL request to `/graphql`, whether every root field is a
workspace record operation the gateway could consider answering - and if not,
say why it must be forwarded. Pure code in `crm-core`.

## Read first

- `eck/docs/ARCHITECTURE.md` - decision D4 and section 5 ("Classifying
  `POST /graphql`").
- `eck/docs/wp/WP-010-metadata-model.md` - section 3, the
  `WorkspaceMetadata::resolve_operation` contract.
- `eck/crates/crm-core/src/metadata/model.rs`,
  `eck/crates/crm-core/src/metadata/naming.rs`.

## Deliverable

```
eck/crates/crm-core/src/lib.rs        pub mod classify;
eck/crates/crm-core/src/classify.rs
```

## Specification

This module answers one question and makes no other decision. It does not
look at arguments, selections below the root, permissions or capability
modes. Its bias is fixed: **whenever something is unusual, forward.**
Forwarding is always correct; a wrong `Records` verdict is a bug.

### Types

```rust
pub type Document = graphql_parser::query::Document<'static, String>;

pub fn parse(query: &str) -> Result<Document, ForwardReason>;   // Err(ParseError)

pub fn classify(
    document: &Document,
    operation_name: Option<&str>,
    metadata: &WorkspaceMetadata,
) -> Classification;

pub enum Classification {
    Records(RecordRequest),
    Forward(ForwardReason),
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
pub enum ForwardReason {
    ParseError,
    NoOperation,
    AmbiguousOperation,
    OperationNotFound,
    Subscription,
    OperationDirective,
    RootFragment,
    RootDirective,
    UnknownRootField(String),
    MethodKindMismatch(String),
    DuplicateResponseKey(String),
}
```

`ForwardReason` also gets `pub fn label(&self) -> &'static str` returning a
short stable snake_case name without the payload (`"unknown_root_field"`),
for use as a metric label later.

`parse` uses `graphql_parser::parse_query::<String>` and converts the result
to the `'static` form.

### Rules, applied in this order

1. **Choose the operation.** Consider the document's operation definitions
   (queries, mutations, subscriptions, and the bare `{ ... }` shorthand,
   which is a query). Fragment definitions are not operations.
   - `operation_name` given: the operation with that name, else
     `OperationNotFound`.
   - not given: the document must contain exactly one operation; none is
     `NoOperation`, more than one is `AmbiguousOperation`.
2. A subscription is `Subscription`.
3. An operation that carries directives is `OperationDirective`.
4. Walk the root selection set in order. For each item:
   - a fragment spread or an inline fragment is `RootFragment`;
   - a field with one or more directives is `RootDirective`;
   - look the field's **name** (not its alias) up with
     `metadata.resolve_operation`. No match is `UnknownRootField(name)`. This
     is the common case: `__typename`, introspection fields and upstream's
     own static fields such as `search` all end here;
   - the method must fit the operation kind: a read method
     (`ResolverMethod::is_read`) in a query, any other method in a mutation.
     Otherwise `MethodKindMismatch(name)`;
   - the response key (alias or name) must not repeat one already seen in
     this root selection set, else `DuplicateResponseKey(key)`.
5. If every root field passed, return `Records`.

The first rule that fails decides the reason; do not collect several.

## Acceptance

`cargo test -p crm-core` from `eck/`, plus `fmt`, `clippy -D warnings`, the
`cargo tree` check of WP-001 and `check-fork-diff.sh`.

Tests use a `WorkspaceMetadata` fixture with two active objects, `person` /
`people` and `company` / `companies`, each with an `id` field.

| # | Document (operation name) | Expected |
|---|---|---|
| 1 | `{ people { edges { node { id } } } }` | `Records`, kind Query, one operation: `people`, FindMany, response key `people`, root index 0 |
| 2 | `query Q { people { edges { node { id } } } company(filter: {id: {eq: "x"}}) { id } }` | `Records` with two operations in order: FindMany on person, FindOne on company |
| 3 | `{ list: people { edges { node { id } } } }` | response key `list`, field name `people` |
| 4 | `mutation { createPerson(data: {}) { id } }` | `Records`, kind Mutation, CreateOne |
| 5 | `{ peopleGroupBy(groupBy: []) { __typename } }` | `Records`, GroupBy |
| 6 | `{ people { edges { node { id } } } search(searchInput: "a") { edges { node { recordId } } } }` | `Forward(UnknownRootField("search"))` |
| 7 | `{ __typename }` | `Forward(UnknownRootField("__typename"))` |
| 8 | `subscription { people { id } }` | `Forward(Subscription)` |
| 9 | `query A { people { id } } query B { companies { id } }`, no name | `Forward(AmbiguousOperation)` |
| 10 | same document, name `B` | `Records`, FindMany on company, definition index 1 |
| 11 | same document, name `C` | `Forward(OperationNotFound)` |
| 12 | `{ ...F } fragment F on Query { people { id } }` | `Forward(RootFragment)` |
| 13 | `{ people @include(if: true) { id } }` | `Forward(RootDirective)` |
| 14 | `query @live { people { id } }` | `Forward(OperationDirective)` |
| 15 | `query { createPerson(data: {}) { id } }` | `Forward(MethodKindMismatch("createPerson"))` |
| 16 | `mutation { people { id } }` | `Forward(MethodKindMismatch("people"))` |
| 17 | `{ a: people { id } a: companies { id } }` | `Forward(DuplicateResponseKey("a"))` |
| 18 | `{ people { ` (truncated) | `parse` returns `Err(ParseError)` |
| 19 | `fragment F on Person { id }` only | `Forward(NoOperation)` |

Also test that every `ForwardReason` variant has a distinct, non-empty
`label()`.

## Out of scope

Arguments, variables, nested selections, fragments below the root - the
planners (WP-022 to WP-024) read those from the same parsed document using
`definition_index` and `root_index`. HTTP, JSON bodies, batching. Capability
modes and permissions.
