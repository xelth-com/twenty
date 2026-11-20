//! An `orderBy` argument -> an ordering, with the null placement made
//! explicit, and the text of its `ORDER BY`.
//!
//! The reference orders by the list the client sends plus a tie-break on the
//! id: `{id: AscNullsLast}` (upstream's `DEFAULT_ID_ORDER_BY_TIEBREAKER`),
//! left out when the list already orders by `id`. SurrealDB orders ascending
//! as absent, null, then values, and descending as the exact reverse, so two
//! of the four placements - `AscNullsLast` and `DescNullsFirst` - need a
//! second sort key that says "is null" (`SELECT ..., (<null test>) AS
//! crm_o<n>`), and the other two are the database's own order.
//!
//! Text is the known risk: Postgres orders it by the database's collation,
//! SurrealDB by code points. [`TextOrder`] says what to do about it.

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
    /// Order text by code point (the database's order).
    CodePoint,
    /// Refuse any ordering by a text column, by name.
    Refuse,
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

/// A many-to-one relation an ordering goes through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Via {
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
/// record a many-to-one relation points at is served (not for text, whose
/// collation is another package).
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
    if !terms
        .iter()
        .any(|term| term.via.is_none() && term.leaf.path == ["id"])
    {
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
            TextOrder::CodePoint => Ok(()),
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
fn term_expr(term: &Term, index: usize, bindings: &mut Vec<(String, Uuid)>) -> String {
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
    let mut extra = String::new();
    let mut keys: Vec<String> = Vec::with_capacity(terms.len() * 2);
    let mut bindings: Vec<(String, Uuid)> = Vec::new();
    for (index, term) in terms.iter().enumerate() {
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
        let natural = term.direction.ascending() == term.direction.nulls_first()
            || (term.via.is_none() && term.leaf.path == ["id"]);
        // `ORDER BY` takes a path or the name of a column, not an expression:
        // the value of a term through a relation is a column of its own.
        let value = if term.via.is_some() {
            let column = format!("crm_v{index}");
            extra.push_str(&format!(", ({p}) AS {column}"));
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
        let s = sql("AscNullsFirst");
        assert_eq!(s.extra_columns, "");
        assert_eq!(s.order_by, "data.position ASC, data.id ASC");
        let s = sql("DescNullsLast");
        assert_eq!(s.extra_columns, "");
        assert_eq!(s.order_by, "data.position DESC, data.id ASC");
        let s = sql("AscNullsLast");
        assert_eq!(
            s.extra_columns,
            ", (data.position = NONE OR data.position = NULL) AS crm_o0"
        );
        assert_eq!(s.order_by, "crm_o0 ASC, data.position ASC, data.id ASC");
        let s = sql("DescNullsFirst");
        assert_eq!(s.order_by, "crm_o0 DESC, data.position DESC, data.id ASC");
    }

    /// WP-052: only a null moves with `NULLS FIRST / LAST`; an empty text is the lowest text. The reference, on a column
    /// holding nulls, empty texts and values (`eck/contract/v2.59.3/empty-text/`, `mixed.order`): `AscNullsFirst` nulls, `''`,
    /// values; `AscNullsLast` `''`, values, nulls; `DescNullsFirst` nulls, values, `''`; `DescNullsLast` values, `''`, nulls.
    /// The database's own order is absent, null, then the strings with `''` first, descending the reverse, so the first and
    /// last placements need nothing, and the other two a key that is true for a real null only - never for an `''`.
    #[test]
    fn an_empty_text_is_a_text_and_only_a_null_moves_with_the_null_placements() {
        let sql = |dir: &str| {
            to_sql(&compile(&person(), Some(&json!([{"jobTitle": dir}])), &CODE_POINT).unwrap())
        };
        let s = sql("AscNullsFirst");
        assert_eq!(s.extra_columns, "");
        assert_eq!(s.order_by, "data.jobTitle ASC, data.id ASC");
        let s = sql("DescNullsLast");
        assert_eq!(s.extra_columns, "");
        assert_eq!(s.order_by, "data.jobTitle DESC, data.id ASC");
        for (dir, key) in [("AscNullsLast", "ASC"), ("DescNullsFirst", "DESC")] {
            let s = sql(dir);
            assert_eq!(
                s.extra_columns, ", (data.jobTitle = NONE OR data.jobTitle = NULL) AS crm_o0",
                "{dir}: the null test is for a null, not for an empty text"
            );
            assert_eq!(
                s.order_by,
                format!("crm_o0 {key}, data.jobTitle {key}, data.id ASC")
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
            format!(", ({value}) AS crm_v0, ({value} = NONE OR {value} = NULL) AS crm_o0")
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
}
