//! The GraphQL request classifier of WP-020. For one parsed request to
//! `/graphql` it decides between the three honest answers: every root field
//! is a record operation we serve (`Records`), no root field can be a
//! record operation so the Node server may answer it (`Forward`), or the
//! request touches records in a form we do not serve (`Refuse`).
//!
//! Only the root of the document is examined; arguments, nested selections,
//! permissions and capability modes are other modules' business.

use std::collections::{HashMap, HashSet};

use graphql_parser::query::{
    Definition, Directive, Field, FragmentDefinition, OperationDefinition, Selection, SelectionSet,
};
use uuid::Uuid;

use crate::metadata::model::{OperationLookup, WorkspaceMetadata};
use crate::metadata::naming::ResolverMethod;

/// A parsed query document with owned strings: `graphql_parser`'s document
/// for the `String` text type, at `'static`.
pub type Document = graphql_parser::query::Document<'static, String>;

/// Upstream's `GRAPHQL_MAX_ROOT_RESOLVERS` default.
pub const DEFAULT_MAX_ROOT_FIELDS: usize = 20;

/// The fragment definitions of a document by name, borrowed from it.
type FragmentMap<'d> = HashMap<&'d str, &'d FragmentDefinition<'static, String>>;

/// Parses a query into the `'static` document form, or refuses it. A
/// document that does not parse is refused, not forwarded: we cannot show
/// that it touches no records.
///
/// With the `String` text type the parsed document owns all its text; its
/// lifetime parameter is tied to the input only nominally, and
/// `Document::into_static` drops that tie. Nothing is kept from `query`
/// after this function returns - it is called once per request.
pub fn parse(query: &str) -> Result<Document, RefuseReason> {
    graphql_parser::query::parse_query::<String>(query)
        .map(|document| document.into_static())
        .map_err(|_| RefuseReason::ParseError)
}

/// An operation's name, or `None` for the bare `{ ... }` shorthand, which
/// carries none.
fn operation_name<'a>(operation: &'a OperationDefinition<'static, String>) -> Option<&'a str> {
    match operation {
        OperationDefinition::SelectionSet(_) => None,
        OperationDefinition::Query(query) => query.name.as_deref(),
        OperationDefinition::Mutation(mutation) => mutation.name.as_deref(),
        OperationDefinition::Subscription(subscription) => subscription.name.as_deref(),
    }
}

/// An operation's directives; the bare shorthand has none.
fn operation_directives<'a>(
    operation: &'a OperationDefinition<'static, String>,
) -> &'a [Directive<'static, String>] {
    match operation {
        OperationDefinition::SelectionSet(_) => &[],
        OperationDefinition::Query(query) => &query.directives,
        OperationDefinition::Mutation(mutation) => &mutation.directives,
        OperationDefinition::Subscription(subscription) => &subscription.directives,
    }
}

/// An operation's root selection set, whatever shape it was written in.
fn operation_selection_set<'d>(
    operation: &'d OperationDefinition<'static, String>,
) -> &'d SelectionSet<'static, String> {
    match operation {
        OperationDefinition::SelectionSet(selection_set) => selection_set,
        OperationDefinition::Query(query) => &query.selection_set,
        OperationDefinition::Mutation(mutation) => &mutation.selection_set,
        OperationDefinition::Subscription(subscription) => &subscription.selection_set,
    }
}

/// Whether the operation is a subscription.
fn is_subscription(operation: &OperationDefinition<'static, String>) -> bool {
    matches!(operation, OperationDefinition::Subscription(_))
}

/// The operation kind we serve: the bare shorthand is a query.
fn operation_kind(operation: &OperationDefinition<'static, String>) -> OperationKind {
    match operation {
        OperationDefinition::Mutation(_) => OperationKind::Mutation,
        _ => OperationKind::Query,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifyOptions<'a> {
    /// The maximum number of root fields served in one request; upstream's
    /// limit is `GRAPHQL_MAX_ROOT_RESOLVERS`, default 20.
    pub max_root_fields: usize,
    /// Names of upstream's STATIC root fields whose answers are computed
    /// from records (for example `search`). Node would answer them from
    /// empty tables, so they must never be forwarded.
    pub record_derived_static_fields: &'a [&'a str],
}

/// Decides for one parsed request which of the three answers it is.
pub fn classify(
    document: &Document,
    operation_name: Option<&str>,
    metadata: &WorkspaceMetadata,
    options: &ClassifyOptions<'_>,
) -> Classification {
    let fragments = fragment_definitions(document);
    let operations: Vec<(usize, &OperationDefinition<'static, String>)> = document
        .definitions
        .iter()
        .enumerate()
        .filter_map(|(index, definition)| match definition {
            Definition::Operation(operation) => Some((index, operation)),
            _ => None,
        })
        .collect();

    // 1. Choose the operation. An empty name is a name like any other;
    //    without a name the document must contain exactly one operation.
    let chosen = match operation_name {
        Some(name) => operations
            .iter()
            .find(|(_, operation)| crate::classify::operation_name(operation) == Some(name))
            .copied(),
        None => {
            if operations.len() == 1 {
                operations.first().copied()
            } else {
                None
            }
        }
    };

    let Some((definition_index, operation)) = chosen else {
        // No operation can be chosen. Look at all operations of the
        // document: if any has a record-ish root field name the request is
        // refused with the reason for why choosing failed; otherwise it
        // cannot touch records and is Node's.
        let unchoosable = match operation_name {
            Some(_) => RefuseReason::OperationNotFound,
            None if operations.len() > 1 => RefuseReason::AmbiguousOperation,
            None => RefuseReason::NoOperation,
        };
        let recordish = operations
            .iter()
            .copied()
            .any(|(_, op)| operation_is_recordish(op, &fragments, metadata, options));
        if recordish {
            return Classification::Refuse(unchoosable);
        }
        return Classification::Forward;
    };

    // 2. Nothing record-ish at the root: whatever else is unusual about
    //    the request, Node may answer it.
    if !operation_is_recordish(operation, &fragments, metadata, options) {
        return Classification::Forward;
    }

    let selection_set = operation_selection_set(operation);

    // 3. At least one root field is record-ish: the request must be plain
    //    to be served. The first failing rule decides the reason.
    if is_subscription(operation) {
        return Classification::Refuse(RefuseReason::Subscription);
    }
    if !operation_directives(operation).is_empty() {
        return Classification::Refuse(RefuseReason::OperationDirective);
    }
    if selection_set
        .items
        .iter()
        .any(|item| !matches!(item, Selection::Field(_)))
    {
        return Classification::Refuse(RefuseReason::RootFragment);
    }
    if selection_set.items.len() > options.max_root_fields {
        return Classification::Refuse(RefuseReason::TooManyRootFields);
    }

    let kind = operation_kind(operation);
    if let Some(request) = static_request(selection_set, definition_index, options) {
        if kind == OperationKind::Query {
            return Classification::RecordDerived(request);
        }
    }
    let mut served: Vec<RecordOperation> = Vec::with_capacity(selection_set.items.len());
    let mut seen_field_names: HashSet<&str> = HashSet::new();
    let mut seen_response_keys: HashSet<&str> = HashSet::new();

    for (root_index, item) in selection_set.items.iter().enumerate() {
        // Root fragments were refused above; every item is a field.
        let Selection::Field(field) = item else {
            continue;
        };
        if !field.directives.is_empty() {
            return Classification::Refuse(RefuseReason::RootDirective);
        }
        let name = field.name.as_str();
        match metadata.lookup_operation(name) {
            OperationLookup::NotARecordOperation => {
                let reason = if options.record_derived_static_fields.contains(&name) {
                    RefuseReason::RecordDerivedStaticField(name.to_string())
                } else {
                    RefuseReason::MixedRootFields(name.to_string())
                };
                return Classification::Refuse(reason);
            }
            OperationLookup::Refused => {
                return Classification::Refuse(RefuseReason::UnsupportedOperation(
                    name.to_string(),
                ));
            }
            OperationLookup::Found(object, method) => {
                if object.node_owned {
                    return Classification::Refuse(RefuseReason::MixedOwnership(name.to_string()));
                }
                if method.is_read() != matches!(kind, OperationKind::Query) {
                    return Classification::Refuse(RefuseReason::MethodKindMismatch(
                        name.to_string(),
                    ));
                }
                let response_key = field.alias.as_deref().unwrap_or(name);
                if !seen_field_names.insert(name) {
                    return Classification::Refuse(RefuseReason::DuplicateRootField(
                        name.to_string(),
                    ));
                }
                if !seen_response_keys.insert(response_key) {
                    return Classification::Refuse(RefuseReason::DuplicateResponseKey(
                        response_key.to_string(),
                    ));
                }
                served.push(RecordOperation {
                    root_index,
                    response_key: response_key.to_string(),
                    field_name: name.to_string(),
                    object_id: object.id,
                    method,
                });
            }
        }
    }

    // 4. Every root field passed.
    Classification::Records(RecordRequest {
        kind,
        definition_index,
        operations: served,
    })
}

/// The request when its only root field is one of the listed static fields.
fn static_request(
    selection_set: &SelectionSet<'static, String>,
    definition_index: usize,
    options: &ClassifyOptions<'_>,
) -> Option<StaticRequest> {
    let [Selection::Field(field)] = selection_set.items.as_slice() else {
        return None;
    };
    let name = field.name.as_str();
    let listed = options.record_derived_static_fields.contains(&name);
    (listed && field.directives.is_empty()).then(|| StaticRequest {
        definition_index,
        response_key: field.alias.as_deref().unwrap_or(name).to_string(),
        field_name: name.to_string(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Classification {
    /// Every root field is a record operation we serve.
    Records(RecordRequest),
    /// The only root field is a static field whose answer is computed from records (`search`).
    RecordDerived(StaticRequest),
    /// No root field can be a record operation. Safe to hand to Node.
    Forward,
    /// Involves record operations in a form we do not serve. Answer with an
    /// error.
    Refuse(RefuseReason),
}

/// A query of one static root field whose answer is computed from records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticRequest {
    /// Index of the chosen operation in `document.definitions`.
    pub definition_index: usize,
    /// The alias if the field has one, otherwise its name.
    pub response_key: String,
    pub field_name: String,
}

impl StaticRequest {
    /// The root field in the document the request was classified from.
    pub fn root_field<'d>(&self, document: &'d Document) -> Option<&'d Field<'static, String>> {
        let Definition::Operation(operation) = document.definitions.get(self.definition_index)?
        else {
            return None;
        };
        match operation_selection_set(operation).items.first()? {
            Selection::Field(field) => Some(field),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordRequest {
    /// Query or Mutation.
    pub kind: OperationKind,
    /// Index of the chosen operation in `document.definitions`.
    pub definition_index: usize,
    /// One per root field, in document order.
    pub operations: Vec<RecordOperation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordOperation {
    /// Index of the field in the operation's root selection set.
    pub root_index: usize,
    /// The alias if the field has one, otherwise its name.
    pub response_key: String,
    pub field_name: String,
    pub object_id: Uuid,
    pub method: ResolverMethod,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperationKind {
    Query,
    Mutation,
}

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
    /// The first root field that is not a record operation.
    MixedRootFields(String),
    /// The first root field on a Node-owned object, next to ours.
    MixedOwnership(String),
    /// The first root field whose lookup is Refused.
    UnsupportedOperation(String),
    /// A static field listed in the options.
    RecordDerivedStaticField(String),
    MethodKindMismatch(String),
    DuplicateRootField(String),
    DuplicateResponseKey(String),
}

impl RefuseReason {
    /// A short stable snake_case name without the payload, for use as a
    /// metric label and in the error body later.
    pub fn label(&self) -> &'static str {
        match self {
            RefuseReason::ParseError => "parse_error",
            RefuseReason::NoOperation => "no_operation",
            RefuseReason::AmbiguousOperation => "ambiguous_operation",
            RefuseReason::OperationNotFound => "operation_not_found",
            RefuseReason::Subscription => "subscription",
            RefuseReason::OperationDirective => "operation_directive",
            RefuseReason::RootFragment => "root_fragment",
            RefuseReason::RootDirective => "root_directive",
            RefuseReason::TooManyRootFields => "too_many_root_fields",
            RefuseReason::MixedRootFields(_) => "mixed_root_fields",
            RefuseReason::MixedOwnership(_) => "mixed_ownership",
            RefuseReason::UnsupportedOperation(_) => "unsupported_operation",
            RefuseReason::RecordDerivedStaticField(_) => "record_derived_static_field",
            RefuseReason::MethodKindMismatch(_) => "method_kind_mismatch",
            RefuseReason::DuplicateRootField(_) => "duplicate_root_field",
            RefuseReason::DuplicateResponseKey(_) => "duplicate_response_key",
        }
    }
}

/// A root field name is record-ish - it touches, or may touch, records that
/// only we hold - when the lookup is `Found` for an object that is not
/// Node-owned, when the lookup is `Refused`, or when the name is listed in
/// the options. A `Found` for a Node-owned object is a Node record field:
/// not record-ish, safe to forward.
fn is_recordish(name: &str, metadata: &WorkspaceMetadata, options: &ClassifyOptions<'_>) -> bool {
    if options.record_derived_static_fields.contains(&name) {
        return true;
    }
    match metadata.lookup_operation(name) {
        OperationLookup::Found(object, _) => !object.node_owned,
        OperationLookup::Refused => true,
        OperationLookup::NotARecordOperation => false,
    }
}

/// Whether any root field name of the operation (fragments at the root
/// followed) is record-ish.
fn operation_is_recordish<'d>(
    operation: &'d OperationDefinition<'static, String>,
    fragments: &FragmentMap<'d>,
    metadata: &WorkspaceMetadata,
    options: &ClassifyOptions<'_>,
) -> bool {
    let names = operation_field_names(operation, fragments);
    names
        .iter()
        .any(|&name| is_recordish(name, metadata, options))
}

fn fragment_definitions(document: &Document) -> FragmentMap<'_> {
    document
        .definitions
        .iter()
        .filter_map(|definition| match definition {
            Definition::Fragment(fragment) => Some((fragment.name.as_str(), fragment)),
            _ => None,
        })
        .collect()
}

/// The root field names of an operation, walking fragment spreads and
/// inline fragments recursively: a fragment may contain further fragments.
/// A visited set of fragment names guards against cycles; an unknown
/// fragment name contributes nothing. Directives are ignored.
fn operation_field_names<'d>(
    operation: &'d OperationDefinition<'static, String>,
    fragments: &FragmentMap<'d>,
) -> Vec<&'d str> {
    let mut names = Vec::new();
    let mut visited: HashSet<&'d str> = HashSet::new();
    collect_field_names(
        operation_selection_set(operation),
        fragments,
        &mut visited,
        &mut names,
    );
    names
}

fn collect_field_names<'d>(
    selection_set: &'d SelectionSet<'static, String>,
    fragments: &FragmentMap<'d>,
    visited: &mut HashSet<&'d str>,
    names: &mut Vec<&'d str>,
) {
    for item in &selection_set.items {
        match item {
            Selection::Field(field) => names.push(field.name.as_str()),
            Selection::InlineFragment(inline) => {
                collect_field_names(&inline.selection_set, fragments, visited, names);
            }
            Selection::FragmentSpread(spread) => {
                let spread_name = spread.fragment_name.as_str();
                if visited.insert(spread_name) {
                    if let Some(fragment) = fragments.get(spread_name) {
                        collect_field_names(&fragment.selection_set, fragments, visited, names);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::model::{FieldMetadata, ObjectMetadata};
    use crate::metadata::FieldType;

    fn id_field(field_id: u128) -> FieldMetadata {
        FieldMetadata {
            id: Uuid::from_u128(field_id),
            universal_identifier: "idField".to_string(),
            name: "id".to_string(),
            field_type: FieldType::Uuid,
            is_nullable: true,
            is_active: true,
            default_value: None,
            options: None,
            settings: None,
            relation: None,
        }
    }

    fn object(
        id: u128,
        name_singular: &str,
        name_plural: &str,
        is_active: bool,
        node_owned: bool,
    ) -> ObjectMetadata {
        ObjectMetadata {
            id: Uuid::from_u128(id),
            name_singular: name_singular.to_string(),
            name_plural: name_plural.to_string(),
            is_active,
            is_system: false,
            is_standard_app: true,
            node_owned,
            fields: vec![id_field(id * 10 + 1)],
        }
    }

    fn metadata() -> WorkspaceMetadata {
        WorkspaceMetadata::new(
            Uuid::parse_str("20202020-1c25-4d02-bf25-6aeccf7ea419").unwrap(),
            vec![
                object(1, "person", "people", true, false),
                object(2, "company", "companies", true, false),
                object(3, "rocket", "rockets", false, false),
                object(4, "workspaceMember", "workspaceMembers", true, true),
            ],
        )
    }

    fn options() -> ClassifyOptions<'static> {
        ClassifyOptions {
            max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
            record_derived_static_fields: &["search"],
        }
    }

    fn classify_default(document: &Document, operation_name: Option<&str>) -> Classification {
        classify(document, operation_name, &metadata(), &options())
    }

    fn refuse(query: &str) -> RefuseReason {
        refuse_with(query, None, options())
    }

    fn refuse_with(
        query: &str,
        operation_name: Option<&str>,
        options: ClassifyOptions<'static>,
    ) -> RefuseReason {
        let document = parse(query).expect("document parses");
        match classify(&document, operation_name, &metadata(), &options) {
            Classification::Refuse(reason) => reason,
            other => panic!("expected Refuse, got {:?}", other),
        }
    }

    fn forward(query: &str) {
        let document = parse(query).expect("document parses");
        assert_eq!(
            classify_default(&document, None),
            Classification::Forward,
            "query: {}",
            query
        );
    }

    fn records(query: &str) -> RecordRequest {
        records_with(query, None)
    }

    fn records_with(query: &str, operation_name: Option<&str>) -> RecordRequest {
        let document = parse(query).expect("document parses");
        match classify_default(&document, operation_name) {
            Classification::Records(request) => request,
            other => panic!("expected Records, got {:?}", other),
        }
    }

    #[test]
    fn row_01_single_find_many() {
        let request = records("{ people { edges { node { id } } } }");
        assert_eq!(request.kind, OperationKind::Query);
        assert_eq!(request.definition_index, 0);
        assert_eq!(request.operations.len(), 1);
        assert_eq!(
            request.operations[0],
            RecordOperation {
                root_index: 0,
                response_key: "people".to_string(),
                field_name: "people".to_string(),
                object_id: Uuid::from_u128(1),
                method: ResolverMethod::FindMany,
            }
        );
    }

    #[test]
    fn row_02_two_record_fields_in_document_order() {
        let query = r#"query Q {
            people { edges { node { id } } }
            company(filter: {id: {eq: "x"}}) { id }
        }"#;
        let request = records(query);
        assert_eq!(request.kind, OperationKind::Query);
        assert_eq!(request.definition_index, 0);
        assert_eq!(request.operations.len(), 2);
        assert_eq!(
            request.operations[0],
            RecordOperation {
                root_index: 0,
                response_key: "people".to_string(),
                field_name: "people".to_string(),
                object_id: Uuid::from_u128(1),
                method: ResolverMethod::FindMany,
            }
        );
        assert_eq!(
            request.operations[1],
            RecordOperation {
                root_index: 1,
                response_key: "company".to_string(),
                field_name: "company".to_string(),
                object_id: Uuid::from_u128(2),
                method: ResolverMethod::FindOne,
            }
        );
    }

    #[test]
    fn row_03_alias_is_the_response_key() {
        let request = records("{ list: people { edges { node { id } } } }");
        assert_eq!(request.operations.len(), 1);
        assert_eq!(request.operations[0].response_key, "list");
        assert_eq!(request.operations[0].field_name, "people");
    }

    #[test]
    fn row_04_mutation_create_one() {
        let request = records("mutation { createPerson(data: {}) { id } }");
        assert_eq!(request.kind, OperationKind::Mutation);
        assert_eq!(request.definition_index, 0);
        assert_eq!(
            request.operations[0],
            RecordOperation {
                root_index: 0,
                response_key: "createPerson".to_string(),
                field_name: "createPerson".to_string(),
                object_id: Uuid::from_u128(1),
                method: ResolverMethod::CreateOne,
            }
        );
    }

    #[test]
    fn row_05_group_by() {
        let request = records("{ peopleGroupBy(groupBy: []) { __typename } }");
        assert_eq!(request.operations.len(), 1);
        assert_eq!(request.operations[0].field_name, "peopleGroupBy");
        assert_eq!(request.operations[0].method, ResolverMethod::GroupBy);
    }

    #[test]
    fn row_06_search_is_record_derived() {
        let query = r#"{ search(searchInput: "a") { edges { node { recordId } } } }"#;
        let document = parse(query).expect("document parses");
        let Classification::RecordDerived(request) = classify_default(&document, None) else {
            panic!("expected RecordDerived");
        };
        assert_eq!(request.response_key, "search");
        let field = request.root_field(&document);
        assert_eq!(field.map(|field| field.name.as_str()), Some("search"));
    }

    #[test]
    fn row_06c_search_beside_another_field_is_refused() {
        assert_eq!(
            refuse(
                r#"{ a: search(searchInput: "a", limit: 1) { edges { cursor } } b: search(searchInput: "b", limit: 1) { edges { cursor } } }"#
            ),
            RefuseReason::RecordDerivedStaticField("search".to_string())
        );
        assert_eq!(
            refuse(
                r#"{ search(searchInput: "a") { edges { cursor } } people { edges { node { id } } } }"#
            ),
            RefuseReason::RecordDerivedStaticField("search".to_string())
        );
        assert_eq!(
            refuse(r#"mutation { search(searchInput: "a") { edges { cursor } } }"#),
            RefuseReason::RecordDerivedStaticField("search".to_string())
        );
    }

    #[test]
    fn row_06a_search_not_listed_forwards() {
        let document = parse(r#"{ search(searchInput: "a") { edges { node { recordId } } } }"#)
            .expect("document parses");
        let empty = ClassifyOptions {
            max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
            record_derived_static_fields: &[],
        };
        assert_eq!(
            classify(&document, None, &metadata(), &empty),
            Classification::Forward
        );
    }

    #[test]
    fn row_06b_current_user_forwards() {
        forward("{ currentUser { id } }");
    }

    #[test]
    fn row_07_typename_forwards() {
        forward("{ __typename }");
    }

    #[test]
    fn row_08_root_fragment_is_followed() {
        forward("{ ...F } fragment F on Query { currentUser { id } }");
    }

    #[test]
    fn row_09_directive_on_static_field_forwards() {
        forward("{ currentUser @include(if: true) { id } }");
    }

    #[test]
    fn row_10_subscription_without_records_forwards() {
        forward("subscription { onEvent { id } }");
    }

    #[test]
    fn row_11_two_operations_nothing_recordish_forwards() {
        forward("query A { currentUser { id } } query B { clientConfig { id } }");
    }

    #[test]
    fn row_12_records_mixed_with_static_field() {
        assert_eq!(
            refuse("{ people { id } currentUser { id } }"),
            RefuseReason::MixedRootFields("currentUser".to_string())
        );
    }

    #[test]
    fn row_12a_search_next_to_records() {
        let query = r#"{
            people { id }
            search(searchInput: "a") { edges { node { recordId } } }
        }"#;
        assert_eq!(
            refuse(query),
            RefuseReason::RecordDerivedStaticField("search".to_string())
        );
    }

    #[test]
    fn row_12b_record_derived_field_inside_root_fragment() {
        let query = r#"{ ...F }
        fragment F on Query { search(searchInput: "a") { edges { node { recordId } } } }"#;
        assert_eq!(refuse(query), RefuseReason::RootFragment);
    }

    #[test]
    fn row_12c_node_owned_find_many_forwards() {
        forward("{ workspaceMembers { edges { node { id } } } }");
    }

    #[test]
    fn row_12d_node_owned_mutation_forwards() {
        forward(r#"mutation { updateWorkspaceMember(id: "x", data: {}) { id } }"#);
    }

    #[test]
    fn row_12e_node_owned_mixed_with_static_forwards() {
        forward("{ workspaceMembers { id } currentUser { id } }");
    }

    #[test]
    fn row_12f_records_next_to_node_owned() {
        assert_eq!(
            refuse("{ people { id } workspaceMembers { id } }"),
            RefuseReason::MixedOwnership("workspaceMembers".to_string())
        );
    }

    #[test]
    fn row_12g_node_owned_before_records() {
        assert_eq!(
            refuse("{ workspaceMembers { id } people { id } }"),
            RefuseReason::MixedOwnership("workspaceMembers".to_string())
        );
    }

    #[test]
    fn row_12h_node_owned_in_fragment_forwards() {
        forward("{ ...F } fragment F on Query { workspaceMembers { id } }");
    }

    #[test]
    fn row_13_inactive_object_unsupported() {
        assert_eq!(
            refuse("{ rockets { id } }"),
            RefuseReason::UnsupportedOperation("rockets".to_string())
        );
    }

    #[test]
    fn row_14_wrong_case_unsupported() {
        assert_eq!(
            refuse("{ People { id } }"),
            RefuseReason::UnsupportedOperation("People".to_string())
        );
    }

    #[test]
    fn row_15_subscription_touching_records() {
        assert_eq!(
            refuse("subscription { people { id } }"),
            RefuseReason::Subscription
        );
    }

    #[test]
    fn row_16_ambiguous_operation() {
        assert_eq!(
            refuse("query A { people { id } } query B { companies { id } }"),
            RefuseReason::AmbiguousOperation
        );
    }

    #[test]
    fn row_17_named_operation_b() {
        let request = records_with(
            "query A { people { id } } query B { companies { id } }",
            Some("B"),
        );
        assert_eq!(request.definition_index, 1);
        assert_eq!(request.operations.len(), 1);
        assert_eq!(request.operations[0].field_name, "companies");
        assert_eq!(request.operations[0].object_id, Uuid::from_u128(2));
        assert_eq!(request.operations[0].method, ResolverMethod::FindMany);
    }

    #[test]
    fn row_18_unknown_operation_name() {
        let query = "query A { people { id } } query B { companies { id } }";
        assert_eq!(
            refuse_with(query, Some("C"), options()),
            RefuseReason::OperationNotFound
        );
    }

    #[test]
    fn row_19_empty_operation_name() {
        let query = "query A { people { id } } query B { companies { id } }";
        assert_eq!(
            refuse_with(query, Some(""), options()),
            RefuseReason::OperationNotFound
        );
    }

    #[test]
    fn row_20_recordish_in_another_operation() {
        assert_eq!(
            refuse("query A { currentUser { id } } query B { people { id } }"),
            RefuseReason::AmbiguousOperation
        );
    }

    #[test]
    fn row_21_fragment_at_root_with_records() {
        assert_eq!(
            refuse("{ ...F } fragment F on Query { people { id } }"),
            RefuseReason::RootFragment
        );
    }

    #[test]
    fn row_22_nested_fragments_are_followed() {
        assert_eq!(
            refuse("{ ... on Query { ...F } } fragment F on Query { people { id } }"),
            RefuseReason::RootFragment
        );
    }

    #[test]
    fn row_23_fragment_cycle_terminates() {
        forward("{ ...A } fragment A on Query { ...B } fragment B on Query { ...A }");
    }

    #[test]
    fn row_24_directive_on_record_field() {
        assert_eq!(
            refuse("{ people @include(if: true) { id } }"),
            RefuseReason::RootDirective
        );
    }

    #[test]
    fn row_25_operation_directive() {
        assert_eq!(
            refuse("query @live { people { id } }"),
            RefuseReason::OperationDirective
        );
    }

    #[test]
    fn row_26_write_method_in_query() {
        assert_eq!(
            refuse("query { createPerson(data: {}) { id } }"),
            RefuseReason::MethodKindMismatch("createPerson".to_string())
        );
    }

    #[test]
    fn row_27_read_method_in_mutation() {
        assert_eq!(
            refuse("mutation { people { id } }"),
            RefuseReason::MethodKindMismatch("people".to_string())
        );
    }

    #[test]
    fn row_28_duplicate_response_key() {
        assert_eq!(
            refuse("{ a: people { id } a: companies { id } }"),
            RefuseReason::DuplicateResponseKey("a".to_string())
        );
    }

    #[test]
    fn row_29_duplicate_field_name_under_aliases() {
        assert_eq!(
            refuse("{ a: people { id } b: people { id } }"),
            RefuseReason::DuplicateRootField("people".to_string())
        );
    }

    #[test]
    fn row_30_duplicate_field_name() {
        assert_eq!(
            refuse("{ people { id } people { id } }"),
            RefuseReason::DuplicateRootField("people".to_string())
        );
    }

    fn aliased_people(count: usize) -> String {
        let fields: Vec<String> = (1..=count)
            .map(|index| format!("f{}: people {{ id }}", index))
            .collect();
        format!("{{ {} }}", fields.join(" "))
    }

    #[test]
    fn row_31_too_many_root_fields() {
        assert_eq!(refuse(&aliased_people(21)), RefuseReason::TooManyRootFields);
    }

    #[test]
    fn row_32_raised_limit_lets_duplicates_fire() {
        let raised = ClassifyOptions {
            max_root_fields: 21,
            record_derived_static_fields: &["search"],
        };
        assert_eq!(
            refuse_with(&aliased_people(21), None, raised),
            RefuseReason::DuplicateRootField("people".to_string())
        );
    }

    #[test]
    fn row_33_truncated_document_is_a_parse_error() {
        assert_eq!(parse("{ people { "), Err(RefuseReason::ParseError));
    }

    #[test]
    fn row_34_fragment_only_forwards() {
        forward("fragment F on Person { id }");
    }

    #[test]
    fn row_35_unused_fragment_with_records_forwards() {
        forward("fragment F on Query { people { id } }");
    }

    #[test]
    fn refuse_reason_labels_are_distinct_and_non_empty() {
        let reasons = [
            RefuseReason::ParseError,
            RefuseReason::NoOperation,
            RefuseReason::AmbiguousOperation,
            RefuseReason::OperationNotFound,
            RefuseReason::Subscription,
            RefuseReason::OperationDirective,
            RefuseReason::RootFragment,
            RefuseReason::RootDirective,
            RefuseReason::TooManyRootFields,
            RefuseReason::MixedRootFields(String::new()),
            RefuseReason::MixedOwnership(String::new()),
            RefuseReason::UnsupportedOperation(String::new()),
            RefuseReason::RecordDerivedStaticField(String::new()),
            RefuseReason::MethodKindMismatch(String::new()),
            RefuseReason::DuplicateRootField(String::new()),
            RefuseReason::DuplicateResponseKey(String::new()),
        ];
        let mut labels: Vec<&'static str> = Vec::new();
        for reason in &reasons {
            let label = reason.label();
            assert!(!label.is_empty());
            assert!(
                !labels.contains(&label),
                "label {} appears more than once",
                label
            );
            labels.push(label);
        }
        assert_eq!(labels.len(), 16);
        assert_eq!(
            RefuseReason::MixedRootFields("currentUser".to_string()).label(),
            "mixed_root_fields"
        );
        assert_eq!(RefuseReason::ParseError.label(), "parse_error");
    }
}
