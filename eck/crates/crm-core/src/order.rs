//! An `orderBy` argument -> an ordering, with the null placement made
//! explicit, and the text of its `ORDER BY`.
//!
//! The reference orders by the list the client sends plus a tie-break on the
//! id: `{id: AscNullsLast}` (upstream's `DEFAULT_ID_ORDER_BY_TIEBREAKER`),
//! left out when the list already orders by `id`. SurrealDB orders ascending
//! as absent, null, then values, and descending as the exact reverse. Absent
//! and null are one here, so a value that may be empty is ordered by a column
//! that reads both as null (`crm_v<n>`): as two blocks they would break the
//! tie by the id, and a cursor page, whose condition takes them as one, would
//! lose rows. That leaves null, then values, and its reverse, so two
//! of the four placements - `AscNullsLast` and `DescNullsFirst` - need a
//! second sort key that says "is null" (`SELECT ..., (<null test>) AS
//! crm_o<n>`), and the other two are the database's own order.
//!
//! Text is the known risk: Postgres orders it by the database's collation,
//! SurrealDB by code points. [`TextOrder`] says what to do about it. With
//! [`TextOrder::Collate`] (WP-053) a text term is not put into the statement:
//! the executor reads the text terms' values with the ids, in the order of the
//! remaining terms ([`text_plan`], [`text_keys_sql`]), and [`sort_by_text`]
//! sorts them in Rust by the reference's collation (`crm-collate`).

use std::cmp::Ordering;
use std::collections::HashSet;

use serde_json::Value;
use uuid::Uuid;

use crate::document::{key_entries, KeyKind};
use crate::leaf::{is_composite_key, resolve_leaf, Leaf, LeafKind};
use crate::metadata::{
    join_column_name, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata,
};
use crate::Unsupported;

/// What the ordering does with text columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOrder {
    /// Order text by code point (the database's order): a measuring aid, NOT the
    /// reference's order.
    CodePoint,
    /// Refuse any ordering by a text column, by name.
    Refuse,
    /// Order text in the reference's order (glibc 2.41 `en_US.utf8`, through
    /// `crm-collate`): the text terms are sorted in Rust ([`text_plan`]).
    Collate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderOptions {
    pub text: TextOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    AscNullsFirst,
    AscNullsLast,
    DescNullsFirst,
    DescNullsLast,
}

impl Direction {
    pub fn parse(text: &str) -> Option<Direction> {
        Some(match text {
            "AscNullsFirst" => Direction::AscNullsFirst,
            "AscNullsLast" => Direction::AscNullsLast,
            "DescNullsFirst" => Direction::DescNullsFirst,
            "DescNullsLast" => Direction::DescNullsLast,
            _ => return None,
        })
    }

    pub fn ascending(self) -> bool {
        matches!(self, Direction::AscNullsFirst | Direction::AscNullsLast)
    }

    pub fn nulls_first(self) -> bool {
        matches!(self, Direction::AscNullsFirst | Direction::DescNullsFirst)
    }
}

/// One key of the ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    /// The value ordered by: of the record, or, when `via` is set, of the
    /// record its relation points at.
    pub leaf: Leaf,
    pub direction: Direction,
    /// Set when the key is a field of a related record
    /// (`orderBy: [{thread: {lastActivityAt: ...}}]`).
    pub via: Option<Via>,
}

impl Term {
    /// Where a cursor holds the term's value: `["name", "firstName"]`,
    /// `["company", "name"]`.
    pub fn cursor_path(&self) -> Vec<String> {
        let field = self.via.iter().map(|via| via.field.clone());
        field.chain(self.leaf.path.iter().cloned()).collect()
    }

    /// True for the record's own id.
    pub fn is_id(&self) -> bool {
        self.via.is_none() && self.leaf.path == ["id"]
    }
}

/// A many-to-one relation an ordering goes through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Via {
    /// The relation's name (`thread`): where a cursor holds the value.
    pub field: String,
    /// The key of the record that holds the target's id (`threadId`).
    pub join_key: String,
    /// The object the relation points at.
    pub target: Uuid,
    /// Whether the target has `deletedAt`: the reference joins only live
    /// records, so a deleted target reads as no target.
    pub target_has_deleted_at: bool,
}

/// The ordering of a request: the client's keys, then the id tie-break. A
/// field of a related record is refused: see [`compile_in`].
pub fn compile(
    object: &ObjectMetadata,
    order_by: Option<&Value>,
    options: &OrderOptions,
) -> Result<Vec<Term>, Unsupported> {
    compile_with(None, object, order_by, options)
}

/// As [`compile`], knowing the workspace: an ordering by a field of the
/// record a many-to-one relation points at is served (a text field of it
/// too, under [`TextOrder::Collate`]).
pub fn compile_in(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    order_by: Option<&Value>,
    options: &OrderOptions,
) -> Result<Vec<Term>, Unsupported> {
    compile_with(Some(workspace), object, order_by, options)
}

/// A relation field named in an `orderBy`, with the field of its target
/// that is ordered by, and the direction.
fn relation_term(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    key: &str,
    value: &Value,
) -> Result<(Leaf, Value, Via), Unsupported> {
    let field = object
        .field_by_name(key)
        .filter(|field| field.field_type.is_relation())
        .ok_or_else(|| {
            Unsupported::new(format!(
                "`{key}` is not a field of {}",
                object.name_singular
            ))
        })?;
    let to_one = matches!(
        &field.relation,
        Some(relation) if relation.relation_type == Some(RelationType::ManyToOne)
    ) && match field.field_type {
        FieldType::Relation => true,
        FieldType::MorphRelation => !field.is_morph_head(),
        _ => false,
    };
    if !to_one {
        return Err(Unsupported::new(format!(
            "`orderBy` on the relation `{key}` of {}: not a many-to-one relation",
            object.name_singular
        )));
    }
    let join_key = join_column_name(key);
    let stored = key_entries(object)
        .iter()
        .any(|entry| entry.key == join_key && entry.kind == KeyKind::Join);
    let target = field
        .relation
        .as_ref()
        .and_then(|relation| relation.target_object_id)
        .and_then(|id| workspace.object_by_id(id));
    let (true, Some(target)) = (stored, target) else {
        return Err(Unsupported::new(format!(
            "`orderBy` on the relation `{key}` of {}: its join column or target is not known",
            object.name_singular
        )));
    };
    let Value::Object(inner) = value else {
        return Err(Unsupported::new(format!(
            "`orderBy` on the relation `{key}` without a field of the related record"
        )));
    };
    if inner.len() != 1 {
        return Err(Unsupported::new(format!(
            "an `orderBy` on `{key}` with {} fields of the related record (one per entry is served)",
            inner.len()
        )));
    }
    let (name, direction) = inner.iter().next().expect("one entry");
    let (mut leaf, direction) = if is_composite_key(target, name) {
        let Value::Object(parts) = direction else {
            return Err(Unsupported::new(format!(
                "`orderBy` on `{key}.{name}`, a composite field, without a part"
            )));
        };
        if parts.len() != 1 {
            return Err(Unsupported::new(format!(
                "an `orderBy` on `{key}.{name}` with {} parts (one per entry is served)",
                parts.len()
            )));
        }
        let (part, direction) = parts.iter().next().expect("one part");
        (resolve_leaf(target, name, Some(part))?, direction.clone())
    } else {
        (resolve_leaf(target, name, None)?, direction.clone())
    };
    leaf.display = format!("{key}.{}", leaf.display);
    Ok((
        leaf,
        direction,
        Via {
            field: key.to_string(),
            join_key,
            target: target.id,
            target_has_deleted_at: target.has_deleted_at(),
        },
    ))
}

fn compile_with(
    workspace: Option<&WorkspaceMetadata>,
    object: &ObjectMetadata,
    order_by: Option<&Value>,
    options: &OrderOptions,
) -> Result<Vec<Term>, Unsupported> {
    let mut terms: Vec<Term> = Vec::new();
    let entries: Vec<&Value> = match order_by {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.iter().collect(),
        Some(single @ Value::Object(_)) => vec![single],
        Some(_) => {
            return Err(Unsupported::new(
                "an `orderBy` that is neither a list nor an object",
            ))
        }
    };
    for entry in entries {
        let Value::Object(map) = entry else {
            return Err(Unsupported::new("an `orderBy` entry that is not an object"));
        };
        // One field per entry: what the reference does with several is not
        // established, and the frontend never sends it.
        if map.len() != 1 {
            return Err(Unsupported::new(format!(
                "an `orderBy` entry with {} fields (one per entry is served)",
                map.len()
            )));
        }
        let (key, value) = map.iter().next().expect("one entry");
        let relation = object
            .field_by_name(key)
            .is_some_and(|field| field.field_type.is_relation());
        let mut via = None;
        let (leaf, direction) = if let (true, Some(workspace)) = (relation, workspace) {
            let (leaf, direction, link) = relation_term(workspace, object, key, value)?;
            via = Some(link);
            (leaf, direction)
        } else if is_composite_key(object, key) {
            let Value::Object(parts) = value else {
                return Err(Unsupported::new(format!(
                    "`orderBy` on the composite `{key}` without a part"
                )));
            };
            if parts.len() != 1 {
                return Err(Unsupported::new(format!(
                    "an `orderBy` on `{key}` with {} parts (one per entry is served)",
                    parts.len()
                )));
            }
            let (part, direction) = parts.iter().next().expect("one part");
            (resolve_leaf(object, key, Some(part))?, direction.clone())
        } else {
            (resolve_leaf(object, key, None)?, value.clone())
        };
        let Value::String(direction) = &direction else {
            return Err(Unsupported::new(format!(
                "the direction of `orderBy` on `{}` is not a string",
                leaf.display
            )));
        };
        let direction = Direction::parse(direction).ok_or_else(|| {
            Unsupported::new(format!(
                "`orderBy` direction `{direction}` on `{}`",
                leaf.display
            ))
        })?;
        check_orderable(&leaf, options)?;
        terms.push(Term {
            leaf,
            direction,
            via,
        });
    }
    // The tie-break, unless the client already orders by the id.
    if !terms.iter().any(Term::is_id) {
        let leaf = resolve_leaf(object, "id", None)?;
        terms.push(Term {
            leaf,
            direction: Direction::AscNullsLast,
            via: None,
        });
    }
    Ok(terms)
}

fn check_orderable(leaf: &Leaf, options: &OrderOptions) -> Result<(), Unsupported> {
    match leaf.kind {
        LeafKind::Uuid | LeafKind::Number | LeafKind::Boolean | LeafKind::DateTime => Ok(()),
        LeafKind::Text => match options.text {
            TextOrder::CodePoint | TextOrder::Collate => Ok(()),
            TextOrder::Refuse => Err(Unsupported::new(format!(
                "`orderBy` on the text field `{}`: Postgres orders text by collation, \
                 this store by code point, and the two orders are not equal",
                leaf.display
            ))),
        },
        LeafKind::Select => Err(Unsupported::new(format!(
            "`orderBy` on the select field `{}`: Postgres orders an enum by its declaration, \
             this store by the text of the value",
            leaf.display
        ))),
        LeafKind::Other(kind) => Err(Unsupported::new(format!(
            "`orderBy` on `{}`, {kind}",
            leaf.display
        ))),
    }
}

/// The text of an ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderSql {
    /// Extra columns for the projection, each with a leading comma (empty
    /// when none is needed): `, (<null test>) AS crm_o1`.
    pub extra_columns: String,
    /// The text after `ORDER BY`.
    pub order_by: String,
    /// The bindings the text uses: the table of a related record, named
    /// after the index of its term (`crm_ot1`), with the object whose table it is.
    pub bindings: Vec<(String, Uuid)>,
}

/// The expression that reads a term's value in a statement over a row.
pub(crate) fn term_expr(term: &Term, index: usize, bindings: &mut Vec<(String, Uuid)>) -> String {
    let p = term.leaf.expr();
    let Some(via) = &term.via else {
        return p;
    };
    // The related record is fetched by its id from its table (a binding); a
    // row with no related record, or a deleted one, reads as null.
    let name = format!("crm_ot{index}");
    bindings.push((name.clone(), via.target));
    let join = format!("data.{}", via.join_key);
    let target = format!("type::record(${name}, {join})");
    let field = p.replacen("data.", &format!("{target}.data."), 1);
    if via.target_has_deleted_at {
        format!(
            "(IF {join} = NONE OR {join} = NULL THEN NULL ELSE (IF {target}.data.deletedAt = NONE OR {target}.data.deletedAt = NULL THEN {field} ELSE NULL END) END)"
        )
    } else {
        format!("(IF {join} = NONE OR {join} = NULL THEN NULL ELSE {field} END)")
    }
}

pub fn to_sql(terms: &[Term]) -> OrderSql {
    to_sql_from(terms, 0)
}

/// As [`to_sql`] for the terms that come after `start` others: the names of the
/// extra columns and of the bindings are numbered from `start`, so they never
/// collide with those of the first `start` terms (which a text ordering writes
/// with [`text_keys_sql`]).
pub fn to_sql_from(terms: &[Term], start: usize) -> OrderSql {
    let mut extra = String::new();
    let mut keys: Vec<String> = Vec::with_capacity(terms.len() * 2);
    let mut bindings: Vec<(String, Uuid)> = Vec::new();
    for (position, term) in terms.iter().enumerate() {
        let index = start + position;
        let p = term_expr(term, index, &mut bindings);
        let dir = if term.direction.ascending() {
            "ASC"
        } else {
            "DESC"
        };
        // Ascending puts nulls first and descending puts them last, in the
        // database; the other two placements add the null test as a key
        // ahead of the value.
        // The id is never null, so its placement is the database's order.
        let natural = term.direction.ascending() == term.direction.nulls_first() || term.is_id();
        // `ORDER BY` takes a path or the name of a column, not an expression. Only a path is read from an index, so a leaf that is never
        // empty keeps it: a write stores every key and checks NOT NULL, a rule that makes a key needed asks for `NoNulls`.
        let value = if term.via.is_some() || (term.leaf.nullable && !term.is_id()) {
            let column = format!("crm_v{index}");
            extra.push_str(&format!(
                ", (IF {p} = NONE THEN NULL ELSE {p} END) AS {column}"
            ));
            column
        } else {
            p.clone()
        };
        if natural {
            keys.push(format!("{value} {dir}"));
        } else {
            let column = format!("crm_o{index}");
            extra.push_str(&format!(", ({p} = NONE OR {p} = NULL) AS {column}"));
            // nulls last (ascending): the test ascending, false first;
            // nulls first (descending): the test descending, true first.
            keys.push(format!("{column} {dir}"));
            keys.push(format!("{value} {dir}"));
        }
    }
    OrderSql {
        extra_columns: extra,
        order_by: keys.join(", "),
        bindings,
    }
}

/// The number of leading text terms of an ordering, `None` when it has no text
/// term. The text terms must come first: one or more, then terms the database
/// orders by itself (numbers, dates, booleans, ids), then the tie-break. A text
/// term after a term that is not text is refused by name: its order within the
/// groups the earlier terms leave could not be read as one sort of the keys.
pub fn text_plan(terms: &[Term]) -> Result<Option<usize>, Unsupported> {
    let is_text = |term: &Term| term.leaf.kind == LeafKind::Text;
    let leading = terms.iter().take_while(|term| is_text(term)).count();
    if leading == 0 && !terms.iter().any(is_text) {
        return Ok(None);
    }
    if let Some(late) = terms[leading..].iter().find(|term| is_text(term)) {
        let before = &terms[leading];
        return Err(Unsupported::new(format!(
            "`orderBy` on the text field `{}` after `{}`: a text ordering is served only when the text              fields come first, then the fields the database orders itself",
            late.leaf.display, before.leaf.display
        )));
    }
    Ok(Some(leading))
}

/// The statement text of the key read of a text ordering: the columns that carry
/// the text terms' values (`crm_t<index>`), and the ordering of the remaining
/// terms (those after the first `text_terms`) with the columns it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextKeysSql {
    /// `, (<value>) AS crm_t0, ...` for the projection, then the extra columns
    /// of the remaining ordering.
    pub columns: String,
    /// The text after `ORDER BY`: the remaining terms, the tie-break included.
    pub order_by: String,
    /// The bindings it uses (a related record's table, by the index of its term).
    pub bindings: Vec<(String, Uuid)>,
}

/// The key read of a text ordering over `terms`, whose first `text_terms` are text.
pub fn text_keys_sql(terms: &[Term], text_terms: usize) -> TextKeysSql {
    let mut columns = String::new();
    let mut bindings: Vec<(String, Uuid)> = Vec::new();
    for (index, term) in terms[..text_terms].iter().enumerate() {
        let value = term_expr(term, index, &mut bindings);
        columns.push_str(&format!(", ({value}) AS crm_t{index}"));
    }
    let rest = to_sql_from(&terms[text_terms..], text_terms);
    columns.push_str(&rest.extra_columns);
    bindings.extend(rest.bindings);
    TextKeysSql {
        columns,
        order_by: rest.order_by,
        bindings,
    }
}

/// One record of a text ordering: its id and the value of each text term (`None`
/// for a null or an absent value; `Some("")` is an empty text, which is a text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    pub id: String,
    pub values: Vec<Option<String>>,
}

/// Sorts `rows` by the text terms, each in its direction, in the reference's
/// collation. The sort is stable: rows equal in every text term keep the order
/// they came in, which is the database's order of the remaining terms.
///
/// A null goes where the term's placement says; an empty text is the lowest
/// text, so it follows the direction like any other text (reference: nulls,
/// `''`, values for `AscNullsFirst`; `''`, values, nulls for `AscNullsLast`;
/// nulls, values, `''` for `DescNullsFirst`; values, `''`, nulls for
/// `DescNullsLast`, `eck/docs/notes/viewer-scope-and-empty-text.md` 2.3).
/// A text the collation does not cover (one that holds U+0000) refuses the
/// ordering by name.
pub fn sort_by_text(
    directions: &[Direction],
    rows: Vec<KeyRow>,
) -> Result<Vec<KeyRow>, Unsupported> {
    let mut keyed: Vec<(Vec<Option<Vec<u8>>>, KeyRow)> = Vec::with_capacity(rows.len());
    for row in rows {
        keyed.push((collation_keys(&row.values)?, row));
    }
    keyed.sort_by(|(a, _), (b, _)| compare_keys(directions, a, b));
    Ok(keyed.into_iter().map(|(_, row)| row).collect())
}

/// The rows of a sorted list ([`sort_by_text`]) that lie after a cursor whose
/// text values are `cursor`: those past it in the text terms, and of those
/// equal to it in every text term the ones whose id is in `rest_after` (the
/// database's word on the remaining terms).
pub fn after_text_cursor(
    directions: &[Direction],
    mut sorted: Vec<KeyRow>,
    cursor: &[Option<String>],
    rest_after: &HashSet<String>,
) -> Result<Vec<KeyRow>, Unsupported> {
    let at = collation_keys(cursor)?;
    // the sort made every row's key, so none of them fails here
    let place = |row: &KeyRow| {
        collation_keys(&row.values)
            .map_or(Ordering::Less, |keys| compare_keys(directions, &keys, &at))
    };
    let past = sorted.partition_point(|row| place(row) != Ordering::Greater);
    let equal = sorted.partition_point(|row| place(row) == Ordering::Less);
    let mut after = sorted.split_off(past);
    let mut rows: Vec<KeyRow> = sorted
        .drain(equal..)
        .filter(|row| rest_after.contains(&row.id))
        .collect();
    rows.append(&mut after);
    Ok(rows)
}

fn collation_keys(values: &[Option<String>]) -> Result<Vec<Option<Vec<u8>>>, Unsupported> {
    values
        .iter()
        .map(|value| {
            let key = value.as_deref().map(crm_collate::sort_key).transpose();
            key.map_err(|why| {
                Unsupported::new(format!(
                    "`orderBy` on a text that the collation does not cover: {why}"
                ))
            })
        })
        .collect()
}

fn compare_keys(
    directions: &[Direction],
    a: &[Option<Vec<u8>>],
    b: &[Option<Vec<u8>>],
) -> Ordering {
    for (index, direction) in directions.iter().enumerate() {
        let ordering = match (&a[index], &b[index]) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) if direction.nulls_first() => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) if direction.nulls_first() => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(x), Some(y)) if direction.ascending() => x.cmp(y),
            (Some(x), Some(y)) => y.cmp(x),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::person;
    use serde_json::json;

    const CODE_POINT: OrderOptions = OrderOptions {
        text: TextOrder::CodePoint,
    };

    #[test]
    fn a_select_is_not_ordered_by_its_text() {
        let object = crate::test_support::person_with_stage();
        let order = json!([{"stage": "AscNullsLast"}]);
        let message = compile(&object, Some(&order), &CODE_POINT).unwrap_err().0;
        assert!(
            message.contains("enum") && message.contains("stage"),
            "{message}"
        );
    }

    /// The column that reads a value with absent and null as one.
    fn column_of(value: &str, index: usize) -> String {
        format!(", (IF {value} = NONE THEN NULL ELSE {value} END) AS crm_v{index}")
    }

    fn terms(order_by: Value) -> Vec<(String, Direction)> {
        compile(&person(), Some(&order_by), &CODE_POINT)
            .unwrap()
            .into_iter()
            .map(|t| (t.leaf.display, t.direction))
            .collect()
    }

    #[test]
    fn the_id_tie_break_is_added_unless_the_client_orders_by_id() {
        assert_eq!(
            terms(json!([{"position":"AscNullsFirst"}])),
            vec![
                ("position".to_string(), Direction::AscNullsFirst),
                ("id".to_string(), Direction::AscNullsLast)
            ]
        );
        assert_eq!(
            terms(json!([{"id":"DescNullsLast"}])),
            vec![("id".to_string(), Direction::DescNullsLast)]
        );
        let none = compile(&person(), None, &CODE_POINT).unwrap();
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].leaf.display, "id");
        assert_eq!(none[0].direction, Direction::AscNullsLast);
    }

    #[test]
    fn composite_parts_and_several_keys() {
        let got = terms(json!([
            {"name":{"firstName":"AscNullsLast"}},
            {"name":{"lastName":"AscNullsLast"}},
            {"position":"AscNullsFirst"}
        ]));
        assert_eq!(
            got.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
            ["name.firstName", "name.lastName", "position", "id"]
        );
    }

    #[test]
    fn the_four_placements_in_sql() {
        let sql = |dir: &str| {
            to_sql(&compile(&person(), Some(&json!([{"position": dir}])), &CODE_POINT).unwrap())
        };
        let value = column_of("data.position", 0);
        let s = sql("AscNullsFirst");
        assert_eq!(s.extra_columns, value);
        assert_eq!(s.order_by, "crm_v0 ASC, data.id ASC");
        let s = sql("DescNullsLast");
        assert_eq!(s.extra_columns, value);
        assert_eq!(s.order_by, "crm_v0 DESC, data.id ASC");
        let s = sql("AscNullsLast");
        assert_eq!(
            s.extra_columns,
            format!("{value}, (data.position = NONE OR data.position = NULL) AS crm_o0")
        );
        assert_eq!(s.order_by, "crm_o0 ASC, crm_v0 ASC, data.id ASC");
        let s = sql("DescNullsFirst");
        assert_eq!(s.order_by, "crm_o0 DESC, crm_v0 DESC, data.id ASC");
        // a field no record may leave empty needs no column
        let mut object = person();
        for field in &mut object.fields {
            field.is_nullable = false;
        }
        let order = json!([{"position": "AscNullsFirst"}]);
        let s = to_sql(&compile(&object, Some(&order), &CODE_POINT).unwrap());
        assert_eq!(s.extra_columns, "");
        assert_eq!(s.order_by, "data.position ASC, data.id ASC");
        // a needed relation can be empty all the same
        let order = json!([{"companyId": "AscNullsFirst"}]);
        let s = to_sql(&compile(&object, Some(&order), &CODE_POINT).unwrap());
        assert_eq!(s.extra_columns, column_of("data.companyId", 0));
    }

    /// WP-052: only a null moves with `NULLS FIRST / LAST`; an empty text is the lowest text. The reference, on a column
    /// holding nulls, empty texts and values (`eck/contract/v2.59.3/empty-text/`, `mixed.order`): `AscNullsFirst` nulls, `''`,
    /// values; `AscNullsLast` `''`, values, nulls; `DescNullsFirst` nulls, values, `''`; `DescNullsLast` values, `''`, nulls.
    /// The database's own order is null, then the strings with `''` first, descending the reverse, so the first and
    /// last placements need nothing, and the other two a key that is true for a real null only - never for an `''`.
    #[test]
    fn an_empty_text_is_a_text_and_only_a_null_moves_with_the_null_placements() {
        let sql = |dir: &str| {
            to_sql(&compile(&person(), Some(&json!([{"jobTitle": dir}])), &CODE_POINT).unwrap())
        };
        let value = column_of("data.jobTitle", 0);
        let s = sql("AscNullsFirst");
        assert_eq!(s.extra_columns, value);
        assert_eq!(s.order_by, "crm_v0 ASC, data.id ASC");
        let s = sql("DescNullsLast");
        assert_eq!(s.extra_columns, value);
        assert_eq!(s.order_by, "crm_v0 DESC, data.id ASC");
        for (dir, key) in [("AscNullsLast", "ASC"), ("DescNullsFirst", "DESC")] {
            let s = sql(dir);
            assert_eq!(
                s.extra_columns,
                format!("{value}, (data.jobTitle = NONE OR data.jobTitle = NULL) AS crm_o0"),
                "{dir}: the null test is for a null, not for an empty text"
            );
            assert_eq!(
                s.order_by,
                format!("crm_o0 {key}, crm_v0 {key}, data.id ASC")
            );
        }
    }

    #[test]
    fn a_field_of_a_related_record_is_ordered_by_through_its_join_column() {
        use crate::test_support::{workspace, COMPANY_ID, PERSON_ID};
        let ws = workspace();
        let person = ws.object_by_id(Uuid::from_u128(PERSON_ID)).unwrap();
        let terms = compile_in(
            &ws,
            person,
            Some(&json!([{"company": {"position": "AscNullsLast"}}])),
            &CODE_POINT,
        )
        .unwrap();
        assert_eq!(terms.len(), 2);
        assert_eq!(terms[0].leaf.display, "company.position");
        let via = terms[0].via.as_ref().expect("through the relation");
        assert_eq!(via.join_key, "companyId");
        assert_eq!(via.target, Uuid::from_u128(COMPANY_ID));
        assert!(via.target_has_deleted_at);
        // the tie-break is the person's own id
        assert!(terms[1].via.is_none() && terms[1].leaf.display == "id");
        let sql = to_sql(&terms);
        // the related record is fetched by id from a bound table; a missing or deleted one reads as null
        assert_eq!(
            sql.bindings,
            vec![("crm_ot0".to_string(), Uuid::from_u128(COMPANY_ID))]
        );
        let read = "type::record($crm_ot0, data.companyId)";
        let value = format!(
            "(IF data.companyId = NONE OR data.companyId = NULL THEN NULL ELSE (IF {read}.data.deletedAt = NONE OR {read}.data.deletedAt = NULL THEN {read}.data.position ELSE NULL END) END)"
        );
        // the value is a column of its own (ORDER BY takes no expression), then the null test on the expression
        assert_eq!(
            sql.extra_columns,
            format!(
                "{}, ({value} = NONE OR {value} = NULL) AS crm_o0",
                column_of(&value, 0)
            )
        );
        assert_eq!(sql.order_by, "crm_o0 ASC, crm_v0 ASC, data.id ASC");
        // an ordering by the related record's id is not the tie-break
        let by_id = compile_in(
            &ws,
            person,
            Some(&json!([{"company": {"id": "AscNullsFirst"}}])),
            &CODE_POINT,
        )
        .unwrap();
        assert_eq!(by_id.len(), 2);
        assert!(by_id[1].via.is_none());
    }

    #[test]
    fn what_cannot_be_ordered_through_a_relation_is_refused_by_name() {
        use crate::test_support::{workspace, PERSON_ID};
        let ws = workspace();
        let person = ws.object_by_id(Uuid::from_u128(PERSON_ID)).unwrap();
        let refuse = OrderOptions {
            text: TextOrder::Refuse,
        };
        // text stays refused (collation): the same message as for the record's own text
        let m = compile_in(
            &ws,
            person,
            Some(&json!([{"company": {"name": "AscNullsLast"}}])),
            &refuse,
        )
        .unwrap_err()
        .0;
        assert!(m.contains("company.name") && m.contains("collation"), "{m}");
        for (bad, needle) in [
            (json!([{"company": "AscNullsLast"}]), "without a field"),
            (json!([{"company": {"nope": "AscNullsLast"}}]), "nope"),
            (
                json!([{"company": {"position": "AscNullsLast", "id": "AscNullsLast"}}]),
                "2 fields",
            ),
            (
                json!([{"company": {"domainName": "AscNullsLast"}}]),
                "without a part",
            ),
            (json!([{"company": {"position": "Sideways"}}]), "Sideways"),
            (json!([{"company": {"people": "AscNullsLast"}}]), "people"),
        ] {
            let m = compile_in(&ws, person, Some(&bad), &CODE_POINT)
                .unwrap_err()
                .0;
            assert!(m.contains(needle), "{bad}: {m}");
        }
        // without the workspace the relation cannot be followed
        assert!(compile(
            person,
            Some(&json!([{"company": {"position": "AscNullsLast"}}])),
            &CODE_POINT
        )
        .is_err());
    }

    #[test]
    fn text_is_refused_when_asked_to_and_everything_else_by_name() {
        let refuse = OrderOptions {
            text: TextOrder::Refuse,
        };
        let m = compile(
            &person(),
            Some(&json!([{"jobTitle":"AscNullsLast"}])),
            &refuse,
        )
        .unwrap_err()
        .0;
        assert!(m.contains("jobTitle") && m.contains("collation"), "{m}");
        let m = compile(
            &person(),
            Some(&json!([{"name":{"firstName":"AscNullsLast"}}])),
            &refuse,
        )
        .unwrap_err()
        .0;
        assert!(m.contains("name.firstName"), "{m}");
        for bad in [
            json!([{"city":"AscNullsFirst"}]),
            json!([{"emails":{"additionalEmails":"AscNullsFirst"}}]),
            json!([{"name":"AscNullsFirst"}]),
            json!([{"position":"Sideways"}]),
            json!([{"position":"AscNullsFirst","id":"AscNullsFirst"}]),
            json!([{"name":{"firstName":"AscNullsFirst","lastName":"AscNullsFirst"}}]),
            json!([{"nope":"AscNullsFirst"}]),
            json!([{"company":"AscNullsFirst"}]),
            json!([{"position":1}]),
            json!([7]),
            json!("AscNullsFirst"),
        ] {
            assert!(
                compile(&person(), Some(&bad), &CODE_POINT).is_err(),
                "{bad} must be refused"
            );
        }
    }

    const COLLATE: OrderOptions = OrderOptions {
        text: TextOrder::Collate,
    };

    fn collate_terms(order_by: Value) -> Vec<Term> {
        compile(&person(), Some(&order_by), &COLLATE).unwrap()
    }

    fn row(id: &str, values: &[Option<&str>]) -> KeyRow {
        KeyRow {
            id: id.into(),
            values: values.iter().map(|v| v.map(str::to_owned)).collect(),
        }
    }

    fn ids(rows: &[KeyRow]) -> Vec<&str> {
        rows.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn collate_serves_text_terms_and_the_shape_is_text_first() {
        // text, then a number, then the tie-break: served
        let t = collate_terms(json!([
            {"jobTitle": "AscNullsLast"},
            {"name": {"firstName": "DescNullsFirst"}},
            {"position": "AscNullsFirst"}
        ]));
        assert_eq!(text_plan(&t).unwrap(), Some(2));
        // no text term: not a text ordering
        let t = collate_terms(json!([{"position": "AscNullsFirst"}]));
        assert_eq!(text_plan(&t).unwrap(), None);
        // only text and the tie-break
        let t = collate_terms(json!([{"jobTitle": "AscNullsLast"}]));
        assert_eq!(text_plan(&t).unwrap(), Some(1));
        // a text term after a non-text term: refused by name
        let t = collate_terms(json!([
            {"position": "AscNullsFirst"},
            {"jobTitle": "AscNullsLast"}
        ]));
        let m = text_plan(&t).unwrap_err().0;
        assert!(
            m.contains("jobTitle") && m.contains("position") && m.contains("after"),
            "{m}"
        );
        // after the id too
        let t = collate_terms(json!([{"id": "AscNullsFirst"}, {"jobTitle": "AscNullsLast"}]));
        assert!(text_plan(&t).is_err());
    }

    #[test]
    fn the_key_read_orders_by_the_remaining_terms_and_carries_the_text_values() {
        let t = collate_terms(json!([
            {"jobTitle": "DescNullsFirst"},
            {"position": "AscNullsLast"}
        ]));
        let sql = text_keys_sql(&t, 1);
        assert_eq!(
            sql.columns,
            format!(
                ", (data.jobTitle) AS crm_t0{}, (data.position = NONE OR data.position = NULL) AS crm_o1",
                column_of("data.position", 1)
            )
        );
        assert_eq!(sql.order_by, "crm_o1 ASC, crm_v1 ASC, data.id ASC");
        assert!(sql.bindings.is_empty());
        // only the tie-break remains
        let t = collate_terms(json!([{"name": {"firstName": "AscNullsFirst"}}]));
        let sql = text_keys_sql(&t, 1);
        assert_eq!(sql.columns, ", (data.name.firstName) AS crm_t0");
        assert_eq!(sql.order_by, "data.id ASC");
    }

    #[test]
    fn a_text_term_through_a_relation_is_a_column_of_its_own_with_its_own_binding() {
        use crate::test_support::{workspace, COMPANY_ID, PERSON_ID};
        let ws = workspace();
        let person = ws.object_by_id(Uuid::from_u128(PERSON_ID)).unwrap();
        let t = compile_in(
            &ws,
            person,
            Some(&json!([{"company": {"name": "AscNullsLast"}}, {"position": "AscNullsFirst"}])),
            &COLLATE,
        )
        .unwrap();
        assert_eq!(text_plan(&t).unwrap(), Some(1));
        let sql = text_keys_sql(&t, 1);
        assert_eq!(
            sql.bindings,
            vec![("crm_ot0".to_string(), Uuid::from_u128(COMPANY_ID))]
        );
        assert!(sql.columns.contains("AS crm_t0"), "{}", sql.columns);
        assert!(sql
            .columns
            .contains("type::record($crm_ot0, data.companyId)"));
        // the remaining terms are numbered after the text ones: no name is used twice
        assert_eq!(sql.order_by, "crm_v1 ASC, data.id ASC");
    }

    #[test]
    fn null_and_empty_text_under_the_four_placements() {
        // ids: n = null, e = '', a/b = values
        let rows = || {
            vec![
                row("b", &[Some("b")]),
                row("n", &[None]),
                row("a", &[Some("a")]),
                row("e", &[Some("")]),
            ]
        };
        let sort = |d| ids(&sort_by_text(&[d], rows()).unwrap()).join("");
        assert_eq!(sort(Direction::AscNullsFirst), "neab");
        assert_eq!(sort(Direction::AscNullsLast), "eabn");
        assert_eq!(sort(Direction::DescNullsFirst), "nbae");
        assert_eq!(sort(Direction::DescNullsLast), "baen");
    }

    #[test]
    fn text_is_ordered_by_the_collation_not_by_code_point() {
        let rows = vec![
            row("3p", &[Some("3Pillar Global")]),
            row("br", &[Some("[24]7.ai")]),
            row("ac", &[Some("ACS Technologies")]),
            row("ai", &[Some("airSlate")]),
            row("ab", &[Some("Airtable")]),
        ];
        let sorted = sort_by_text(&[Direction::AscNullsFirst], rows).unwrap();
        // punctuation does not count before the last level; case is ignored at the first
        assert_eq!(ids(&sorted), ["br", "3p", "ac", "ai", "ab"]);
    }

    #[test]
    fn several_text_terms_with_mixed_directions_and_a_stable_tie() {
        let rows = vec![
            row("1", &[Some("a"), Some("x")]),
            row("2", &[Some("b"), Some("x")]),
            row("3", &[Some("a"), Some("y")]),
            row("4", &[Some("b"), None]),
            row("5", &[Some("a"), Some("x")]),
            row("6", &[None, Some("x")]),
        ];
        // first ascending nulls last, second descending nulls first
        let sorted = sort_by_text(
            &[Direction::AscNullsLast, Direction::DescNullsFirst],
            rows.clone(),
        )
        .unwrap();
        // a: y(3), x(1, 5 in the order they came); b: null(4), x(2); null first term last (6)
        assert_eq!(ids(&sorted), ["3", "1", "5", "4", "2", "6"]);
        // records equal in every text term keep the order they arrived in (the
        // database's order of the remaining terms): reversed input, reversed tie
        let mut reversed = rows;
        reversed.reverse();
        let sorted = sort_by_text(
            &[Direction::AscNullsLast, Direction::DescNullsFirst],
            reversed,
        )
        .unwrap();
        assert_eq!(ids(&sorted), ["3", "5", "1", "4", "2", "6"]);
    }

    #[test]
    fn a_text_with_nul_refuses_the_ordering_by_name() {
        let rows = vec![row("1", &[Some("a")]), row("2", &[Some("a\u{0}b")])];
        let m = sort_by_text(&[Direction::AscNullsFirst], rows)
            .unwrap_err()
            .0;
        assert!(m.contains("U+0000") && m.contains("collation"), "{m}");
    }
}
