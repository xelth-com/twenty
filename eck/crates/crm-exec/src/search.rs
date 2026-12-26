//! `search` (WP-074): the records of several objects found by words, ranked as the reference ranks them.
//!
//! The rules are in `docs/upstream/22-search-observed.md`. Nothing is indexed: for each object in scope the columns its
//! vector is made of are read, the vector is built and ranked here (`crm-search`), and the found records of all objects are
//! put in one order. The read is bounded ([`SEARCH_SCAN_MAX`]); above it the request is refused by name.
//!
//! What the reference decides before it reads a record is decided here before the first store call: which objects are in scope,
//! the cursor, the permission of every object that is then asked, the text of the queries.

use std::collections::HashMap;

use crm_core::args::{to_json, variables_of};
use crm_core::classify::{Document, StaticRequest};
use crm_core::document::Data;
use crm_core::metadata::{FieldType, ObjectMetadata};
use crm_core::Binds;
use crm_perm::{Access, CallerKind, OpKind};
use crm_port::js::js_trim;
use crm_port::url_helpers::{is_absolute_url, DefaultUrlParser, UrlParser};
use crm_search::{
    compare_places, document_text, encode_cursor, format_search_terms, has_cjk_characters,
    rank_number, ts_rank, ts_rank_cd, unaccent, Cursor, CursorError, Join, ObjectRank, Place,
    QueryError, Ranks, SearchFieldType, Substrings, TsQuery, TsVector,
};
use crm_store::{object_source, Bindings};
use graphql_parser::query::{
    Definition, Field, FragmentDefinition, Selection, SelectionSet, TypeCondition,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::access::Used;
use crate::{compile_filter, rows_of, Arguments, ExecError, Executed, Executor, Gated};

/// The most records one search reads, over all its objects.
pub const SEARCH_SCAN_MAX: u64 = 50_000;
/// Upstream's `@Max(100)` of `limit`.
const LIMIT_MAX: i64 = 100;

/// Upstream's `OBJECTS_WITH_CHANNEL_VISIBILITY_CONSTRAINTS`: never searched, even when a request names them.
const NEVER_NAMED: [&str; 10] = [
    "blocklist",
    "message",
    "messageThread",
    "messageParticipant",
    "messageChannelMessageAssociation",
    "messageChannelMessageAssociationMessageFolder",
    "messageThreadSubscriber",
    "calendarEvent",
    "calendarChannelEventAssociation",
    "calendarEventParticipant",
];

fn unsupported<T>(message: impl Into<String>) -> Result<T, ExecError> {
    Err(ExecError::Unsupported(message.into()))
}

/// What the metadata says about searching one object.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchObject {
    pub id: Uuid,
    pub label_singular: String,
    pub is_searchable: bool,
    /// The fields of its search vector in their order; `None` when the object has no vector field.
    pub vector: Option<Vec<Uuid>>,
    /// Two of those fields share a position: which comes first the metadata API does not say.
    pub unordered: bool,
    pub label_field: Option<Uuid>,
    pub image_field: Option<Uuid>,
}

/// What the metadata says about searching, for every object of the workspace.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SearchDefinitions(pub HashMap<Uuid, SearchObject>);

impl SearchDefinitions {
    /// The question to the metadata API (or to the stored state) that [`SearchDefinitions::from_answer`] reads.
    pub const QUERY: &'static str =
        "{ objects(paging: {first: 1000}) { edges { node { id labelSingular isSearchable \
        labelIdentifierFieldMetadataId imageIdentifierFieldMetadataId fieldsList { id type } \
        searchFieldMetadataList { fieldMetadataId tsVectorFieldMetadataId position } } } } }";

    pub fn from_answer(data: &Value) -> Result<SearchDefinitions, String> {
        let id_of = |value: &Value| value.as_str().and_then(|text| text.parse::<Uuid>().ok());
        let mut out = HashMap::new();
        let edges = data["objects"]["edges"]
            .as_array()
            .ok_or("the object list is not in the stored state")?;
        for node in edges.iter().map(|edge| &edge["node"]) {
            let id = id_of(&node["id"]).ok_or("an object without an id")?;
            let (Some(label), Some(is_searchable), Some(fields), Some(entries)) = (
                node["labelSingular"].as_str(),
                node["isSearchable"].as_bool(),
                node["fieldsList"].as_array(),
                node["searchFieldMetadataList"].as_array(),
            ) else {
                return Err(format!("the object {id} without its search metadata"));
            };
            let vector_field = fields
                .iter()
                .find(|field| field["type"] == "TS_VECTOR")
                .map(|field| &field["id"]);
            let mut unordered = false;
            let vector = match vector_field {
                None => None,
                Some(vector_field) => {
                    let mut targets = Vec::new();
                    for entry in entries {
                        if entry["tsVectorFieldMetadataId"] != *vector_field {
                            continue;
                        }
                        let (Some(position), Some(field)) =
                            (entry["position"].as_i64(), id_of(&entry["fieldMetadataId"]))
                        else {
                            return Err(format!(
                                "a search field of the object {id} is not readable"
                            ));
                        };
                        targets.push((position, field));
                    }
                    targets.sort();
                    unordered = targets.windows(2).any(|two| two[0].0 == two[1].0);
                    Some(targets.into_iter().map(|(_, field)| field).collect())
                }
            };
            out.insert(
                id,
                SearchObject {
                    id,
                    label_singular: label.to_owned(),
                    is_searchable,
                    vector,
                    unordered,
                    label_field: id_of(&node["labelIdentifierFieldMetadataId"]),
                    image_field: id_of(&node["imageIdentifierFieldMetadataId"]),
                },
            );
        }
        Ok(SearchDefinitions(out))
    }
}

/// An error the reference answers with an internal server error's envelope.
fn internal_error(message: &str) -> Value {
    entry(message, "INTERNAL_SERVER_ERROR")
}

fn entry(message: &str, code: &str) -> Value {
    json!({
        "message": message,
        "extensions": { "code": code, "userFriendlyMessage": "An error occurred." }
    })
}

/// What the reference answers where its Postgres refuses a value.
fn data_validation_error() -> Value {
    internal_error("Data validation error.")
}

fn invalid_uuid(text: &str) -> Value {
    json!({
        "message": format!("invalid input syntax for type uuid: \"{text}\""),
        "extensions": { "code": "INTERNAL_SERVER_ERROR", "userFriendlyMessage": "Invalid input provided." }
    })
}

/// One selected field of a type, with its merged selection.
struct Asked<'d> {
    key: &'d str,
    name: &'d str,
    below: Vec<Asked<'d>>,
}

type Sel = SelectionSet<'static, String>;
type Fragments<'d> = HashMap<&'d str, &'d FragmentDefinition<'static, String>>;

/// The type a field of a search's answer has, when it is not a plain value.
fn type_below(type_name: &str, field: &str) -> Option<&'static str> {
    match (type_name, field) {
        ("SearchResultConnection", "edges") => Some("SearchResultEdge"),
        ("SearchResultConnection", "pageInfo") => Some("SearchResultPageInfo"),
        ("SearchResultEdge", "node") => Some("SearchRecord"),
        _ => None,
    }
}

fn fields_of(type_name: &str) -> &'static [&'static str] {
    match type_name {
        "SearchResultConnection" => &["edges", "pageInfo"],
        "SearchResultEdge" => &["node", "cursor"],
        "SearchResultPageInfo" => &["endCursor", "hasNextPage"],
        _ => &[
            "recordId",
            "objectNameSingular",
            "objectLabelSingular",
            "label",
            "imageUrl",
            "tsRankCD",
            "tsRank",
        ],
    }
}

fn collect<'d>(
    set: &'d Sel,
    type_name: &'static str,
    fragments: &Fragments<'d>,
    depth: usize,
    out: &mut Vec<Asked<'d>>,
) -> Result<(), ExecError> {
    if depth > 16 {
        return unsupported("`search`: fragments nested deeper than 16");
    }
    let inside = |condition: Option<&TypeCondition<'static, String>>| match condition {
        None => Ok(()),
        Some(TypeCondition::On(name)) if name == type_name => Ok(()),
        Some(TypeCondition::On(name)) => unsupported(format!(
            "`search`: a fragment on `{name}` inside `{type_name}`"
        )),
    };
    for item in &set.items {
        match item {
            Selection::Field(field) => {
                if !field.directives.is_empty() || !field.arguments.is_empty() {
                    return unsupported(format!(
                        "`search`: a directive or an argument on `{}`",
                        field.name
                    ));
                }
                let name = field.name.as_str();
                let below = type_below(type_name, name);
                let known = name == "__typename" || fields_of(type_name).contains(&name);
                if !known || below.is_some() == field.selection_set.items.is_empty() {
                    return unsupported(format!(
                        "`search`: the selection of `{name}` in `{type_name}` (the reference answers with a validation error)"
                    ));
                }
                let key = field.alias.as_deref().unwrap_or(name);
                let at = match out.iter().position(|asked| asked.key == key) {
                    Some(at) if out[at].name == name => at,
                    Some(_) => {
                        return unsupported(format!(
                            "`search`: `{key}` is asked as two different fields"
                        ))
                    }
                    None => {
                        out.push(Asked {
                            key,
                            name,
                            below: Vec::new(),
                        });
                        out.len() - 1
                    }
                };
                if let Some(below) = below {
                    collect(
                        &field.selection_set,
                        below,
                        fragments,
                        depth + 1,
                        &mut out[at].below,
                    )?;
                }
            }
            Selection::InlineFragment(inline) if inline.directives.is_empty() => {
                inside(inline.type_condition.as_ref())?;
                collect(&inline.selection_set, type_name, fragments, depth + 1, out)?;
            }
            Selection::FragmentSpread(spread) if spread.directives.is_empty() => {
                let Some(fragment) = fragments.get(spread.fragment_name.as_str()) else {
                    return unsupported("`search`: a fragment the document does not define");
                };
                inside(Some(&fragment.type_condition))?;
                collect(
                    &fragment.selection_set,
                    type_name,
                    fragments,
                    depth + 1,
                    out,
                )?;
            }
            _ => return unsupported("`search`: a directive on a fragment"),
        }
    }
    Ok(())
}

fn asks(asked: &[Asked<'_>], path: &[&str]) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return true;
    };
    asked
        .iter()
        .any(|field| field.name == *first && asks(&field.below, rest))
}

/// One root field, read: what is asked and of which objects.
struct SearchPlan<'w, 'd> {
    selection: Vec<Asked<'d>>,
    limit: i64,
    input: String,
    after: Option<String>,
    cursor: Option<(Cursor, ObjectRank)>,
    objects: Vec<ObjectPlan<'w>>,
    /// The error the reference answers whatever its records are.
    answer: Option<Value>,
    access: Option<Access>,
}

struct ObjectPlan<'w> {
    object: &'w ObjectMetadata,
    label_singular: String,
    rank: ObjectRank,
    fields: Vec<(SearchFieldType, &'w str)>,
    label: (&'w str, bool),
    image: Image<'w>,
    condition: String,
    bindings: Bindings,
    /// The join column that must be empty for the caller to read a record at all.
    row_rule: Option<String>,
}

/// Where a found record's picture comes from.
#[derive(Clone, Copy, PartialEq)]
enum Image<'w> {
    None,
    /// The site icon of a link's host.
    Link(&'w str),
    /// A stored file, whose address the reference signs.
    Files(&'w str),
    /// `workspaceMember.avatarUrl`: a stored picture's address, signed again.
    Avatar,
}

impl Image<'_> {
    fn key(&self) -> Option<&str> {
        match self {
            Image::None => None,
            Image::Link(key) | Image::Files(key) => Some(key),
            Image::Avatar => Some("avatarUrl"),
        }
    }
}

struct FoundRecord<'p, 'w> {
    plan: &'p ObjectPlan<'w>,
    ranks: Ranks,
    id: String,
    data: Data,
}

impl FoundRecord<'_, '_> {
    fn place(&self) -> Place<'_> {
        Place {
            object: self.plan.rank,
            object_name: &self.plan.object.name_singular,
            ranks: self.ranks,
            id: &self.id,
        }
    }
}

/// The queries of an input that has words.
struct Words {
    all: TsQuery,
    any: TsQuery,
    substrings: Option<Substrings>,
}

fn text_at<'v>(value: Option<&'v Value>, key: &str) -> Option<&'v str> {
    value
        .and_then(|value| value.get(key))
        .and_then(Value::as_str)
}

/// `getLinkFaviconUrl(url) || ''`
fn link_icon(url: &str) -> String {
    let trimmed = js_trim(url);
    if trimmed.is_empty() {
        return String::new();
    }
    let address = if is_absolute_url(trimmed) {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let Some(parsed) = DefaultUrlParser.parse(&address, None) else {
        return String::new();
    };
    let host = parsed.hostname.as_str();
    let host = match host.get(..4) {
        Some(start) if start.eq_ignore_ascii_case("www.") => &host[4..],
        _ => host,
    };
    if host.is_empty() {
        String::new()
    } else {
        format!("https://twenty-icons.com/{host}")
    }
}

impl Executor<'_> {
    /// Answers a request whose only root field is `search`.
    pub async fn execute_search(
        &self,
        definitions: &SearchDefinitions,
        request: &StaticRequest,
        document: &Document,
        supplied_variables: &Map<String, Value>,
    ) -> Result<Executed, ExecError> {
        let variables = variables_of(document, request.definition_index, supplied_variables);
        let fragments: Fragments<'_> = document
            .definitions
            .iter()
            .filter_map(|definition| match definition {
                Definition::Fragment(fragment) => Some((fragment.name.as_str(), fragment)),
                Definition::Operation(_) => None,
            })
            .collect();
        let Some(field) = request.root_field(document) else {
            return unsupported("a root field that is not a field");
        };
        let plan = self.plan_search(definitions, field, &fragments, &variables)?;

        let mut accesses = Vec::new();
        let mut errors = Vec::new();
        if let Some(access) = &plan.access {
            match self.decide(access)? {
                Gated::Open => {}
                Gated::Refused(entry) => errors.push(entry),
                Gated::RefusedTarget(_) | Gated::MatchNothing => {
                    return unsupported("permissions: a decision no search was recorded with")
                }
            }
            accesses.push(access.clone());
        }
        errors.extend(plan.answer.clone());
        if errors.len() > 1 {
            return unsupported(
                "`search`: a missing permission and a value the database refuses in one request: which the reference answers depends on which of its queries ends first",
            );
        }
        let data = if errors.is_empty() {
            json!({ request.response_key.as_str(): self.run_search(&plan).await? })
        } else {
            Value::Null
        };
        Ok(Executed {
            data,
            errors,
            accesses,
            committed: false,
            soft_deleted: Vec::new(),
        })
    }

    fn plan_search<'d>(
        &self,
        definitions: &SearchDefinitions,
        field: &'d Field<'static, String>,
        fragments: &Fragments<'d>,
        variables: &Map<String, Value>,
    ) -> Result<SearchPlan<'_, 'd>, ExecError> {
        let mut arguments = Arguments(Map::new());
        for (name, value) in &field.arguments {
            if let Some(value) = to_json(value, variables)? {
                arguments.0.insert(name.clone(), value);
            }
        }
        let mut selection = Vec::new();
        collect(
            &field.selection_set,
            "SearchResultConnection",
            fragments,
            0,
            &mut selection,
        )?;
        if selection.is_empty() {
            return unsupported("`search` without a selection");
        }
        for name in arguments.0.keys() {
            if !matches!(
                name.as_str(),
                "searchInput"
                    | "limit"
                    | "after"
                    | "includedObjectNameSingulars"
                    | "excludedObjectNameSingulars"
                    | "filter"
            ) {
                return unsupported(format!("the argument `{name}` of `search`"));
            }
        }
        let Some(Value::String(input)) = arguments.get("searchInput") else {
            return unsupported("`search` without a text in `searchInput`");
        };
        let after = match arguments.get("after") {
            None => None,
            Some(Value::String(after)) => Some(after.clone()),
            Some(_) => return unsupported("`search`: an `after` that is not a text"),
        };
        let limit = match arguments.get("limit").and_then(Value::as_i64) {
            Some(limit) if i32::try_from(limit).is_ok() => limit,
            _ => return unsupported("`search` without a whole number in `limit`"),
        };
        let names = |name: &str| -> Result<Vec<String>, ExecError> {
            match arguments.get(name) {
                None => Ok(Vec::new()),
                Some(Value::String(one)) => Ok(vec![one.clone()]),
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|item| match item {
                        Value::String(text) => Ok(text.clone()),
                        _ => unsupported(format!("`{name}` with a value that is not a text")),
                    })
                    .collect(),
                Some(_) => unsupported(format!("`{name}` that is not a list of texts")),
            }
        };
        let included = names("includedObjectNameSingulars")?;
        let excluded = names("excludedObjectNameSingulars")?;
        let filter = arguments.get("filter");
        if let Some(filter) = filter {
            check_filter(filter)?;
        }

        let mut plan = SearchPlan {
            selection,
            limit,
            input: input.clone(),
            after,
            cursor: None,
            objects: Vec::new(),
            answer: None,
            access: None,
        };
        if limit > LIMIT_MAX {
            plan.answer = Some(entry("Limit cannot exceed 100 items", "BAD_USER_INPUT"));
            return Ok(plan);
        }
        let mut scope = Vec::new();
        for object in self.workspace.objects().iter().filter(|o| o.is_active) {
            let name = object.name_singular.as_str();
            let named = |list: &[String]| list.iter().any(|item| item == name);
            if named(&excluded) || !included.is_empty() && !named(&included) {
                continue;
            }
            let Some(definition) = definitions.0.get(&object.id) else {
                return unsupported(format!(
                    "`search`: the stored state does not say whether `{name}` is searched"
                ));
            };
            let wanted = if included.is_empty() {
                definition.is_searchable
            } else {
                !NEVER_NAMED.contains(&name)
            };
            if wanted && definition.vector.is_some() {
                scope.push((object, definition));
            }
        }
        // the reference decodes the cursor once for each object, so with none it is not looked at
        if scope.is_empty() {
            return Ok(plan);
        }
        if let Some(after) = plan.after.as_deref().filter(|after| !after.is_empty()) {
            match Cursor::decode(after) {
                Ok(cursor) => {
                    let rank = self
                        .workspace
                        .objects()
                        .iter()
                        .find(|object| object.name_singular == cursor.object_name)
                        .map_or(ObjectRank::OTHER, rank_of);
                    plan.cursor = Some((cursor, rank));
                }
                Err(CursorError::Invalid) => {
                    plan.answer = Some(internal_error(&format!("Invalid cursor: {after}")));
                    return Ok(plan);
                }
                Err(CursorError::NotKnown) => {
                    return unsupported(
                        "`search`: a cursor this server does not read as the reference does",
                    )
                }
            }
        }
        let shows_image = asks(&plan.selection, &["edges", "node", "imageUrl"]);
        let mut uses = Vec::new();
        for (object, definition) in scope {
            let rank = rank_of(object);
            // the reference leaves these out before it asks for them, so whoever may not read them is not refused either
            if plan
                .cursor
                .as_ref()
                .is_some_and(|(_, cursor)| rank.group > cursor.group)
            {
                continue;
            }
            let (object_plan, access) =
                self.plan_object(object, definition, rank, filter, shows_image)?;
            uses.extend(access);
            plan.objects.push(object_plan);
        }
        if let Some((cursor, cursor_rank)) = &mut plan.cursor {
            let asked = plan.objects.iter().any(|object| {
                object.rank.group == cursor_rank.group
                    && object.object.name_singular == cursor.object_name
            });
            if asked {
                match read_uuid(&cursor.record_id)? {
                    Some(id) => cursor.record_id = id,
                    None => {
                        plan.answer = Some(invalid_uuid(&cursor.record_id));
                    }
                }
            }
            let compared = (plan.objects.iter()).any(|o| o.rank.group == cursor_rank.group);
            if compared && cursor.ranks.is_none() && !js_trim(&plan.input).is_empty() {
                plan.answer = Some(data_validation_error());
            }
        }
        if limit < -1 && !plan.objects.is_empty() {
            plan.answer = Some(data_validation_error());
        }
        if !uses.is_empty() {
            plan.access = Some(Access {
                kind: OpKind::Search,
                many: false,
                root: None,
                related: Vec::new(),
                scope: uses,
                ordered_through: Vec::new(),
                pointed_at: Vec::new(),
                written: Vec::new(),
                written_relations: Vec::new(),
                crossings: Vec::new(),
            });
        }
        // a query the reference's Postgres does not read; its words are read again in `run_search`
        if plan.answer.is_none() && !plan.objects.is_empty() {
            if let Err(error) = words_of(&plan.input) {
                plan.answer = Some(match error {
                    QueryError::Postgres(_) => data_validation_error(),
                    QueryError::TooLong => {
                        return unsupported(
                            "`search`: an input of more words than this server ranks",
                        )
                    }
                });
            }
        }
        Ok(plan)
    }

    /// One object of the scope: its columns, its filter and what of it is read.
    fn plan_object<'w>(
        &'w self,
        object: &'w ObjectMetadata,
        definition: &SearchObject,
        rank: ObjectRank,
        filter: Option<&Value>,
        shows_image: bool,
    ) -> Result<(ObjectPlan<'w>, Option<crm_perm::ObjectUse>), ExecError> {
        let name = object.name_singular.as_str();
        let field_of = |id: Uuid| object.fields.iter().find(|field| field.id == id);
        if definition.unordered {
            return unsupported(format!(
                "`search`: two search fields of `{name}` have the same position, and the metadata does not say which comes first"
            ));
        }
        let mut fields = Vec::new();
        for id in definition.vector.iter().flatten() {
            let Some(field) = field_of(*id) else {
                return unsupported(format!(
                    "`search`: a search field of `{name}` is not in the workspace's definitions"
                ));
            };
            // a field of another type is left out of the vector there too
            if let Some(kind) = SearchFieldType::from_name(field.field_type.as_upstream()) {
                fields.push((kind, field.name.as_str()));
            }
        }
        let Some(label) = definition.label_field.and_then(field_of) else {
            return unsupported(format!(
                "`search`: `{name}` has no label field (the reference answers with an error)"
            ));
        };
        let full_name = match label.field_type {
            FieldType::FullName => true,
            FieldType::Text | FieldType::Uuid => false,
            _ => {
                return unsupported(format!(
                    "`search`: the label of `{name}` is neither a text, a full name nor an id"
                ))
            }
        };
        let image = if name == "workspaceMember" {
            Image::Avatar
        } else {
            match definition.image_field.and_then(field_of) {
                None => Image::None,
                Some(field) => match field.field_type {
                    FieldType::Links => Image::Link(field.name.as_str()),
                    FieldType::Files => Image::Files(field.name.as_str()),
                    _ => Image::None,
                },
            }
        };

        let mut used = Used::default();
        used.key(object, "id")?;
        used.key(object, &label.name)?;
        for key in image
            .key()
            .into_iter()
            .chain(fields.iter().map(|(_, key)| *key))
        {
            used.key(object, key)?;
        }
        let mut binds = Binds::new();
        let filtered = match compile_filter(object, filter, &mut binds)? {
            (filtered, None) => filtered,
            (_, Some(_)) => {
                return unsupported("`search`: an id in the filter that is not a UUID (the reference answers with a validation error)")
            }
        };
        let mut unnamed = Used::default();
        for key in &filtered.fields {
            unnamed.key(object, key)?;
        }
        let access = match self.gate {
            None => None,
            Some(_) => {
                let object_use = self.object_use(object, used, unnamed.into_fields())?;
                self.only_plain_fields(object, &object_use)?;
                Some(object_use)
            }
        };
        let row_rule = self.search_row_rule(object)?;
        Ok((
            ObjectPlan {
                object,
                label_singular: definition.label_singular.clone(),
                rank,
                fields,
                label: (label.name.as_str(), full_name),
                image: if shows_image { image } else { Image::None },
                condition: filtered.condition,
                bindings: binds.into_map(),
                row_rule,
            },
            access,
        ))
    }

    /// A field the search reads and the role may not: what the reference answers was never recorded.
    fn only_plain_fields(
        &self,
        object: &ObjectMetadata,
        used: &crm_perm::ObjectUse,
    ) -> Result<(), ExecError> {
        let Some(permissions) = self.gate.and_then(|gate| {
            gate.computed
                .objects
                .iter()
                .find(|permissions| permissions.object_id == used.id)
        }) else {
            return Ok(());
        };
        let hidden = used
            .fields
            .iter()
            .chain(&used.filtered)
            .find(|field| permissions.unreadable_fields.contains(&field.id));
        match hidden {
            Some(field) if permissions.can_read_some => unsupported(format!(
                "`search`: the role may not read `{}` of `{}`, which the search is made from; no recording shows the answer",
                field.name, object.name_singular
            )),
            _ => Ok(()),
        }
    }

    /// The join column a row rule of a session's role looks at.
    fn search_row_rule(&self, object: &ObjectMetadata) -> Result<Option<String>, ExecError> {
        match self.gate {
            Some(gate) if gate.caller == CallerKind::Session => self.column_of_row_rule(object),
            _ => Ok(None),
        }
    }

    async fn run_search(&self, plan: &SearchPlan<'_, '_>) -> Result<Value, ExecError> {
        for object in &plan.objects {
            self.guard_search(object)?;
        }
        let words = match words_of(&plan.input) {
            Ok(words) => words,
            Err(_) => return unsupported("`search`: an input whose words are not read"),
        };
        // `take(limit + 1)`: with a limit of -1 the reference reads no record and still says there are more
        let take = usize::try_from(plan.limit + 1).unwrap_or(0);
        let mut found: Vec<FoundRecord<'_, '_>> = Vec::new();
        let mut left = self.options.search_scan_max;
        for object in plan.objects.iter().filter(|_| take > 0) {
            let mut records = match &words {
                Some(words) => self.find_words(plan, object, words, &mut left).await?,
                None => self.find_first(plan, object, take).await?,
            };
            records.sort_by(|a, b| compare_places(&a.place(), &b.place()));
            records.truncate(take);
            found.append(&mut records);
        }
        found.sort_by(|a, b| compare_places(&a.place(), &b.place()));
        let has_next_page = found.len() as i64 > plan.limit;
        found.truncate(usize::try_from(plan.limit).unwrap_or(0));

        let mut edges = Vec::with_capacity(found.len());
        for record in &found {
            edges.push(edge(record)?);
        }
        let page = json!({
            "endCursor": edges.last().map_or(Value::Null, |edge| edge["cursor"].clone()),
            "hasNextPage": has_next_page,
        });
        Ok(shape(
            &plan.selection,
            "SearchResultConnection",
            &json!({ "edges": edges, "pageInfo": page }),
        ))
    }

    fn guard_search(&self, plan: &ObjectPlan<'_>) -> Result<(), ExecError> {
        let object = plan.object;
        if let Some(why) = self.options.viewer_scope_refusal(object) {
            return unsupported(why);
        }
        if !self.options.served.contains(&object.id) {
            return unsupported(format!(
                "`search`: records of `{}` are not served natively",
                object.name_singular
            ));
        }
        for key in plan.keys() {
            self.guard_key(object, key)?;
        }
        Ok(())
    }

    /// Every record the filter lets through, ranked; the ones that match and come after the cursor.
    async fn find_words<'p, 'w>(
        &self,
        plan: &SearchPlan<'_, '_>,
        object: &'p ObjectPlan<'w>,
        words: &Words,
        left: &mut u64,
    ) -> Result<Vec<FoundRecord<'p, 'w>>, ExecError> {
        if object.fields.is_empty() {
            return Ok(Vec::new());
        }
        let rows = self.search_rows(object, "", *left + 1).await?;
        if rows.len() as u64 > *left {
            return unsupported(format!(
                "`search` over more than {} records needs a stored index, which is not built",
                self.options.search_scan_max
            ));
        }
        *left -= rows.len() as u64;
        let mut found = Vec::new();
        let mut others = Vec::new();
        for data in rows {
            let vector = object.vector_of(&data)?;
            if vector.matches(&words.all) || vector.matches(&words.any) {
                let ranks = Ranks {
                    cover_density: ts_rank_cd(&vector, &words.all),
                    frequency: ts_rank(&vector, &words.any),
                };
                let record = object.found(ranks, data)?;
                let after_cursor = plan
                    .cursor
                    .as_ref()
                    .is_none_or(|(cursor, rank)| cursor.is_before(&record.place(), *rank));
                if after_cursor {
                    found.push(record);
                }
            } else if words.substrings.is_some() {
                others.push((vector, data));
            }
        }
        if let (true, None, Some(substrings)) = (found.is_empty(), &plan.after, &words.substrings) {
            for (vector, data) in others {
                if substrings.are_in(&vector) {
                    found.push(object.found(Ranks::default(), data)?);
                }
            }
        }
        Ok(found)
    }

    /// Without words: the first records by id.
    async fn find_first<'p, 'w>(
        &self,
        plan: &SearchPlan<'_, '_>,
        object: &'p ObjectPlan<'w>,
        take: usize,
    ) -> Result<Vec<FoundRecord<'p, 'w>>, ExecError> {
        if object.fields.is_empty() {
            return Ok(Vec::new());
        }
        let mut from = None;
        if let Some((cursor, cursor_rank)) = &plan.cursor {
            if object.rank.group == cursor_rank.group {
                if object.object.name_singular == cursor.object_name {
                    from = Some(cursor.record_id.clone());
                } else {
                    // every rank is 0, whatever the cursor says, so only the order of the objects decides
                    let name = &object.object.name_singular;
                    if !cursor.ties_follow(object.rank, name, *cursor_rank) {
                        return Ok(Vec::new());
                    }
                }
            }
        }
        let tail = match &from {
            Some(_) => " AND data.id > $crm_after",
            None => "",
        };
        let rows = self
            .search_rows_from(object, tail, from, " ORDER BY crm_c0 ASC", take as u64)
            .await?;
        rows.into_iter()
            .map(|data| object.found(Ranks::default(), data))
            .collect()
    }

    async fn search_rows(
        &self,
        plan: &ObjectPlan<'_>,
        tail: &str,
        limit: u64,
    ) -> Result<Vec<Data>, ExecError> {
        self.search_rows_from(plan, tail, None, "", limit).await
    }

    async fn search_rows_from(
        &self,
        plan: &ObjectPlan<'_>,
        tail: &str,
        after: Option<String>,
        order: &str,
        limit: u64,
    ) -> Result<Vec<Data>, ExecError> {
        let (source, source_bindings) = object_source(plan.object.id);
        let mut bindings = plan.bindings.clone();
        bindings.extend(source_bindings);
        bindings.insert("crm_limit".into(), Value::from(limit));
        if let Some(after) = after {
            bindings.insert("crm_after".into(), Value::from(after));
        }
        let keys: Vec<&str> = plan.keys().collect();
        let mut columns = Vec::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            if !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return unsupported(format!("`search`: the key `{key}`"));
            }
            columns.push(format!("data.{key} AS crm_c{index}"));
        }
        let statement = format!(
            "SELECT {} FROM {source} WHERE ({}){tail}{order} LIMIT $crm_limit;",
            columns.join(", "),
            plan.condition
        );
        let results = self.store.read(&statement, bindings).await?;
        let mut out = Vec::new();
        for row in rows_of(&results, 0)? {
            let mut data = Data::new();
            for (index, key) in keys.iter().enumerate() {
                if let Some(value) = row.get(format!("crm_c{index}")) {
                    data.insert((*key).to_owned(), value.clone());
                }
            }
            if let Some(column) = &plan.row_rule {
                if data.get(column).is_some_and(|value| !value.is_null()) {
                    return unsupported(format!(
                        "`search`: a record of `{}` with a `{column}`: whether this role may find it was never recorded",
                        plan.object.name_singular
                    ));
                }
            }
            out.push(data);
        }
        Ok(out)
    }
}

/// A found record as the answer shows it.
fn edge(record: &FoundRecord<'_, '_>) -> Result<Value, ExecError> {
    let object = record.plan;
    let name = object.object.name_singular.as_str();
    let (label_key, full_name) = object.label;
    let label = record.data.get(label_key);
    let label = if full_name {
        let part = |key| text_at(label, key).unwrap_or("");
        format!("{} {}", part("firstName"), part("lastName"))
    } else {
        label.and_then(Value::as_str).unwrap_or("").to_owned()
    };
    let image = match object.image {
        Image::None => String::new(),
        Image::Link(key) => {
            link_icon(text_at(record.data.get(key), "primaryLinkUrl").unwrap_or(""))
        }
        Image::Files(key) => match record.data.get(key) {
            None | Some(Value::Null) => String::new(),
            Some(Value::Array(files)) if files.is_empty() => String::new(),
            Some(_) => {
                return unsupported(format!(
                    "`search`: `imageUrl` of a `{name}` with a file in `{key}` (the reference signs its address)"
                ))
            }
        },
        Image::Avatar => match record.data.get("avatarUrl").and_then(Value::as_str) {
            None | Some("") => String::new(),
            Some(_) => {
                return unsupported(
                    "`search`: `imageUrl` of a member with a picture (the reference signs its address)",
                )
            }
        },
    };
    let number = |rank: f32| json_number(rank_number(rank));
    Ok(json!({
        "node": {
            "recordId": record.id,
            "objectNameSingular": name,
            "objectLabelSingular": object.label_singular,
            "label": label,
            "imageUrl": image,
            "tsRankCD": number(record.ranks.cover_density),
            "tsRank": number(record.ranks.frequency),
        },
        "cursor": encode_cursor(record.ranks, name, &record.id),
    }))
}

/// A number as JavaScript writes it: without a fraction when it has none.
fn json_number(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        Value::from(number as i64)
    } else {
        Value::from(number)
    }
}

/// An id as Postgres reads and prints it; `None` where it refuses the text.
fn read_uuid(text: &str) -> Result<Option<String>, ExecError> {
    match Uuid::try_parse(text) {
        Ok(id) if text.len() == 36 => Ok(Some(id.to_string())),
        _ if text
            .chars()
            .all(|c| c.is_ascii_hexdigit() || "{}- ".contains(c))
            && text.len() >= 32 =>
        {
            unsupported("`search`: a cursor whose id is written in an unusual way")
        }
        _ => Ok(None),
    }
}

fn rank_of(object: &ObjectMetadata) -> ObjectRank {
    ObjectRank::of(&object.name_singular, object.is_standard_app)
}

/// `None` for an input of spaces: every record is found, unranked.
fn words_of(input: &str) -> Result<Option<Words>, QueryError> {
    if input.contains('\0') {
        return Err(QueryError::Postgres("a text of Postgres holds no U+0000"));
    }
    let all = format_search_terms(input, Join::And);
    if all.is_empty() {
        return Ok(None);
    }
    Ok(Some(Words {
        all: TsQuery::new(&unaccent(&all))?,
        any: TsQuery::new(&unaccent(&format_search_terms(input, Join::Or)))?,
        substrings: has_cjk_characters(input).then(|| Substrings::new(input)),
    }))
}

/// Only the keys of upstream's `ObjectRecordFilterInput`.
fn check_filter(filter: &Value) -> Result<(), ExecError> {
    let Value::Object(map) = filter else {
        return unsupported("`search`: a `filter` that is not an object");
    };
    for (key, value) in map {
        match (key.as_str(), value) {
            // `FilterIs` is read by its names here (`Null`), not by the values a record filter takes
            ("id" | "createdAt" | "updatedAt" | "deletedAt", Value::Object(operators)) => {
                if operators.contains_key("is") {
                    return unsupported(format!("`search`: `is` for `{key}` in the filter"));
                }
                // with several operators the reference takes one of them and drops the others
                if operators.len() != 1 {
                    return unsupported(format!(
                        "`search`: `{key}` in the filter with {} operators",
                        operators.len()
                    ));
                }
            }
            ("and" | "or", Value::Array(items)) => {
                for item in items {
                    check_filter(item)?;
                }
            }
            ("not", inner) => check_filter(inner)?,
            _ => return unsupported(format!("`search`: `{key}` in the filter")),
        }
    }
    Ok(())
}

impl<'w> ObjectPlan<'w> {
    /// The stored keys a search of the object reads, each once.
    fn keys(&self) -> impl Iterator<Item = &str> {
        let mut out: Vec<&str> = vec!["id", self.label.0];
        out.extend(self.image.key());
        out.extend(self.fields.iter().map(|(_, key)| *key));
        out.extend(self.row_rule.as_deref());
        let mut seen: Vec<&str> = Vec::new();
        for key in out {
            if !seen.contains(&key) {
                seen.push(key);
            }
        }
        seen.into_iter()
    }

    fn vector_of(&self, data: &Data) -> Result<TsVector, ExecError> {
        let values: Vec<(SearchFieldType, Option<&Value>)> = self
            .fields
            .iter()
            .map(|(kind, key)| (*kind, data.get(*key)))
            .collect();
        match document_text(&values) {
            Ok(text) => Ok(TsVector::new(&text)),
            Err(_) => unsupported(format!(
                "`search`: a stored value of `{}` that is not of its field's type",
                self.object.name_singular
            )),
        }
    }

    fn found<'p>(&'p self, ranks: Ranks, data: Data) -> Result<FoundRecord<'p, 'w>, ExecError> {
        match data.get("id") {
            Some(Value::String(id)) => Ok(FoundRecord {
                plan: self,
                ranks,
                id: id.clone(),
                data,
            }),
            _ => unsupported("`search`: a record without an id"),
        }
    }
}

fn shape(asked: &[Asked<'_>], type_name: &'static str, value: &Value) -> Value {
    if let Value::Array(items) = value {
        return Value::Array(
            items
                .iter()
                .map(|item| shape(asked, type_name, item))
                .collect(),
        );
    }
    let mut out = Map::new();
    for field in asked {
        let shown = match type_below(type_name, field.name) {
            _ if field.name == "__typename" => Value::from(type_name),
            Some(below) => shape(&field.below, below, &value[field.name]),
            None => value[field.name].clone(),
        };
        out.insert(field.key.to_owned(), shown);
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_shows_the_icon_of_its_host() {
        assert_eq!(
            link_icon("https://www.Example.com/a?b"),
            "https://twenty-icons.com/example.com"
        );
        assert_eq!(
            link_icon("airbnb.com/x"),
            "https://twenty-icons.com/airbnb.com"
        );
        assert_eq!(link_icon(" "), "");
        assert_eq!(link_icon("https://"), "");
    }

    #[test]
    fn a_whole_rank_is_written_without_a_fraction() {
        assert_eq!(json_number(1.0).to_string(), "1");
        assert_eq!(json_number(0.1).to_string(), "0.1");
    }
}
