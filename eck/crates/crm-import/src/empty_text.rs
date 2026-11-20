//! An empty text is not a null (WP-052, part B).
//!
//! The record API shows `""` for a text that is null and for a text that is `''`, so a copy made by reading
//! records cannot tell them apart. The reference's filters can (`eck/contract/v2.59.3/empty-text/`): `in: [""]`
//! picks `''` and never a null, while `eq: ""`, `is: NULL` and `ilike: ""` pick both. The importer therefore asks,
//! through the public API only, which records hold `''` in each text field and each text part of a composite, and
//! stores `""` for those and null for every other `""` it is shown (`canonicalize` keeps `""`, WP-031 fourth
//! amendment, so the importer is the one that decides).
//!
//! The question for a text: `{leaf: {in: [""]}}` (rich text's `markdown` is a TEXT part for the API too). A field the
//! API refuses the question for is listed as not asked and stays null.
//!
//! `--verify` asks the same questions the other way round: per text field, how many `''` and how many nulls the
//! reference holds, against the store's (`check_empty_text`).

use std::collections::{BTreeMap, HashSet};

use serde_json::{json, Value};
use uuid::Uuid;

use crm_core::document::Data;
use crm_core::leaf::{resolve_leaf, LeafKind};
use crm_core::metadata::{composite_sub_fields, FieldType, ObjectMetadata};

use crate::api::{Endpoint, GraphqlErrors, TwentyApi};
use crate::fetch::{Pager, ReadFailure};

/// A text a record holds: a text field, or a text part of a composite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextLeaf {
    /// The stored key, and for a part the part: `["tagline"]`, `["name", "firstName"]`.
    pub path: Vec<String>,
    /// `tagline`, `name.firstName`.
    pub display: String,
}

/// Every text leaf of the object's active fields, in the order of its fields.
pub fn text_leaves(object: &ObjectMetadata) -> Vec<TextLeaf> {
    let mut out = Vec::new();
    for field in object.fields.iter().filter(|field| field.is_active) {
        if field.field_type == FieldType::Text {
            out.push(TextLeaf {
                path: vec![field.name.clone()],
                display: field.name.clone(),
            });
        } else if field.field_type.is_composite() {
            for sub in composite_sub_fields(&field.field_type) {
                let Ok(leaf) = resolve_leaf(object, &field.name, Some(sub.name)) else {
                    continue;
                };
                let rich_text = field.field_type == FieldType::RichText && sub.name == "markdown";
                if leaf.kind == LeafKind::Text || rich_text {
                    out.push(TextLeaf {
                        path: leaf.path,
                        display: leaf.display,
                    });
                }
            }
        }
    }
    out
}

impl TextLeaf {
    fn wrap(&self, operators: &str) -> String {
        match self.path.as_slice() {
            [name] => format!("{{{name}: {operators}}}"),
            [field, part] => format!("{{{field}: {{{part}: {operators}}}}}"),
            _ => unreachable!("a leaf has one or two segments"),
        }
    }

    /// The condition that is true for a record that holds `''` here (not for a null, not for a value).
    pub fn empty_filter(&self) -> String {
        self.wrap("{in: [\"\"]}")
    }

    /// The condition that is true for a record that holds anything but a null here (`''` included).
    pub fn non_null_filter(&self) -> String {
        self.wrap("{is: NOT_NULL}")
    }
}

/// `{or: [a, b, ...]}`, or the one condition itself.
pub fn any_of(conditions: &[String]) -> String {
    match conditions {
        [one] => one.clone(),
        many => format!("{{or: [{}]}}", many.join(", ")),
    }
}

/// The `filter` argument for a condition over every record of the object, soft-deleted ones included (a filter that
/// names `deletedAt` is what shows them).
fn filter_arg(object: &ObjectMetadata, condition: &str) -> String {
    if object.has_deleted_at() {
        format!(
            "{{and: [{{or: [{{deletedAt: {{is: NULL}}}}, {{deletedAt: {{is: NOT_NULL}}}}]}}, {condition}]}}"
        )
    } else {
        condition.to_string()
    }
}

/// Why a question was not answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskFailure {
    /// The key may not read the object: its import says so.
    NotReadable(String),
    Failed(String),
}

impl AskFailure {
    pub fn text(&self) -> String {
        match self {
            AskFailure::NotReadable(why) | AskFailure::Failed(why) => why.clone(),
        }
    }
}

/// How many records of the object (soft-deleted ones included) satisfy the condition.
pub async fn count(
    api: &dyn TwentyApi,
    object: &ObjectMetadata,
    condition: &str,
) -> Result<u64, AskFailure> {
    let query = format!(
        "query {{ {}(first: 1, filter: {}) {{ totalCount }} }}",
        object.name_plural,
        filter_arg(object, condition)
    );
    let body = api
        .post(Endpoint::Graphql, &query, json!({}))
        .await
        .map_err(|e| AskFailure::Failed(e.to_string()))?;
    if let Some(errors) = GraphqlErrors::of(&body) {
        return Err(if errors.is_permission_refusal() {
            AskFailure::NotReadable(errors.text())
        } else {
            AskFailure::Failed(errors.text())
        });
    }
    body.get("data")
        .and_then(|d| d.get(&object.name_plural))
        .and_then(|c| c.get("totalCount"))
        .and_then(Value::as_u64)
        .ok_or_else(|| AskFailure::Failed("the answer has no totalCount".into()))
}

/// The ids of the records (soft-deleted ones included) that satisfy the condition.
async fn ids_of(
    api: &dyn TwentyApi,
    object: &ObjectMetadata,
    condition: &str,
    page: usize,
) -> Result<HashSet<Uuid>, AskFailure> {
    let query = format!(
        "query($after: String) {{ {}(first: {page}, after: $after, orderBy: [{{id: AscNullsFirst}}], filter: {}) {{ totalCount pageInfo {{ hasNextPage endCursor }} edges {{ node {{ id }} }} }} }}",
        object.name_plural,
        filter_arg(object, condition)
    );
    let mut pager = Pager::new(api, object, query);
    let mut ids = HashSet::new();
    loop {
        match pager.next_page().await {
            Ok(Some(nodes)) => {
                for node in nodes {
                    let id = node
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|id| Uuid::parse_str(id).ok())
                        .ok_or_else(|| AskFailure::Failed("a record without an id".into()))?;
                    ids.insert(id);
                }
            }
            Ok(None) => return Ok(ids),
            Err(ReadFailure::NotReadable(why)) => return Err(AskFailure::NotReadable(why)),
            Err(ReadFailure::Failed(why)) => return Err(AskFailure::Failed(why)),
        }
    }
}

/// Which records hold `''` where, for one object.
#[derive(Debug, Clone, Default)]
pub struct Empties {
    pub leaves: Vec<TextLeaf>,
    /// Per leaf (the same order), the ids of the records that hold `''`; empty for a leaf that was not asked.
    pub ids: Vec<HashSet<Uuid>>,
    /// The leaves the API refused the question for, with its words.
    pub unasked: Vec<(String, String)>,
    /// Set when the key may not read the object: nothing was asked after that, and the import says so.
    pub not_readable: bool,
}

/// The ids per leaf are paged this many at a time.
const IDS_PAGE: usize = 200;

/// Asks which records of the object hold `''` in which text. One question for the whole object first (the
/// condition that any leaf is `''`): most objects hold none, and are done with it. Then one question per leaf.
pub async fn find_empties(api: &dyn TwentyApi, object: &ObjectMetadata) -> Empties {
    let leaves = text_leaves(object);
    let mut out = Empties {
        ids: vec![HashSet::new(); leaves.len()],
        leaves,
        ..Empties::default()
    };
    if out.leaves.is_empty() {
        return out;
    }
    let any = any_of(
        &out.leaves
            .iter()
            .map(TextLeaf::empty_filter)
            .collect::<Vec<_>>(),
    );
    match count(api, object, &any).await {
        Ok(0) => return out,
        Err(AskFailure::NotReadable(_)) => {
            out.not_readable = true;
            return out;
        }
        // nonzero, or a question the API would not answer as one: leaf by leaf
        Ok(_) | Err(AskFailure::Failed(_)) => {}
    }
    for index in 0..out.leaves.len() {
        let condition = out.leaves[index].empty_filter();
        let asked = match count(api, object, &condition).await {
            Ok(0) => Ok(HashSet::new()),
            Ok(_) => ids_of(api, object, &condition, IDS_PAGE).await,
            Err(e) => Err(e),
        };
        match asked {
            Ok(ids) => out.ids[index] = ids,
            Err(AskFailure::NotReadable(_)) => {
                out.not_readable = true;
                return out;
            }
            Err(AskFailure::Failed(why)) => {
                out.unasked.push((out.leaves[index].display.clone(), why))
            }
        }
    }
    out
}

fn slot<'a>(document: &'a mut Data, path: &[String]) -> Option<&'a mut Value> {
    let (first, rest) = path.split_first()?;
    let mut value = document.get_mut(first)?;
    for segment in rest {
        value = value.as_object_mut()?.get_mut(segment)?;
    }
    Some(value)
}

fn value_at<'a>(document: &'a Data, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let mut value = document.get(first)?;
    for segment in rest {
        value = value.as_object()?.get(segment)?;
    }
    Some(value)
}

impl Empties {
    /// The canonical document of a record as the API showed it - `""` for a null and for an `''` - made what the
    /// reference holds: `""` where the reference's question picked this record, null for every other `""`.
    pub fn localize(&self, id: Uuid, document: &mut Data) {
        for (leaf, holders) in self.leaves.iter().zip(&self.ids) {
            if let Some(value) = slot(document, &leaf.path) {
                if value.as_str() == Some("") && !holders.contains(&id) {
                    *value = Value::Null;
                }
            }
        }
    }

    /// Per leaf that holds any `''`, how many records do.
    pub fn counts(&self) -> Vec<(String, u64)> {
        self.leaves
            .iter()
            .zip(&self.ids)
            .filter(|(_, ids)| !ids.is_empty())
            .map(|(leaf, ids)| (leaf.display.clone(), ids.len() as u64))
            .collect()
    }
}

/// What the store holds of a leaf, counted over the records compared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub empty: u64,
    pub null: u64,
}

/// Adds a stored document's value at each leaf to the tallies.
pub fn tally(leaves: &[TextLeaf], tallies: &mut [Tally], document: &Data) {
    for (leaf, tally) in leaves.iter().zip(tallies.iter_mut()) {
        match value_at(document, &leaf.path) {
            Some(Value::String(text)) if text.is_empty() => tally.empty += 1,
            None | Some(Value::Null) => tally.null += 1,
            _ => {}
        }
    }
}

/// One leaf's counts in the store and in the reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyCheck {
    pub leaf: String,
    pub store: Tally,
    pub reference: Tally,
}

impl EmptyCheck {
    pub fn is_equal(&self) -> bool {
        self.store == self.reference
    }
}

/// The result of `check_empty_text` for one object.
#[derive(Debug, Clone, Default)]
pub struct EmptyTextChecks {
    /// Every leaf that was checked.
    pub checked: Vec<EmptyCheck>,
    /// Leaves the API would not answer for, with its words.
    pub unchecked: Vec<(String, String)>,
}

impl EmptyTextChecks {
    pub fn wrong(&self) -> impl Iterator<Item = &EmptyCheck> {
        self.checked.iter().filter(|check| !check.is_equal())
    }
}

/// Per text leaf of the object: the number of `''` and of null the reference holds (null = every record, soft-deleted
/// included, minus those with anything in the field), against what the store holds. `total` is the number of records the
/// reference counts for the object; `tallies` what the store holds, from the records compared.
pub async fn check_empty_text(
    api: &dyn TwentyApi,
    object: &ObjectMetadata,
    total: u64,
    tallies: &[Tally],
) -> EmptyTextChecks {
    let leaves = text_leaves(object);
    let mut out = EmptyTextChecks::default();
    if leaves.is_empty() {
        return out;
    }
    let any = any_of(
        &leaves
            .iter()
            .map(TextLeaf::empty_filter)
            .collect::<Vec<_>>(),
    );
    // 0 means no leaf holds an `''`; an answer that is not a number means ask each one
    let none_empty = matches!(count(api, object, &any).await, Ok(0));
    for (leaf, store) in leaves.iter().zip(tallies) {
        let empty = if none_empty {
            Ok(0)
        } else {
            count(api, object, &leaf.empty_filter()).await
        };
        let non_null = count(api, object, &leaf.non_null_filter()).await;
        match (empty, non_null) {
            (Ok(empty), Ok(non_null)) => out.checked.push(EmptyCheck {
                leaf: leaf.display.clone(),
                store: *store,
                reference: Tally {
                    empty,
                    null: total.saturating_sub(non_null),
                },
            }),
            (Err(e), _) | (_, Err(e)) => out.unchecked.push((leaf.display.clone(), e.text())),
        }
    }
    out
}

/// The counts of a report, by leaf: `object.leaf` -> (store, reference), for the leaves that hold any `''`.
pub fn holders(checks: &EmptyTextChecks) -> BTreeMap<String, (Tally, Tally)> {
    checks
        .checked
        .iter()
        .filter(|check| check.store.empty > 0 || check.reference.empty > 0)
        .map(|check| (check.leaf.clone(), (check.store, check.reference)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crm_core::metadata::FieldMetadata;

    fn field(id: u128, name: &str, field_type: FieldType) -> FieldMetadata {
        FieldMetadata {
            id: Uuid::from_u128(id),
            universal_identifier: name.to_string(),
            name: name.to_string(),
            field_type,
            is_nullable: true,
            is_active: true,
            relation: None,
            default_value: None,
            options: None,
            settings: None,
        }
    }

    fn object() -> ObjectMetadata {
        ObjectMetadata {
            id: Uuid::from_u128(1),
            name_singular: "person".into(),
            name_plural: "people".into(),
            is_active: true,
            is_system: false,
            is_standard_app: true,
            node_owned: false,
            fields: vec![
                field(1, "id", FieldType::Uuid),
                field(2, "jobTitle", FieldType::Text),
                field(3, "name", FieldType::FullName),
                field(4, "body", FieldType::RichText),
                field(5, "price", FieldType::Currency),
                field(6, "amount", FieldType::Number),
                field(7, "deletedAt", FieldType::DateTime),
            ],
        }
    }

    #[test]
    fn the_leaves_are_the_text_fields_and_the_text_parts() {
        let leaves = text_leaves(&object());
        let shown: Vec<&str> = leaves.iter().map(|l| l.display.as_str()).collect();
        assert_eq!(
            shown,
            [
                "jobTitle",
                "name.firstName",
                "name.lastName",
                "body.markdown",
                "price.currencyCode"
            ]
        );
        let mut inactive = object();
        inactive.fields[1].is_active = false;
        assert_eq!(text_leaves(&inactive).len(), 4);
    }

    #[test]
    fn the_questions_are_the_filters_that_tell_an_empty_text_from_a_null() {
        let leaves = text_leaves(&object());
        assert_eq!(leaves[0].empty_filter(), r#"{jobTitle: {in: [""]}}"#);
        assert_eq!(leaves[0].non_null_filter(), "{jobTitle: {is: NOT_NULL}}");
        assert_eq!(
            leaves[1].empty_filter(),
            r#"{name: {firstName: {in: [""]}}}"#
        );
        assert_eq!(
            leaves[3].empty_filter(),
            r#"{body: {markdown: {in: [""]}}}"#
        );
        assert_eq!(
            leaves[3].non_null_filter(),
            "{body: {markdown: {is: NOT_NULL}}}"
        );
        assert_eq!(any_of(&["{a}".into()]), "{a}");
        assert_eq!(any_of(&["{a}".into(), "{b}".into()]), "{or: [{a}, {b}]}");
        // deleted records are asked about too
        let with = filter_arg(&object(), "{x}");
        assert!(
            with.contains("deletedAt: {is: NULL}") && with.contains("deletedAt: {is: NOT_NULL}")
        );
        let mut without = object();
        without.fields.pop();
        assert_eq!(filter_arg(&without, "{x}"), "{x}");
    }

    #[test]
    fn a_shown_empty_text_is_stored_empty_only_for_the_records_the_reference_named() {
        let leaves = text_leaves(&object());
        let named = Uuid::from_u128(10);
        let other = Uuid::from_u128(11);
        let mut empties = Empties {
            ids: vec![HashSet::new(); leaves.len()],
            leaves,
            ..Empties::default()
        };
        empties.ids[0].insert(named);
        empties.ids[2].insert(named);
        let document = |_: ()| -> Data {
            serde_json::from_value(json!({
                "jobTitle": "",
                "name": {"firstName": "", "lastName": ""},
                "body": {"markdown": "", "tiptap": null},
                "price": {"currencyCode": "", "amountMicros": null},
            }))
            .unwrap()
        };
        let mut a = document(());
        empties.localize(named, &mut a);
        assert_eq!(a["jobTitle"], json!(""));
        assert_eq!(a["name"]["firstName"], Value::Null);
        assert_eq!(a["name"]["lastName"], json!(""));
        assert_eq!(a["body"]["markdown"], Value::Null);
        assert_eq!(a["price"]["currencyCode"], Value::Null);
        let mut b = document(());
        empties.localize(other, &mut b);
        assert_eq!(b["jobTitle"], Value::Null);
        assert_eq!(b["name"]["lastName"], Value::Null);
        // a value that is not empty is never touched
        let mut c: Data = serde_json::from_value(json!({"jobTitle": "x"})).unwrap();
        empties.localize(other, &mut c);
        assert_eq!(c["jobTitle"], json!("x"));
        assert_eq!(
            empties.counts(),
            [
                ("jobTitle".to_string(), 1),
                ("name.lastName".to_string(), 1)
            ]
        );
    }

    #[test]
    fn the_store_is_tallied_per_leaf() {
        let leaves = text_leaves(&object());
        let mut tallies = vec![Tally::default(); leaves.len()];
        for document in [
            json!({"jobTitle": "", "name": {"firstName": "a", "lastName": null}}),
            json!({"jobTitle": null, "name": {"firstName": "", "lastName": ""}}),
            json!({"jobTitle": "x"}),
        ] {
            tally(
                &leaves,
                &mut tallies,
                &serde_json::from_value(document).unwrap(),
            );
        }
        assert_eq!(tallies[0], Tally { empty: 1, null: 1 });
        assert_eq!(tallies[1], Tally { empty: 1, null: 1 }); // firstName: "", a, (absent)
        assert_eq!(tallies[2], Tally { empty: 1, null: 2 });
    }
}
