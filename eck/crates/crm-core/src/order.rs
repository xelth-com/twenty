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

use crate::leaf::{is_composite_key, resolve_leaf, Leaf, LeafKind};
use crate::metadata::ObjectMetadata;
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
    pub leaf: Leaf,
    pub direction: Direction,
}

/// The ordering of a request: the client's keys, then the id tie-break.
pub fn compile(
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
        let (leaf, direction) = if is_composite_key(object, key) {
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
            (resolve_leaf(object, key, Some(part))?, direction)
        } else {
            (resolve_leaf(object, key, None)?, value)
        };
        let Value::String(direction) = direction else {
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
        terms.push(Term { leaf, direction });
    }
    // The tie-break, unless the client already orders by the id.
    if !terms.iter().any(|term| term.leaf.path == ["id"]) {
        let leaf = resolve_leaf(object, "id", None)?;
        terms.push(Term {
            leaf,
            direction: Direction::AscNullsLast,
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
}

pub fn to_sql(terms: &[Term]) -> OrderSql {
    let mut extra = String::new();
    let mut keys: Vec<String> = Vec::with_capacity(terms.len() * 2);
    for (index, term) in terms.iter().enumerate() {
        let p = term.leaf.expr();
        let dir = if term.direction.ascending() {
            "ASC"
        } else {
            "DESC"
        };
        // Ascending puts nulls first and descending puts them last, in the
        // database; the other two placements add the null test as a key
        // ahead of the value.
        // The id is never null, so its placement is the database's order.
        let natural =
            term.direction.ascending() == term.direction.nulls_first() || term.leaf.path == ["id"];
        if natural {
            keys.push(format!("{p} {dir}"));
        } else {
            let column = format!("crm_o{index}");
            extra.push_str(&format!(", ({p} = NONE OR {p} = NULL) AS {column}"));
            // nulls last (ascending): the test ascending, false first;
            // nulls first (descending): the test descending, true first.
            keys.push(format!("{column} {dir}"));
            keys.push(format!("{p} {dir}"));
        }
    }
    OrderSql {
        extra_columns: extra,
        order_by: keys.join(", "),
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
