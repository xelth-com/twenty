//! A filter argument -> a condition over `data`, as statement text with
//! bindings, or [`Unsupported`].
//!
//! The reference compiles a filter to Postgres SQL, where a comparison with a
//! NULL operand is *unknown*, and a negation of unknown is unknown: `NOT (f =
//! 'x')` does not select the rows where `f` is NULL. SurrealDB compares a null
//! with a string and gets *false* (and `NULL < 'a'` is true), so a negation
//! would select them. Every condition is therefore built as a pair: the text
//! that is true exactly where Postgres' condition is TRUE, and the text that
//! is true exactly where it is FALSE. `and`, `or` and `not` combine the pairs
//! by Kleene's rules, and the statement's `WHERE` takes the first of the pair.
//! What the reference does with each operator and null is from
//! `eck/docs/upstream/02-record-query-path.md` and from questions put to the
//! reference itself (`eck/docs/notes/first-native-reads.md`).
//!
//! Only leaves of the object's stored layout are written into the text
//! ([`crate::leaf`]); every value is a binding ([`Binds`]).

use serde_json::Value;
use uuid::Uuid;

use crate::leaf::{is_composite_key, resolve_leaf, Leaf, LeafKind};
use crate::metadata::{FieldMetadata, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata};
use crate::relation::to_many_link;
use crate::{Binds, Rejection, Unsupported};

/// The deepest nesting of `and` / `or` / `not` served.
const MAX_DEPTH: usize = 8;

/// The compiled filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compiled {
    /// The text of the `WHERE` clause (without the keyword); `true` when
    /// nothing restricts the rows. It holds the soft-delete rule.
    pub condition: String,
    /// Whether the filter named `deletedAt` (and so the soft-delete rule was
    /// not added).
    pub names_deleted_at: bool,
    /// The stored keys (a field's name, or a join column's name) the filter reads, each once, in the order they were met. The
    /// soft-delete rule the compiler adds is the engine's own and is not in it. This is what a permission check asks about.
    pub fields: Vec<String>,
    /// What the condition needs read before it: see [`RelatedIds`]. Empty but for [`compile_in`].
    pub related: Vec<RelatedIds>,
}

/// A one-to-many relation a filter goes through (`{listMemberships: {listId: …}}`). The reference asks for each record whether a child
/// `EXISTS`; here the children are read once, before the statement, and `Compiled::condition` asks whether the record's id is among
/// the parents they name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelatedIds {
    /// The binding that takes the list of ids (bound to an empty list until it is read).
    pub binding: String,
    /// The object the relation points at.
    pub object: Uuid,
    /// The column of its records that holds the parent's id.
    pub join_key: String,
    /// The condition on its records.
    pub condition: String,
}

/// A condition as the pair described in the module documentation.
#[derive(Debug, Clone)]
struct Tri {
    /// True where the reference's condition is TRUE.
    t: String,
    /// True where the reference's condition is FALSE (not unknown).
    f: String,
}

impl Tri {
    fn not(self) -> Tri {
        Tri {
            t: self.f,
            f: self.t,
        }
    }

    /// A condition that is never unknown: its falsity is its negation.
    fn two_valued(t: String) -> Tri {
        let f = format!("!({t})");
        Tri { t, f }
    }
}

struct Ctx<'a> {
    /// Known only where a filter may go through a relation.
    workspace: Option<&'a WorkspaceMetadata>,
    object: &'a ObjectMetadata,
    binds: &'a mut Binds,
    names_deleted_at: bool,
    fields: Vec<String>,
    related: Vec<RelatedIds>,
    /// Inside the conditions of a relation.
    in_relation: bool,
}

/// Compiles the filter argument of a request (`None` when absent) and adds
/// the soft-delete rule when the filter does not name `deletedAt`.
pub fn compile(
    object: &ObjectMetadata,
    filter: Option<&Value>,
    binds: &mut Binds,
) -> Result<Compiled, Unsupported> {
    compile_with(object, filter, binds, true)
}

/// As [`compile`], for a caller that reads the [`RelatedIds`] the filter asks for: only here may a filter go through a relation.
pub fn compile_in(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    filter: Option<&Value>,
    binds: &mut Binds,
) -> Result<Compiled, Unsupported> {
    compile_any(Some(workspace), object, filter, binds, true)
}

/// Like [`compile`], with the soft-delete rule left out when `soft_delete_rule` is false: a bulk mutation
/// matches the rows its filter names, deleted ones included (WP-037); the filter's own words about
/// `deletedAt` count as they are.
pub fn compile_with(
    object: &ObjectMetadata,
    filter: Option<&Value>,
    binds: &mut Binds,
    soft_delete_rule: bool,
) -> Result<Compiled, Unsupported> {
    compile_any(None, object, filter, binds, soft_delete_rule)
}

fn compile_any(
    workspace: Option<&WorkspaceMetadata>,
    object: &ObjectMetadata,
    filter: Option<&Value>,
    binds: &mut Binds,
    soft_delete_rule: bool,
) -> Result<Compiled, Unsupported> {
    let mut ctx = Ctx {
        workspace,
        object,
        binds,
        names_deleted_at: false,
        fields: Vec::new(),
        related: Vec::new(),
        in_relation: false,
    };
    let tri = match filter {
        None | Some(Value::Null) => None,
        Some(value) => group(&mut ctx, value, 0)?,
    };
    let mut parts: Vec<String> = Vec::new();
    if let Some(tri) = tri {
        parts.push(tri.t);
    }
    if soft_delete_rule && !ctx.names_deleted_at {
        parts.extend(live_rule(object));
        // the children follow the rule of the records: their own word on `deletedAt` does not lift it (recorded, `inner-deleted`)
        for related in &mut ctx.related {
            let child = workspace.and_then(|workspace| workspace.object_by_id(related.object));
            if let Some(rule) = child.and_then(live_rule) {
                related.condition = format!("{} AND {rule}", related.condition);
            }
        }
    }
    let condition = if parts.is_empty() {
        "true".to_string()
    } else {
        parts.join(" AND ")
    };
    Ok(Compiled {
        condition,
        names_deleted_at: ctx.names_deleted_at,
        fields: ctx.fields,
        related: ctx.related,
    })
}

/// The soft-delete rule, for an object that has one.
fn live_rule(object: &ObjectMetadata) -> Option<String> {
    let p = resolve_leaf(object, "deletedAt", None).ok()?.expr();
    Some(format!("({p} = NONE OR {p} = NULL)"))
}

fn and_all(parts: Vec<Tri>) -> Option<Tri> {
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 {
        return parts.into_iter().next();
    }
    Some(Tri {
        t: format!(
            "({})",
            parts
                .iter()
                .map(|p| p.t.as_str())
                .collect::<Vec<_>>()
                .join(" AND ")
        ),
        f: format!(
            "({})",
            parts
                .iter()
                .map(|p| p.f.as_str())
                .collect::<Vec<_>>()
                .join(" OR ")
        ),
    })
}

fn or_all(parts: Vec<Tri>) -> Option<Tri> {
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 {
        return parts.into_iter().next();
    }
    Some(Tri {
        t: format!(
            "({})",
            parts
                .iter()
                .map(|p| p.t.as_str())
                .collect::<Vec<_>>()
                .join(" OR ")
        ),
        f: format!(
            "({})",
            parts
                .iter()
                .map(|p| p.f.as_str())
                .collect::<Vec<_>>()
                .join(" AND ")
        ),
    })
}

/// The children of `and` / `or`: a list. (An object in place of the list
/// makes the reference fail with `value.map is not a function`, seen with a
/// variable, so it is refused here, not coerced.) Empty children are
/// returned as `None`.
fn children(
    ctx: &mut Ctx<'_>,
    value: &Value,
    depth: usize,
) -> Result<Vec<Option<Tri>>, Unsupported> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| group(ctx, item, depth + 1))
            .collect(),
        other => Err(Unsupported::new(format!(
            "an `and` / `or` filter holding {} instead of a list of conditions              (the reference fails on it)",
            describe(other)
        ))),
    }
}

/// One filter object: its keys are ANDed. `None` when it holds no condition.
fn group(ctx: &mut Ctx<'_>, value: &Value, depth: usize) -> Result<Option<Tri>, Unsupported> {
    if depth > MAX_DEPTH {
        return Err(Unsupported::new(format!(
            "a filter nested more than {MAX_DEPTH} levels deep"
        )));
    }
    let Value::Object(map) = value else {
        return Err(Unsupported::new(format!(
            "a filter that is {} instead of an object",
            describe(value)
        )));
    };
    let mut parts: Vec<Tri> = Vec::new();
    for (key, operand) in map {
        match key.as_str() {
            "and" => {
                let kids = children(ctx, operand, depth)?;
                parts.extend(kids.into_iter().flatten());
            }
            "or" => {
                // An empty child is dropped, and an `or` that has none left
                // restricts nothing (seen on the reference: `or: []`,
                // `or: [{}]` and `not: {}` all select everything, and
                // `or: [{}, X]` selects what X selects).
                let kids = children(ctx, operand, depth)?;
                if let Some(tri) = or_all(kids.into_iter().flatten().collect()) {
                    parts.push(tri);
                }
            }
            "not" => {
                if let Some(inner) = group(ctx, operand, depth + 1)? {
                    parts.push(inner.not());
                }
            }
            field => {
                let relation = ctx
                    .object
                    .field_by_name(field)
                    .filter(|field| ctx.workspace.is_some() && field.field_type.is_relation());
                if let Some(relation) = relation {
                    parts.push(relation_condition(ctx, relation, operand, depth)?);
                } else if let Some(tri) = field_condition(ctx, field, operand)? {
                    parts.push(tri);
                }
            }
        }
    }
    Ok(and_all(parts))
}

fn describe(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// `{ field: { operator: operand, ... } }`, or for a composite
/// `{ field: { part: { operator: operand } } }`.
fn field_condition(
    ctx: &mut Ctx<'_>,
    field: &str,
    operand: &Value,
) -> Result<Option<Tri>, Unsupported> {
    let Value::Object(map) = operand else {
        return Err(Unsupported::new(format!(
            "a filter on `{field}` that is {} instead of an object",
            describe(operand)
        )));
    };
    if field == "deletedAt" {
        ctx.names_deleted_at = true;
    }
    let mut parts: Vec<Tri> = Vec::new();
    if is_composite_key(ctx.object, field) {
        for (part, operators) in map {
            let leaf = resolve_leaf(ctx.object, field, Some(part))?;
            note_field(ctx, &leaf);
            let Value::Object(operators) = operators else {
                return Err(Unsupported::new(format!(
                    "a filter on `{field}.{part}` that is {} instead of an object",
                    describe(operators)
                )));
            };
            for (operator, value) in operators {
                parts.push(leaf_condition(ctx, &leaf, operator, value)?);
            }
        }
    } else {
        let leaf = resolve_leaf(ctx.object, field, None)?;
        note_field(ctx, &leaf);
        for (operator, value) in map {
            parts.push(leaf_condition(ctx, &leaf, operator, value)?);
        }
    }
    Ok(and_all(parts))
}

/// `{ relation: { … } }` for a one-to-many relation: true for a record one of whose children meets all the conditions inside. Never
/// unknown (`EXISTS`), and with nothing inside it asks for any child. The two errors are the reference's own
/// (`eck/contract/v2.74.0/relation-filter/`); everything else about relations is refused by name.
fn relation_condition(
    ctx: &mut Ctx<'_>,
    field: &FieldMetadata,
    operand: &Value,
    depth: usize,
) -> Result<Tri, Unsupported> {
    let object = ctx.object;
    let refusal = |why: &str| {
        let owner = &object.name_singular;
        format!(
            "a filter through the relation `{}` of {owner}: {why}",
            field.name
        )
    };
    let rejected = |message: String, shown: String| {
        Unsupported::rejected(
            refusal("the reference refuses it with an error of its own"),
            Rejection {
                message,
                sub_code: "INVALID_ARGS_FILTER".into(),
                user_friendly_message: shown,
                code: "BAD_USER_INPUT".into(),
            },
        )
    };
    let to_many = matches!(
        &field.relation,
        Some(relation) if relation.relation_type == Some(RelationType::OneToMany)
    );
    if ctx.in_relation && field.is_active && field.field_type == FieldType::Relation {
        return Err(rejected(
            "Relation filter nesting deeper than 1 hop is not supported".into(),
            "Relation filters can only traverse one relation deep".into(),
        ));
    }
    if ctx.in_relation || !field.is_active || field.is_morph_head() || !to_many {
        return Err(Unsupported::new(refusal(
            "only a one-to-many relation of the records themselves is served",
        )));
    }
    if field.field_type != FieldType::Relation {
        let name = &field.name;
        return Err(rejected(
            format!("Cannot filter by relation field \"{name}\""),
            format!("Invalid filter: filtering by relation field \"{name}\" is not supported"),
        ));
    }
    let Some(workspace) = ctx.workspace else {
        return Err(Unsupported::new(refusal("not served here")));
    };
    let link = to_many_link(workspace, object, field)?;
    let Some(target) = workspace.object_by_id(link.target) else {
        return Err(Unsupported::new(refusal("the target object is not known")));
    };
    let mut inside = Ctx {
        workspace: ctx.workspace,
        object: target,
        binds: &mut *ctx.binds,
        names_deleted_at: false,
        fields: Vec::new(),
        related: Vec::new(),
        in_relation: true,
    };
    let condition = group(&mut inside, operand, depth + 1)?.map_or("true".into(), |tri| tri.t);
    let bound = ctx.binds.bind(Value::Array(Vec::new()));
    ctx.related.push(RelatedIds {
        binding: bound.trim_start_matches('$').to_string(),
        object: link.target,
        join_key: link.join_key,
        condition,
    });
    Ok(Tri::two_valued(format!("(data.id IN {bound})")))
}

/// Notes the stored key a leaf reads (the first segment of its path), once.
fn note_field(ctx: &mut Ctx<'_>, leaf: &Leaf) {
    if let Some(key) = leaf.path.first() {
        if !ctx.fields.contains(key) {
            ctx.fields.push(key.clone());
        }
    }
}

/// A UUID as the reference's filter validation accepts it
/// (`isValidUuid` of `twenty-shared`:
/// `^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$`,
/// case-insensitive: a version 1-8 and a variant 8, 9, a or b - an all-zero id
/// is an error on the reference), lower-cased.
fn canonical_uuid(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    for (index, &byte) in bytes.iter().enumerate() {
        let ok = match index {
            8 | 13 | 18 | 23 => byte == b'-',
            14 => (b'1'..=b'8').contains(&byte),
            19 => matches!(byte.to_ascii_lowercase(), b'8' | b'9' | b'a' | b'b'),
            _ => byte.is_ascii_hexdigit(),
        };
        if !ok {
            return None;
        }
    }
    Some(text.to_ascii_lowercase())
}

/// Node's `util.inspect` of a string, for the strings whose form is certain:
/// printable ASCII with no quote, backslash or control character, in single
/// quotes. Anything else is `None` (the caller refuses instead of guessing).
fn inspect_plain(text: &str) -> Option<String> {
    text.bytes()
        .all(|b| (0x20..0x7f).contains(&b) && !matches!(b, b'\'' | b'"' | b'`' | b'\\'))
        .then(|| format!("'{text}'"))
}

/// A date-time operand at the precision the reference accepts: seconds, or
/// one to three fractional digits, and `Z`. Returns the first and the last
/// stored value (microsecond precision) of the millisecond the operand names:
/// the column holds microseconds, and the reference compares at the
/// millisecond (eck/docs/upstream/08, section 6a).
fn millisecond_bounds(text: &str) -> Option<(String, String)> {
    let stored = crate::document::datetime_to_stored(text)?;
    // Accepted: `YYYY-MM-DDTHH:MM:SS[.f{1,3}]Z`, nothing else (no offset, no
    // microseconds, no bare date): the reference refuses the others, and we
    // do not guess its message.
    let b = text.as_bytes();
    let shape_ok = text.is_ascii()
        && b.len() >= 20
        && b[10] == b'T'
        && b[b.len() - 1] == b'Z'
        && match b.len() {
            20 => true,
            n if (22..=24).contains(&n) => {
                b[19] == b'.' && b[20..n - 1].iter().all(u8::is_ascii_digit)
            }
            _ => false,
        };
    if !shape_ok {
        return None;
    }
    let head = &stored[..23];
    Some((format!("{head}000Z"), format!("{head}999Z")))
}

fn leaf_condition(
    ctx: &mut Ctx<'_>,
    leaf: &Leaf,
    operator: &str,
    operand: &Value,
) -> Result<Tri, Unsupported> {
    let named = |what: &str| {
        Unsupported::new(format!(
            "filter operator `{operator}` on `{}` ({what})",
            leaf.display
        ))
    };
    if let LeafKind::Other(kind) = leaf.kind {
        return Err(named(&format!("a filter on {kind} is not served")));
    }
    let p = leaf.expr();
    let isnull = format!("({p} = NONE OR {p} = NULL)");
    let nn = format!("({p} != NONE AND {p} != NULL)");

    // `is` takes an enum, not a value of the field's type.
    if operator == "is" {
        let Value::String(kind) = operand else {
            return Err(named("the operand must be NULL or NOT_NULL"));
        };
        return match kind.as_str() {
            "NULL" => {
                if leaf.kind == LeafKind::Text && leaf.null_equivalent_text {
                    let empty = ctx.binds.bind("");
                    Ok(Tri::two_valued(format!("({isnull} OR {p} = {empty})")))
                } else {
                    Ok(Tri::two_valued(isnull))
                }
            }
            "NOT_NULL" => Ok(Tri::two_valued(nn)),
            _ => Err(named("the operand must be NULL or NOT_NULL")),
        };
    }

    if matches!(operator, "like" | "ilike") {
        if leaf.kind != LeafKind::Text {
            return Err(named("only a text field has a pattern filter"));
        }
        let Value::String(pattern) = operand else {
            return Err(named("the pattern must be a string"));
        };
        return like(ctx, leaf, operator == "ilike", pattern, &p, &isnull);
    }

    match operator {
        "eq" | "neq" | "gt" | "gte" | "lt" | "lte" | "in" => {}
        other => {
            return Err(Unsupported::new(format!(
                "filter operator `{other}` on `{}`",
                leaf.display
            )))
        }
    }

    if operator == "in" {
        let Value::Array(items) = operand else {
            return Err(named("the operand must be a list"));
        };
        if items.is_empty() {
            return Err(named("an empty list (the reference refuses it)"));
        }
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            values.push(scalar(leaf, item, &named)?);
        }
        if leaf.kind == LeafKind::DateTime || leaf.kind == LeafKind::Boolean {
            return Err(named(
                "only a UUID, a text, a select or a number list is served",
            ));
        }
        let bound = ctx.binds.bind(Value::Array(values));
        return Ok(Tri {
            t: format!("({nn} AND {p} IN {bound})"),
            f: format!("({nn} AND !({p} IN {bound}))"),
        });
    }

    // A comparison with one operand.
    if operand.is_null() {
        return Err(named(
            "a null operand (what the reference does with it is not served)",
        ));
    }

    match leaf.kind {
        LeafKind::DateTime => {
            let Value::String(text) = operand else {
                return Err(named("the operand must be a string"));
            };
            let Some((lo, hi)) = millisecond_bounds(text) else {
                return Err(named(
                    "a date-time must be written YYYY-MM-DDTHH:MM:SS[.mmm]Z; the reference refuses the other forms",
                ));
            };
            let lo = ctx.binds.bind(lo);
            let hi = ctx.binds.bind(hi);
            let inside = format!("({p} >= {lo} AND {p} <= {hi})");
            Ok(match operator {
                "eq" => Tri {
                    t: format!("({nn} AND {inside})"),
                    f: format!("({nn} AND !{inside})"),
                },
                "neq" => Tri::two_valued(format!("({isnull} OR !{inside})")),
                "gt" => cmp(&nn, &p, ">", &hi),
                "gte" => cmp(&nn, &p, ">=", &lo),
                "lt" => cmp(&nn, &p, "<", &lo),
                _ => cmp(&nn, &p, "<=", &hi),
            })
        }
        LeafKind::Boolean => {
            if operator != "eq" {
                return Err(named("a boolean field takes `eq` and `is`"));
            }
            let value = scalar(leaf, operand, &named)?;
            let bound = ctx.binds.bind(value);
            Ok(cmp(&nn, &p, "=", &bound))
        }
        LeafKind::Select => {
            if !matches!(operator, "eq" | "neq") {
                return Err(named(
                    "a select is compared with eq, neq, in and is; Postgres orders an enum by its declaration, not by its text",
                ));
            }
            let value = scalar(leaf, operand, &named)?;
            let bound = ctx.binds.bind(value);
            if operator == "eq" {
                Ok(cmp(&nn, &p, "=", &bound))
            } else {
                Ok(Tri::two_valued(format!("({isnull} OR {p} != {bound})")))
            }
        }
        LeafKind::Text => {
            if !matches!(operator, "eq" | "neq") {
                return Err(named(
                    "Postgres compares text by collation, we by code point; the comparison is not served",
                ));
            }
            let value = scalar(leaf, operand, &named)?;
            let empty = value.as_str() == Some("") && leaf.null_equivalent_text;
            let bound = ctx.binds.bind(value);
            if empty {
                // The reference reads an empty text as null (null-equivalent):
                // `eq ''` also matches NULL, `neq ''` excludes it.
                if operator == "eq" {
                    Ok(Tri::two_valued(format!("({isnull} OR {p} = {bound})")))
                } else {
                    Ok(Tri::two_valued(format!("({nn} AND {p} != {bound})")))
                }
            } else if operator == "eq" {
                Ok(cmp(&nn, &p, "=", &bound))
            } else {
                Ok(Tri::two_valued(format!("({isnull} OR {p} != {bound})")))
            }
        }
        LeafKind::Uuid | LeafKind::Number => {
            let value = scalar(leaf, operand, &named)?;
            let bound = ctx.binds.bind(value);
            Ok(match operator {
                "eq" => cmp(&nn, &p, "=", &bound),
                "neq" => Tri::two_valued(format!("({isnull} OR {p} != {bound})")),
                "gt" => cmp(&nn, &p, ">", &bound),
                "gte" => cmp(&nn, &p, ">=", &bound),
                "lt" => cmp(&nn, &p, "<", &bound),
                _ => cmp(&nn, &p, "<=", &bound),
            })
        }
        LeafKind::Other(_) => unreachable!("handled above"),
    }
}

/// `f <op> :p`, unknown where `f` is null.
fn cmp(nn: &str, p: &str, op: &str, bound: &str) -> Tri {
    Tri {
        t: format!("({nn} AND {p} {op} {bound})"),
        f: format!("({nn} AND !({p} {op} {bound}))"),
    }
}

/// One operand of the leaf's kind, as the value to bind.
fn scalar(
    leaf: &Leaf,
    value: &Value,
    named: &dyn Fn(&str) -> Unsupported,
) -> Result<Value, Unsupported> {
    match (leaf.kind, value) {
        (LeafKind::Uuid, Value::String(text)) => {
            canonical_uuid(text).map(Value::String).ok_or_else(|| {
                let refusal =
                    named("not a UUID (the reference refuses the value with an error of its own)");
                match inspect_plain(text) {
                    Some(shown) => Unsupported::rejected(
                        refusal.0,
                        Rejection {
                            message: format!(
                                "Invalid UUID value {shown} for field \"{}\"",
                                leaf.display
                            ),
                            sub_code: "INVALID_ARGS_FILTER".into(),
                            user_friendly_message: format!("Invalid value for UUID: \"{shown}\""),
                            code: "BAD_USER_INPUT".into(),
                        },
                    ),
                    None => refusal,
                }
            })
        }
        (LeafKind::Text, Value::String(_)) => Ok(value.clone()),
        // a value that is no option is an error of the database, whose text
        // names the workspace's schema (`invalid input value for enum
        // workspace_...opportunity_stage_enum: "NOPE"`): refused, not guessed
        (LeafKind::Select, Value::String(text)) => {
            if leaf.options.iter().any(|option| option == text) {
                Ok(value.clone())
            } else {
                Err(named(&format!(
                    "{text:?} is not one of the options (the reference answers with a database error)"
                )))
            }
        }
        (LeafKind::Number, Value::Number(_)) => Ok(value.clone()),
        (LeafKind::Boolean, Value::Bool(_)) => Ok(value.clone()),
        (LeafKind::DateTime, Value::String(_)) => Ok(value.clone()),
        _ => Err(named(&format!(
            "{} where the field holds another kind of value",
            describe(value)
        ))),
    }
}

/// `like` / `ilike`. Served: a pattern that is literal text with a `%` at
/// either end, both or neither. A `_` or `\` or an inner `%` means more to
/// Postgres than a character; that, and (for `ilike`) text outside ASCII,
/// whose case folding is not shown equal, is refused by name.
fn like(
    ctx: &mut Ctx<'_>,
    leaf: &Leaf,
    insensitive: bool,
    pattern: &str,
    p: &str,
    isnull: &str,
) -> Result<Tri, Unsupported> {
    let operator = if insensitive { "ilike" } else { "like" };
    let refuse = |why: &str| {
        Unsupported::new(format!(
            "filter operator `{operator}` on `{}`: pattern {pattern:?} {why}",
            leaf.display
        ))
    };
    let starts = pattern.starts_with('%');
    let ends = pattern.len() > usize::from(starts) && pattern.ends_with('%');
    let core = &pattern[usize::from(starts)..pattern.len() - usize::from(ends)];
    if core.contains(['%', '_', '\\']) {
        return Err(refuse(
            "has `_`, `\\` or an inner `%`, which are wildcards or escapes in Postgres",
        ));
    }
    if insensitive && !core.is_ascii() {
        return Err(refuse(
            "has text outside ASCII (Postgres' case folding is not shown equal to ours)",
        ));
    }
    let text = if insensitive {
        core.to_ascii_lowercase()
    } else {
        core.to_string()
    };
    let subject = if insensitive {
        format!("string::lowercase({p})")
    } else {
        p.to_string()
    };
    let is_text = format!("type::is_string({p})");

    // `x` with no `%`: equality; `ilike ''` is the null-equivalent pattern.
    if !starts && !ends {
        if text.is_empty() {
            let empty = ctx.binds.bind("");
            return Ok(Tri::two_valued(format!("({isnull} OR {p} = {empty})")));
        }
        let bound = ctx.binds.bind(text);
        return Ok(Tri {
            t: format!("({is_text} AND {subject} = {bound})"),
            f: format!("({is_text} AND {subject} != {bound})"),
        });
    }
    // `%` or `%%`: every text.
    if text.is_empty() {
        return Ok(Tri {
            t: is_text.clone(),
            f: format!("({is_text} AND false)"),
        });
    }
    let function = match (starts, ends) {
        (true, true) => "string::contains",
        (false, true) => "string::starts_with",
        _ => "string::ends_with",
    };
    let bound = ctx.binds.bind(text);
    Ok(Tri {
        t: format!("({is_text} AND {function}({subject}, {bound}))"),
        f: format!("({is_text} AND !{function}({subject}, {bound}))"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::person;
    use serde_json::json;

    fn compiled(filter: Value) -> Result<(String, serde_json::Map<String, Value>), Unsupported> {
        let object = person();
        let mut binds = Binds::new();
        let compiled = compile(&object, Some(&filter), &mut binds)?;
        Ok((compiled.condition, binds.into_map()))
    }

    fn refused(filter: Value) -> String {
        compiled(filter).expect_err("must be refused").0
    }

    fn of_companies(
        filter: Value,
    ) -> Result<(Compiled, serde_json::Map<String, Value>), Unsupported> {
        let workspace = crate::test_support::workspace();
        let company = workspace.object_by_name_singular("company").unwrap();
        let mut binds = Binds::new();
        let compiled = compile_in(&workspace, company, Some(&filter), &mut binds)?;
        Ok((compiled, binds.into_map()))
    }

    #[test]
    fn a_filter_through_a_one_to_many_relation_asks_whether_the_record_is_among_the_parents() {
        let live = "(data.deletedAt = NONE OR data.deletedAt = NULL)";
        let (compiled, binds) = of_companies(
            json!({"people": {"jobTitle": {"eq": "CEO"}, "name": {"firstName": {"is": "NOT_NULL"}}}}),
        )
        .unwrap();
        assert_eq!(
            compiled.condition,
            format!("(data.id IN $crm_f1) AND {live}")
        );
        assert!(compiled.fields.is_empty(), "the fields are the child's");
        assert_eq!(binds["crm_f1"], json!([]));
        let [people] = compiled.related.as_slice() else {
            panic!("{:?}", compiled.related);
        };
        assert_eq!(people.binding, "crm_f1");
        assert_eq!(
            people.object,
            Uuid::from_u128(crate::test_support::PERSON_ID)
        );
        assert_eq!(people.join_key, "companyId");
        // both conditions are asked of the same child
        assert!(people.condition.contains("data.jobTitle = $crm_f0"));
        assert!(people
            .condition
            .contains(" AND (data.name.firstName != NONE"));
        assert!(people.condition.ends_with(&format!(" AND {live}")));

        // nothing inside: any living child; a negation is the plain opposite
        let (compiled, _) = of_companies(json!({"not": {"people": {}}})).unwrap();
        assert!(compiled.condition.starts_with("!((data.id IN $crm_f0))"));
        assert_eq!(compiled.related[0].condition, format!("true AND {live}"));

        // the child's own word on `deletedAt` lifts nothing, the root's lifts the rule for both
        let (compiled, _) =
            of_companies(json!({"people": {"deletedAt": {"is": "NOT_NULL"}}})).unwrap();
        assert!(compiled.condition.ends_with(live));
        assert!(compiled.related[0].condition.ends_with(live));
        let (compiled, _) =
            of_companies(json!({"people": {}, "deletedAt": {"is": "NOT_NULL"}})).unwrap();
        assert!(!compiled.condition.contains(live));
        assert_eq!(compiled.related[0].condition, "true");
    }

    #[test]
    fn what_the_reference_rejects_in_a_filter_through_a_relation_is_rejected_in_its_words() {
        let rejection = |filter: Value| of_companies(filter).unwrap_err().1.unwrap().message;
        assert_eq!(
            rejection(json!({"people": {"company": {"name": {"eq": "x"}}}})),
            "Relation filter nesting deeper than 1 hop is not supported"
        );
        assert_eq!(
            rejection(json!({"people": {"id": {"eq": "x"}}})),
            "Invalid UUID value 'x' for field \"id\""
        );
        // a relation that is not one to many, and any relation where nobody reads the children first
        let workspace = crate::test_support::workspace();
        let to_one = json!({"company": {"name": {"eq": "x"}}});
        let refusal = compile_in(&workspace, &person(), Some(&to_one), &mut Binds::new());
        assert_eq!(refusal.unwrap_err().1, None);
        let company = workspace.object_by_name_singular("company").unwrap();
        let to_many = json!({"people": {}});
        let refusal = compile(company, Some(&to_many), &mut Binds::new());
        assert_eq!(refusal.unwrap_err().1, None);
    }

    #[test]
    fn a_select_is_compared_for_equality_against_its_options_and_nothing_else() {
        let object = crate::test_support::person_with_stage();
        let compile_one = |filter: Value| {
            let mut binds = Binds::new();
            compile(&object, Some(&filter), &mut binds).map(|c| (c.condition, binds.into_map()))
        };
        let (condition, binds) = compile_one(json!({"stage": {"eq": "NEW"}})).unwrap();
        assert!(condition.contains("data.stage"), "{condition}");
        assert_eq!(binds["crm_f0"], json!("NEW"));
        for filter in [
            json!({"stage": {"neq": "NEW"}}),
            json!({"stage": {"in": ["NEW", "MEETING"]}}),
            json!({"stage": {"is": "NULL"}}),
            json!({"stage": {"is": "NOT_NULL"}}),
            json!({"not": {"stage": {"eq": "MEETING"}}}),
        ] {
            assert!(compile_one(filter.clone()).is_ok(), "{filter}");
        }
        // a value that is no option is a database error on the reference (its text
        // names the workspace schema): refused, never answered with nothing
        for filter in [
            json!({"stage": {"eq": "NOPE"}}),
            json!({"stage": {"in": ["NEW", "new"]}}),
            json!({"stage": {"eq": ""}}),
            json!({"stage": {"gt": "NEW"}}),
            json!({"stage": {"ilike": "%N%"}}),
        ] {
            assert!(compile_one(filter.clone()).is_err(), "{filter}");
        }
        let message = compile_one(json!({"stage": {"eq": "NOPE"}})).unwrap_err().0;
        assert!(message.contains("not one of the options"), "{message}");
        // a select with no options in its definition is not filtered
        refused(json!({"city": {"in": ["A"]}}));
    }

    #[test]
    fn a_uuid_the_reference_rejects_is_a_rejection_with_its_exact_error() {
        // `isValidUuid`: version 1-8, variant 8 / 9 / a / b
        for value in [
            "nope",
            "",
            "20202020-0000-0000-0000-000000000000",
            "20202020-a305-91e7-8c72-ba44072a4c58",
            "20202020-a305-41e7-cc72-ba44072a4c58",
        ] {
            for filter in [
                json!({"id": {"eq": value}}),
                json!({"and": [{}, {"id": {"in": ["20202020-a305-41e7-8c72-ba44072a4c58", value]}}]}),
            ] {
                let rejection = compiled(filter).unwrap_err().1.expect("a rejection");
                assert_eq!(
                    rejection.message,
                    format!("Invalid UUID value '{value}' for field \"id\"")
                );
                assert_eq!(rejection.sub_code, "INVALID_ARGS_FILTER");
                assert_eq!(rejection.code, "BAD_USER_INPUT");
                assert_eq!(
                    rejection.user_friendly_message,
                    format!("Invalid value for UUID: \"'{value}'\"")
                );
                assert_eq!(
                    rejection.to_json()["extensions"]["code"],
                    json!("BAD_USER_INPUT")
                );
            }
        }
        // a string whose inspect form is not certain (a quote) is refused, not rejected
        assert!(compiled(json!({"id": {"eq": "it's"}}))
            .unwrap_err()
            .1
            .is_none());
        // what the reference accepts: versions 1-5, the four variants, either case
        for value in [
            "20202020-A305-41E7-8C72-BA44072A4C58",
            "20202020-a305-11e7-9c72-ba44072a4c58",
            "20202020-a305-51e7-ac72-ba44072a4c58",
            "20202020-a305-31e7-bc72-ba44072a4c58",
        ] {
            assert!(compiled(json!({"id": {"eq": value}})).is_ok(), "{value}");
        }
    }

    #[test]
    fn an_empty_filter_is_the_soft_delete_rule_alone() {
        let object = person();
        for filter in [None, Some(json!({})), Some(Value::Null)] {
            let mut binds = Binds::new();
            let compiled = compile(&object, filter.as_ref(), &mut binds).unwrap();
            assert_eq!(
                compiled.condition,
                "(data.deletedAt = NONE OR data.deletedAt = NULL)"
            );
            assert!(!compiled.names_deleted_at);
            assert!(binds.is_empty());
        }
    }

    #[test]
    fn naming_deleted_at_anywhere_drops_the_soft_delete_rule() {
        let (text, _) = compiled(
            json!({"and":[{"id":{"eq":"20202020-b305-41e7-8c72-ba44072a4c58"}},
            {"or":[{"deletedAt":{"is":"NULL"}},{"deletedAt":{"is":"NOT_NULL"}}]}]}),
        )
        .unwrap();
        // The only mentions of deletedAt are the two the filter wrote.
        assert_eq!(text.matches("data.deletedAt").count(), 4, "{text}");
        let (text, _) = compiled(json!({"not":{"deletedAt":{"is":"NOT_NULL"}}})).unwrap();
        assert!(text.contains("data.deletedAt"));
        // Without the name the rule is appended.
        let (text, _) = compiled(json!({"jobTitle":{"eq":"x"}})).unwrap();
        assert!(
            text.ends_with("(data.deletedAt = NONE OR data.deletedAt = NULL)"),
            "{text}"
        );
    }

    #[test]
    fn every_value_is_a_binding_and_text_holds_only_stored_names() {
        let (text, binds) = compiled(json!({
            "or":[{"name":{"firstName":{"ilike":"%Smith%"}}},{"name":{"lastName":{"ilike":"%Smith%"}}}],
            "companyId":{"in":["20202020-a305-41e7-8c72-ba44072a4c58"]},
            "position":{"gt":1}
        }))
        .unwrap();
        assert!(!text.contains("Smith"), "{text}");
        assert!(!text.contains("20202020"), "{text}");
        assert!(!text.contains('\''), "no literal in the text: {text}");
        assert!(text.contains("data.name.firstName") && text.contains("data.companyId"));
        // lower-cased for ilike, UUID lower-cased, number kept
        assert!(binds.values().any(|v| v == &json!("smith")));
        assert!(binds
            .values()
            .any(|v| v == &json!(["20202020-a305-41e7-8c72-ba44072a4c58"])));
        assert!(binds.values().any(|v| v == &json!(1)));
    }

    #[test]
    fn a_hostile_name_or_value_does_not_reach_the_text() {
        for key in ["name; DELETE crm_r_x", "data.x", "`", "nope", "company"] {
            refused(json!({ key: {"eq": "x"} }));
        }
        let (text, binds) = compiled(json!({"jobTitle":{"eq":"x'; DELETE crm_r_x; --"}})).unwrap();
        assert!(!text.contains("DELETE"), "{text}");
        assert!(binds
            .values()
            .any(|v| v.as_str().is_some_and(|s| s.contains("DELETE"))));
        refused(json!({"name":{"firstName; x":{"eq":"x"}}}));
        refused(json!({"name":{"firstName":{"eq; x":"x"}}}));
    }

    #[test]
    fn what_is_not_served_is_refused_by_name() {
        let m = refused(json!({"jobTitle":{"startsWith":"a"}}));
        assert!(m.contains("startsWith") && m.contains("jobTitle"), "{m}");
        let m = refused(json!({"jobTitle":{"gt":"a"}}));
        assert!(m.contains("collation"), "{m}");
        let m = refused(json!({"jobTitle":{"ilike":"%a_b%"}}));
        assert!(m.contains("ilike") && m.contains("a_b"), "{m}");
        refused(json!({"jobTitle":{"ilike":"%a\\%%"}}));
        refused(json!({"jobTitle":{"ilike":"%a%b%"}}));
        let m = refused(json!({"jobTitle":{"ilike":"%é%"}}));
        assert!(m.contains("ASCII"), "{m}");
        refused(json!({"city":{"eq":"A"}}));
        refused(json!({"emails":{"primaryEmail":{"eq":"a"}}, "name":{"eq":"x"}}));
        refused(json!({"id":{"eq":"not-a-uuid"}}));
        refused(json!({"id":{"in":[]}}));
        refused(json!({"position":{"eq":null}}));
        refused(json!({"position":{"eq":"1"}}));
        refused(json!({"createdAt":{"eq":"2026-11-18T09:30:00.123456Z"}}));
        refused(json!({"createdAt":{"eq":"2026-11-18T10:30:00+01:00"}}));
        refused(json!({"createdAt":{"in":["2026-11-18T09:30:00Z"]}}));
        refused(json!({"and":{"jobTitle":{"eq":"a"}}}));
        refused(json!({"or":{"jobTitle":{"eq":"a"}}}));
        refused(json!({"jobTitle":"x"}));
        refused(json!({"jobTitle":{"is":"MAYBE"}}));
        refused(json!({"jobTitle":{"foo":1}}));
    }

    #[test]
    fn date_time_comparisons_cut_at_the_millisecond() {
        let (text, binds) = compiled(json!({"createdAt":{"gte":"2026-11-17T23:00:00Z"}})).unwrap();
        assert!(text.contains("data.createdAt >= $crm_f0"), "{text}");
        assert_eq!(binds["crm_f0"], json!("2026-11-17T23:00:00.000000Z"));
        // gt: past the last microsecond of the millisecond
        let (text, binds) =
            compiled(json!({"createdAt":{"gt":"2026-11-17T23:00:00.123Z"}})).unwrap();
        assert!(text.contains("data.createdAt > $crm_f1"), "{text}");
        assert_eq!(binds["crm_f1"], json!("2026-11-17T23:00:00.123999Z"));
        // two decimals are a millisecond too (.12 is .120)
        let (_, binds) = compiled(json!({"createdAt":{"eq":"2026-11-17T23:00:00.12Z"}})).unwrap();
        assert_eq!(binds["crm_f0"], json!("2026-11-17T23:00:00.120000Z"));
        assert_eq!(binds["crm_f1"], json!("2026-11-17T23:00:00.120999Z"));
    }

    /// WP-052: the store keeps an `''` apart from a null, and each filter picks what the reference's picks
    /// (`eck/contract/v2.59.3/empty-text/`, `mixed.classes`): over a column holding a null, an `''` and a value,
    /// `is NULL` / `eq ""` / `ilike ""` pick the null and the `''`; `is NOT_NULL` the `''` and the value (not the null);
    /// `neq ""` the value; `in [""]` the `''`; `ilike "%%"` the `''` and the value; `neq "x"` all three.
    #[test]
    fn an_empty_text_and_a_null_are_told_apart_by_each_filter() {
        let null = "(data.jobTitle = NONE OR data.jobTitle = NULL)";
        let not_null = "(data.jobTitle != NONE AND data.jobTitle != NULL)";
        // picks the null and the '': the null test, widened with the empty text
        for filter in [
            json!({"jobTitle": {"is": "NULL"}}),
            json!({"jobTitle": {"eq": ""}}),
            json!({"jobTitle": {"ilike": ""}}),
            json!({"jobTitle": {"like": ""}}),
        ] {
            let (text, binds) = compiled(filter.clone()).unwrap();
            assert!(
                text.contains(&format!("({null} OR data.jobTitle = $crm_f0)")),
                "{filter}: {text}"
            );
            assert_eq!(binds["crm_f0"], json!(""), "{filter}");
        }
        // picks the '' and the value, never a null: not null (an `''` is stored as `""`, which is not null)
        let (text, _) = compiled(json!({"jobTitle": {"is": "NOT_NULL"}})).unwrap();
        assert!(
            text.contains(not_null) && !text.contains("= $crm_f"),
            "{text}"
        );
        // picks the value only: not null and not the empty text
        let (text, _) = compiled(json!({"jobTitle": {"neq": ""}})).unwrap();
        assert!(
            text.contains(&format!("({not_null} AND data.jobTitle != $crm_f0)")),
            "{text}"
        );
        // picks the '' only: not null and in the list
        let (text, binds) = compiled(json!({"jobTitle": {"in": [""]}})).unwrap();
        assert!(
            text.contains(&format!("({not_null} AND data.jobTitle IN $crm_f0)")),
            "{text}"
        );
        assert_eq!(binds["crm_f0"], json!([""]));
        // picks the '' and the value: a text, whatever it holds
        for operator in ["ilike", "like"] {
            let (text, _) = compiled(json!({"jobTitle": {operator: "%%"}})).unwrap();
            assert!(text.contains("type::is_string(data.jobTitle)"), "{text}");
        }
        // picks all three: not the value `x` (a null and an empty text are not that value)
        let (text, binds) = compiled(json!({"jobTitle": {"neq": "x"}})).unwrap();
        assert!(
            text.contains(&format!("({null} OR data.jobTitle != $crm_f0)")),
            "{text}"
        );
        assert_eq!(binds["crm_f0"], json!("x"));
    }

    #[test]
    fn null_equivalent_text_widens_as_the_reference_does() {
        let (text, _) = compiled(json!({"jobTitle":{"eq":""}})).unwrap();
        assert!(
            text.contains("data.jobTitle = NULL) OR data.jobTitle = $crm_f0"),
            "{text}"
        );
        let (text, _) = compiled(json!({"jobTitle":{"neq":""}})).unwrap();
        assert!(text.contains("data.jobTitle != $crm_f0"), "{text}");
        assert!(!text.contains("jobTitle = NULL)"), "{text}");
        // neq of a value includes the nulls (`f != :p OR f IS NULL`)
        let (text, _) = compiled(json!({"jobTitle":{"neq":"a"}})).unwrap();
        assert!(
            text.contains(
                "(data.jobTitle = NONE OR data.jobTitle = NULL) OR data.jobTitle != $crm_f0"
            ),
            "{text}"
        );
    }

    #[test]
    fn negation_swaps_true_and_false_so_that_null_stays_unknown() {
        // not(jobTitle = 'a'): the "true" side is "non-null and not equal".
        let (text, _) = compiled(json!({"not":{"jobTitle":{"eq":"a"}}})).unwrap();
        assert!(
            text.starts_with("(data.jobTitle != NONE AND data.jobTitle != NULL) AND !(data.jobTitle = $crm_f0)")
                || text.starts_with("((data.jobTitle != NONE AND data.jobTitle != NULL) AND !(data.jobTitle = $crm_f0))"),
            "{text}"
        );
        // de Morgan through and/or: not(a or b) is (not a) and (not b)
        let (text, _) =
            compiled(json!({"not":{"or":[{"jobTitle":{"eq":"a"}},{"position":{"lt":3}}]}}))
                .unwrap();
        assert!(text.contains(" AND "), "{text}");
    }

    #[test]
    fn like_forms() {
        let (text, binds) = compiled(json!({"jobTitle":{"ilike":"%Eng%"}})).unwrap();
        assert!(text.contains("string::contains(string::lowercase(data.jobTitle), $crm_f0)"));
        assert_eq!(binds["crm_f0"], json!("eng"));
        let (text, _) = compiled(json!({"jobTitle":{"like":"Eng%"}})).unwrap();
        assert!(
            text.contains("string::starts_with(data.jobTitle, $crm_f0)"),
            "{text}"
        );
        let (text, _) = compiled(json!({"jobTitle":{"like":"%neer"}})).unwrap();
        assert!(
            text.contains("string::ends_with(data.jobTitle, $crm_f0)"),
            "{text}"
        );
        let (text, _) = compiled(json!({"jobTitle":{"ilike":"Engineer"}})).unwrap();
        assert!(
            text.contains("string::lowercase(data.jobTitle) = $crm_f0"),
            "{text}"
        );
        let (text, binds) = compiled(json!({"jobTitle":{"ilike":""}})).unwrap();
        assert!(
            text.contains("data.jobTitle = NULL) OR data.jobTitle = $crm_f0"),
            "{text}"
        );
        assert_eq!(binds["crm_f0"], json!(""));
        let (text, _) = compiled(json!({"jobTitle":{"ilike":"%%"}})).unwrap();
        assert!(text.contains("type::is_string(data.jobTitle)"), "{text}");
        // a pattern that is just "%" is every text, not an empty-core prefix
        let (text, _) = compiled(json!({"jobTitle":{"ilike":"%"}})).unwrap();
        assert!(text.contains("type::is_string(data.jobTitle)"), "{text}");
        // a non-ASCII pattern is served for the case-sensitive like only
        compiled(json!({"jobTitle":{"like":"%é%"}})).unwrap();
    }

    #[test]
    fn composite_parts_and_multiple_keys_are_anded() {
        let (text, _) =
            compiled(json!({"name":{"firstName":{"eq":"A"},"lastName":{"eq":"B"}}})).unwrap();
        assert!(text.contains("data.name.firstName") && text.contains("data.name.lastName"));
        assert!(text.contains(" AND "));
    }

    #[test]
    fn an_empty_condition_restricts_nothing_in_and_or_not() {
        // what the reference does (eck/docs/notes/first-native-reads.md)
        let rule = "(data.deletedAt = NONE OR data.deletedAt = NULL)";
        for filter in [
            json!({"or": []}),
            json!({"or": [{}]}),
            json!({"and": []}),
            json!({"and": [{}]}),
            json!({"not": {}}),
        ] {
            let (text, binds) = compiled(filter.clone()).unwrap();
            assert_eq!(text, rule, "{filter}");
            assert!(binds.is_empty());
        }
        // an empty child of `or` is dropped, not read as "everything"
        let (with_empty, _) = compiled(json!({"or": [{}, {"position": {"gt": 1}}]})).unwrap();
        let (without, _) = compiled(json!({"or": [{"position": {"gt": 1}}]})).unwrap();
        assert_eq!(with_empty, without);
    }

    #[test]
    fn nesting_is_bounded() {
        let mut filter = json!({"jobTitle":{"eq":"a"}});
        for _ in 0..12 {
            filter = json!({"not": filter});
        }
        assert!(refused(filter).contains("levels deep"));
    }
}
