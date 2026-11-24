use std::path::PathBuf;

use graphql_parser::query::{Definition, OperationDefinition, Selection};
use serde_json::{json, Map, Value};
use uuid::Uuid;

use super::*;
use crate::args::{to_json, variables_of};
use crate::classify::parse;
use crate::metadata::model::{FieldMetadata, ObjectMetadata, RelationInfo, WorkspaceMetadata};
use crate::metadata::{FieldType, RelationType};
use crate::test_support::field;

const OPPORTUNITY: u128 = 0x0A;
const MEMBER: u128 = 0x0B;
const COMPANY: u128 = 0x0C;

fn to_one(name: &str, target: u128) -> FieldMetadata {
    let mut f = field(name, FieldType::Relation);
    f.relation = Some(RelationInfo {
        relation_type: Some(RelationType::ManyToOne),
        target_object_id: Some(Uuid::from_u128(target)),
        target_field_id: None,
        morph_id: None,
    });
    f
}

fn object(id: u128, singular: &str, plural: &str, fields: Vec<FieldMetadata>) -> ObjectMetadata {
    ObjectMetadata {
        id: Uuid::from_u128(id),
        name_singular: singular.into(),
        name_plural: plural.into(),
        is_active: true,
        is_system: false,
        is_standard_app: true,
        node_owned: false,
        fields,
    }
}

/// An opportunity as the recordings name its fields: `stage` a SELECT, `amount` a currency, `owner` and `company` to-one.
fn workspace() -> WorkspaceMetadata {
    let mut stage = field("stage", FieldType::Select);
    stage.options = Some(json!([
        {"id": "1", "value": "NEW", "label": "New", "position": 0},
        {"id": "2", "value": "MEETING", "label": "Meeting", "position": 1},
        {"id": "3", "value": "CUSTOMER", "label": "Customer", "position": 2}
    ]));
    let mut score = field("score", FieldType::Rating);
    score.options = Some(json!([
        {"id": "1", "value": "RATING_1", "label": "1", "position": 0},
        {"id": "2", "value": "RATING_2", "label": "2", "position": 1}
    ]));
    let mut traits = field("traits", FieldType::MultiSelect);
    traits.options = Some(json!([
        {"id": "1", "value": "CURIOUS", "label": "Curious", "position": 0},
        {"id": "2", "value": "FRIENDLY", "label": "Friendly", "position": 1}
    ]));
    // stage 1b item 11: the generated join keys of an inactive relation and of a morph relation's tail are no dimensions
    let mut former_owner = to_one("formerOwner", MEMBER);
    former_owner.is_active = false;
    let mut favorite = to_one("favorite", COMPANY);
    favorite.field_type = FieldType::MorphRelation;
    if let Some(relation) = favorite.relation.as_mut() {
        relation.morph_id = Some("another-head".into());
    }
    let opportunity = object(
        OPPORTUNITY,
        "opportunity",
        "opportunities",
        vec![
            field("id", FieldType::Uuid),
            field("name", FieldType::Text),
            stage,
            field("position", FieldType::Position),
            field("amount", FieldType::Currency),
            field("probability", FieldType::Number),
            field("flag", FieldType::Boolean),
            score,
            field("token", FieldType::Uuid),
            field("facts", FieldType::Array),
            traits,
            field("createdBy", FieldType::Actor),
            field("phones", FieldType::Phones),
            field("address", FieldType::Address),
            field("closeDate", FieldType::DateTime),
            field("createdAt", FieldType::DateTime),
            field("deletedAt", FieldType::DateTime),
            to_one("owner", MEMBER),
            to_one("company", COMPANY),
            former_owner,
            favorite,
        ],
    );
    let member = object(
        MEMBER,
        "workspaceMember",
        "workspaceMembers",
        vec![
            field("id", FieldType::Uuid),
            field("name", FieldType::FullName),
        ],
    );
    let company = object(
        COMPANY,
        "company",
        "companies",
        vec![field("id", FieldType::Uuid), field("name", FieldType::Text)],
    );
    WorkspaceMetadata::new(
        Uuid::parse_str("20202020-1c25-4d02-bf25-6aeccf7ea419").unwrap(),
        vec![opportunity, member, company],
    )
}

/// Plans the one root field of a document as the executor does: arguments as JSON with the variables put in.
fn plan_of(query: &str, variables: Value) -> Result<Planned, Unsupported> {
    let ws = workspace();
    let document = parse(query).expect("a document");
    let supplied = variables.as_object().cloned().unwrap_or_default();
    let vars = variables_of(&document, 0, &supplied);
    let selection = match &document.definitions[0] {
        Definition::Operation(OperationDefinition::Query(q)) => &q.selection_set,
        Definition::Operation(OperationDefinition::SelectionSet(s)) => s,
        _ => panic!("a query"),
    };
    let Selection::Field(root) = &selection.items[0] else {
        panic!("a field")
    };
    let mut arguments = Map::new();
    for (name, value) in &root.arguments {
        if let Some(v) = to_json(value, &vars).unwrap() {
            arguments.insert(name.clone(), v);
        }
    }
    let object = ws
        .object_by_id(Uuid::from_u128(OPPORTUNITY))
        .unwrap()
        .clone();
    plan(&ws, &object, &root.selection_set, &arguments, 50)
}

fn the_plan(query: &str, variables: Value) -> GroupByPlan {
    match plan_of(query, variables) {
        Ok(Planned::Plan(plan)) => *plan,
        other => panic!("not a plan: {other:?}"),
    }
}

fn refused(query: &str, variables: Value) -> String {
    match plan_of(query, variables) {
        Err(Unsupported(message, _)) => message,
        other => panic!("not refused by name: {other:?}"),
    }
}

fn recording(rel: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/v2.59.3/group-by")
        .join(format!("{rel}.json"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// Every recording of the data file whose request is in stage 1's gate is answered with the recorded error, byte for byte; the
/// others are refused by name (the gate is narrower than the reference's check where only that is recorded).
#[test]
fn the_refusals_of_the_data_file_are_the_recorded_ones() {
    let file: Value = serde_json::from_str(EMBEDDED).unwrap();
    let refusals = file["refusals"].as_object().unwrap();
    assert_eq!(refusals.len(), 10);
    let mut answered = 0;
    let mut by_name = Vec::new();
    for (id, rule) in refusals {
        for rel in rule["recordings"].as_array().unwrap() {
            let rel = rel.as_str().unwrap();
            let rec = recording(rel);
            if rec["request"]["query"]
                .as_str()
                .unwrap()
                .contains("companiesGroupBy")
            {
                by_name.push(rel.to_owned());
                continue;
            }
            match plan_of(
                rec["request"]["query"].as_str().unwrap(),
                rec["request"]["variables"].clone(),
            ) {
                Ok(Planned::Answer(entry)) => {
                    assert_eq!(
                        serde_json::to_string(&entry).unwrap(),
                        serde_json::to_string(&rec["response"]["body"]["errors"][0]).unwrap(),
                        "{id}: {rel}"
                    );
                    answered += 1;
                }
                Err(Unsupported(message, _)) => {
                    assert!(message.starts_with("group-by ("), "{rel}: {message}");
                    by_name.push(rel.to_owned());
                }
                other => panic!("{id}: {rel}: {other:?}"),
            }
        }
    }
    // the date input on a TEXT field (stage 2's dimension) and the string limit asked of a TEXT dimension of companies
    assert_eq!(
        by_name,
        ["validate/validate.date.on.nondate", "limits/limits.string"]
    );
    assert_eq!(answered, 15);
}

#[test]
fn the_string_limit_is_answered_on_a_served_dimension() {
    match plan_of(
        "{ opportunitiesGroupBy(groupBy: [{stage: true}], limit: \"3\") { totalCount } }",
        json!({}),
    ) {
        Ok(Planned::Answer(entry)) => assert_eq!(
            entry,
            recording("limits/limits.string")["response"]["body"]["errors"][0]
        ),
        other => panic!("{other:?}"),
    }
}

const BOARD: &str = "query OpportunitiesGroupByRecords($groupBy: [OpportunityGroupByInput!]!, $filter: OpportunityFilterInput, $orderByForRecords: [OpportunityOrderByInput!], $limit: Int, $offsetForRecords: Int) { opportunitiesGroupBy(groupBy: $groupBy filter: $filter orderByForRecords: $orderByForRecords limit: $limit offsetForRecords: $offsetForRecords) { groupByDimensionValues edges { node { id position stage } __typename } pageInfo { endCursor hasNextPage __typename } __typename } }";
const FIGURES: &str = "query OpportunitiesGroupByAggregates($groupBy: [OpportunityGroupByInput!]!, $filter: OpportunityFilterInput, $orderBy: [OpportunityOrderByWithGroupByInput!], $viewId: UUID, $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy filter: $filter orderBy: $orderBy viewId: $viewId limit: $limit) { groupByDimensionValues sumAmountAmountMicros __typename } }";

#[test]
fn the_boards_documents_are_planned() {
    let plan = the_plan(
        BOARD,
        json!({"filter": {"stage": {"in": ["NEW", "MEETING"]}}, "groupBy": {"stage": true}, "orderByForRecords": [{"position": "AscNullsFirst"}], "limit": 5, "offsetForRecords": 10}),
    );
    assert_eq!(plan.dimension.key, "stage");
    assert_eq!(plan.dimension.kind, DimensionKind::Select);
    assert_eq!((plan.limit, plan.offset, plan.client_keys), (5, 10, 1));
    let order: Vec<_> = plan
        .records_order
        .iter()
        .map(|t| t.leaf.display.as_str())
        .collect();
    assert_eq!(order, ["position", "id"]);
    assert!(plan.wants_records());
    assert_eq!(
        plan.filter,
        Some(json!({"stage": {"in": ["NEW", "MEETING"]}}))
    );

    let figures = the_plan(FIGURES, json!({"groupBy": {"stage": true}, "limit": 5}));
    assert!(!figures.wants_records());
    assert!(figures.records_order.is_empty());
    let sums = figures.sums();
    assert_eq!(sums.len(), 1);
    assert_eq!(sums[0].0, "sumAmountAmountMicros");
    assert_eq!(sums[0].1.path, ["amount", "amountMicros"]);

    // the relation grouping the frontend sends: the join column, with the "no value" filter
    let owner = the_plan(
        BOARD,
        json!({"filter": {"or": [{"ownerId": {"is": "NULL"}}]}, "groupBy": {"ownerId": true}, "orderByForRecords": [{"position": "AscNullsFirst"}], "limit": 1}),
    );
    assert_eq!(
        owner.dimension.kind,
        DimensionKind::ForeignKey {
            target: Uuid::from_u128(MEMBER)
        }
    );
    // rule 20: invalid limits mean 50; beyond Int is honoured
    for (limit, expected) in [
        (json!(null), 50),
        (json!(0), 50),
        (json!(-1), 50),
        (json!(1.5), 50),
        (json!(3.0), 3),
        (json!(2147483648u64), 2147483648),
    ] {
        let p = the_plan(FIGURES, json!({"groupBy": {"stage": true}, "limit": limit}));
        assert_eq!(p.limit, expected, "{limit}");
    }
    // rule 21: -1, 1.5, null, beyond Int
    for (offset, expected) in [
        (json!(-1), -1),
        (json!(1.5), 1),
        (json!(null), 0),
        (json!(2147483648u64), 2147483648),
    ] {
        let p = the_plan(
            BOARD,
            json!({"groupBy": {"stage": true}, "orderByForRecords": [{"position": "AscNullsFirst"}], "offsetForRecords": offset}),
        );
        assert_eq!(p.offset, expected, "{offset}");
    }
    // without edges an invalid orderByForRecords is not looked at (validate.ofr.noedges)
    the_plan(
        "{ opportunitiesGroupBy(groupBy: [{stage: true}], orderByForRecords: [{nope: AscNullsFirst}]) { totalCount groupByDimensionValues } }",
        json!({}),
    );
}

#[test]
fn everything_else_is_refused_by_name_with_its_reason() {
    let cases = [
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}, {name: true}]) { totalCount } }", "group-by (dimensions)"),
        ("{ opportunitiesGroupBy(groupBy: []) { totalCount } }", "group-by (dimensions)"),
        ("{ opportunitiesGroupBy(groupBy: [{position: true}]) { totalCount } }", "group-by (dimension)"),
        ("{ opportunitiesGroupBy(groupBy: [{closeDate: {granularity: DAY, timeZone: \"UTC\"}}]) { totalCount } }", "group-by (date)"),
        ("{ opportunitiesGroupBy(groupBy: [{owner: {name: {firstName: true}}}]) { totalCount } }", "group-by (relation)"),
        ("{ opportunitiesGroupBy(groupBy: [{amount: true}]) { totalCount } }", "group-by (dimension)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: {unnest: true}}]) { totalCount } }", "group-by (dimension)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderBy: [{name: AscNullsFirst}]) { totalCount } }", "group-by (group-order)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}]) { countUniqueValuesAmount } }", "group-by (aggregate)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}]) { countTrueFlag } }", "group-by (aggregate)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}]) { countUniqueValuesCloseDate } }", "group-by (aggregate)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}], viewId: \"20202020-0000-4000-8000-000000000001\") { totalCount } }", "group-by (view)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}], offsetForRecords: -2) { totalCount } }", "group-by (offset)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}]) { edges { node { id } } } }", ""),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}], orderByForRecords: [{name: AscNullsFirst}]) { edges { node { id } } } }", "group-by (records-order)"),
        ("{ opportunitiesGroupBy(groupBy: [{nope: true}], first: 2) { totalCount } }", "group-by (validation-order)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true, nope: true}]) { totalCount } }", "group-by (dimension)"),
        ("{ opportunitiesGroupBy(groupBy: [{stage: true}]) { totalCount t: totalCount } }", "group-by (selection)"),
    ];
    for (query, code) in cases {
        if code.is_empty() {
            // no orderByForRecords: served at planning (the cut decides later)
            the_plan(query, json!({}));
            continue;
        }
        let message = refused(query, json!({}));
        assert!(message.starts_with(code), "{query}: {message}");
    }
    // an unknown aggregate is null (rule 2), `sumAmount` of a currency is not in the schema
    let p = the_plan(
        "{ opportunitiesGroupBy(groupBy: [{stage: true}]) { sumNope sumAmount } }",
        json!({}),
    );
    assert_eq!(p.items.len(), 2);
}

fn row(id: &str, stage: Option<&str>, position: Value, micros: Value) -> Data {
    json!({"id": id, "stage": stage, "position": position, "amount": {"amountMicros": micros, "currencyCode": "USD"}})
        .as_object()
        .unwrap()
        .clone()
}

#[test]
fn groups_are_made_in_our_order_and_an_undecided_cut_is_refused() {
    let mut plan = the_plan(FIGURES, json!({"groupBy": {"stage": true}, "limit": 3}));
    let rows = vec![
        row("a", Some("NEW"), json!(1), json!(5)),
        row("b", None, json!(2), json!(null)),
        row("c", Some("CUSTOMER"), json!(3), json!(7)),
        row("d", Some("NEW"), json!(4), json!(10)),
    ];
    let groups = group_rows(&plan, rows.clone()).unwrap();
    let values: Vec<_> = groups.iter().map(|g| g.value.clone()).collect();
    assert_eq!(values, [json!(null), json!("CUSTOMER"), json!("NEW")]);
    assert_eq!(groups[2].rows.len(), 2);
    plan.limit = 2;
    assert!(group_rows(&plan, rows)
        .unwrap_err()
        .0
        .starts_with("group-by (cut)"));
}

#[test]
fn sums_are_exact_or_refused() {
    let of = SumOf {
        field: "amount".into(),
        path: vec!["amount".into(), "amountMicros".into()],
    };
    let rows = |values: Vec<Value>| -> Vec<Data> {
        values
            .into_iter()
            .enumerate()
            .map(|(i, v)| row(&i.to_string(), Some("NEW"), json!(i), v))
            .collect()
    };
    assert_eq!(
        sum(
            &rows(vec![json!(7725000000000i64), json!(1), json!(null)]),
            &of
        )
        .unwrap(),
        json!(7725000000001i64)
    );
    assert_eq!(
        sum(&rows(vec![json!(2.0), json!(-5)]), &of).unwrap(),
        json!(-3)
    );
    assert_eq!(
        sum(&rows(vec![json!(null), json!(null)]), &of).unwrap(),
        Value::Null
    );
    assert_eq!(sum(&rows(vec![]), &of).unwrap(), Value::Null);
    // stage 1b item 10: refused by name as `group-by (aggregate)`: a value that is not a whole number, not a number, not below 2^53
    for bad in [
        json!(1.5),
        json!(9007199254740993u64),
        json!(9007199254740992u64),
        json!(-9007199254740992i64),
        json!("5"),
    ] {
        assert!(
            sum(&rows(vec![bad.clone()]), &of)
                .unwrap_err()
                .0
                .starts_with("group-by (aggregate)"),
            "{bad}"
        );
    }
    // the largest value that is served: 2^53 - 1, alone
    assert_eq!(
        sum(&rows(vec![json!(9007199254740991u64)]), &of).unwrap(),
        json!(9007199254740991u64)
    );
    // the sum of the ABSOLUTE values must be below 2^53, whatever the order they are added in: values that cancel are refused too
    for values in [
        vec![json!(9007199254740991u64), json!(1)],
        vec![json!(1), json!(-1), json!(9007199254740991u64)],
        vec![json!(9007199254740991u64), json!(-9007199254740991i64)],
        vec![json!(5000000000000000i64), json!(-5000000000000000i64)],
    ] {
        assert!(
            sum(&rows(values.clone()), &of)
                .unwrap_err()
                .0
                .starts_with("group-by (aggregate)"),
            "{values:?}"
        );
    }
    // and just below it they are served, in any order
    assert_eq!(
        sum(
            &rows(vec![
                json!(4000000000000000i64),
                json!(-4000000000000000i64),
                json!(1)
            ]),
            &of
        )
        .unwrap(),
        json!(1)
    );
    // the answer is a whole JSON number, as recorded (`7725000000000`)
    assert_eq!(
        serde_json::to_string(&sum(&rows(vec![json!(7725000000000.0)]), &of).unwrap()).unwrap(),
        "7725000000000"
    );
}

fn ids(rows: &[Data]) -> Vec<String> {
    rows.iter()
        .map(|r| r["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn records_are_ranked_and_windowed_by_rule_21() {
    let mut plan = the_plan(
        BOARD,
        json!({"groupBy": {"stage": true}, "orderByForRecords": [{"position": "AscNullsFirst"}]}),
    );
    let rows: Vec<Data> = (0..25)
        .rev()
        .map(|i| row(&format!("r{i:02}"), Some("NEW"), json!(i), json!(1)))
        .collect();
    assert_eq!(
        ids(&window(&plan, rows.clone()).unwrap()),
        (0..10).map(|i| format!("r{i:02}")).collect::<Vec<_>>()
    );
    plan.offset = 20;
    assert_eq!(
        ids(&window(&plan, rows.clone()).unwrap()),
        (20..25).map(|i| format!("r{i:02}")).collect::<Vec<_>>()
    );
    plan.offset = -1;
    assert_eq!(window(&plan, rows.clone()).unwrap().len(), 9);
    plan.offset = 30;
    assert!(window(&plan, rows.clone()).unwrap().is_empty());
    plan.offset = 2147483648;
    assert!(window(&plan, rows.clone()).unwrap().is_empty());

    // nulls first ascending, last descending; the id breaks the client's ties inside the window
    plan.offset = 0;
    let few = vec![
        row("b", Some("NEW"), json!(2), json!(1)),
        row("n", Some("NEW"), json!(null), json!(1)),
        row("a", Some("NEW"), json!(2), json!(1)),
    ];
    assert_eq!(ids(&window(&plan, few.clone()).unwrap()), ["n", "a", "b"]);
    let desc = the_plan(
        BOARD,
        json!({"groupBy": {"stage": true}, "orderByForRecords": [{"position": "DescNullsLast"}]}),
    );
    assert_eq!(ids(&window(&desc, few).unwrap()), ["a", "b", "n"]);

    // a tie of the client's key at an edge of the window: refused (decision 3)
    let mut tied: Vec<Data> = (0..12)
        .map(|i| row(&format!("t{i:02}"), Some("NEW"), json!(i), json!(1)))
        .collect();
    tied[10]["position"] = json!(9);
    assert!(window(&plan, tied.clone())
        .unwrap_err()
        .0
        .starts_with("group-by (cut)"));
    plan.offset = 1;
    tied[0]["position"] = json!(1);
    assert!(window(&plan, tied)
        .unwrap_err()
        .0
        .starts_with("group-by (cut)"));

    // no orderByForRecords: served when the group fits the window, refused when it is cut
    let unordered = the_plan(BOARD, json!({"groupBy": {"stage": true}}));
    assert_eq!(unordered.client_keys, 0);
    assert_eq!(window(&unordered, rows[..10].to_vec()).unwrap().len(), 10);
    assert!(window(&unordered, rows)
        .unwrap_err()
        .0
        .starts_with("group-by (cut)"));
}

#[test]
fn a_cursor_of_an_order_key_the_node_does_not_select_is_refused() {
    // records.probe.fSelect.null: the reference leaves the unselected key out of the cursor (one recording)
    let message = refused(
        "{ opportunitiesGroupBy(groupBy: [{stage: true}], orderByForRecords: [{position: AscNullsFirst}]) { edges { node { id } } pageInfo { endCursor } } }",
        json!({}),
    );
    assert!(message.starts_with("group-by (records-order)"), "{message}");
    // the key selected, or no cursor asked: planned
    the_plan(
        "{ opportunitiesGroupBy(groupBy: [{stage: true}], orderByForRecords: [{position: AscNullsFirst}]) { edges { node { id position } } pageInfo { endCursor } } }",
        json!({}),
    );
    the_plan(
        "{ opportunitiesGroupBy(groupBy: [{stage: true}], orderByForRecords: [{position: AscNullsFirst}]) { edges { node { id } } pageInfo { hasNextPage } } }",
        json!({}),
    );
}

/// Stage 1b item 11: only the join column of an active, ordinary many-to-one relation is a dimension.
#[test]
fn only_the_join_column_of_an_active_ordinary_relation_is_a_dimension() {
    for key in ["formerOwnerId", "favoriteId"] {
        let message = refused(
            BOARD,
            json!({"groupBy": {key: true}, "orderByForRecords": [{"position": "AscNullsFirst"}]}),
        );
        assert!(
            message.starts_with("group-by (relation)"),
            "{key}: {message}"
        );
    }
    let owner = the_plan(
        BOARD,
        json!({"groupBy": {"ownerId": true}, "orderByForRecords": [{"position": "AscNullsFirst"}]}),
    );
    assert_eq!(
        owner.dimension.kind,
        DimensionKind::ForeignKey {
            target: Uuid::from_u128(MEMBER)
        }
    );
}

// ---- stage 2a, item 16: every dimension kind the stored form can give exactly ---------------------------------------------------------

fn data(value: Value) -> Data {
    value.as_object().unwrap().clone()
}

/// The groupBy argument, its row, and the raw value the reference gives (rule 5, decision 7).
fn kinds() -> Vec<(Value, Value, Value)> {
    vec![
        (
            json!({"name": true}),
            json!({"name": "Acme"}),
            json!("Acme"),
        ),
        (json!({"name": true}), json!({"name": ""}), json!("")),
        (json!({"name": true}), json!({"name": null}), json!(null)),
        (
            json!({"probability": true}),
            json!({"probability": 42.5}),
            json!(42.5),
        ),
        (json!({"flag": true}), json!({"flag": false}), json!(false)),
        (
            json!({"score": true}),
            json!({"score": "RATING_2"}),
            json!("RATING_2"),
        ),
        (
            json!({"token": true}),
            json!({"token": "20202020-0687-4c41-b707-ed1bfca972a7"}),
            json!("20202020-0687-4c41-b707-ed1bfca972a7"),
        ),
        (
            json!({"facts": true}),
            json!({"facts": ["a", "b", "c"]}),
            json!(["a", "b", "c"]),
        ),
        (
            json!({"traits": true}),
            json!({"traits": ["CURIOUS", "FRIENDLY"]}),
            json!("{CURIOUS,FRIENDLY}"),
        ),
        (
            json!({"traits": true}),
            json!({"traits": ["ONE", "ONE"]}),
            json!("{ONE,ONE}"),
        ),
        (
            json!({"amount": {"amountMicros": true}}),
            json!({"amount": {"amountMicros": 75000000000i64, "currencyCode": "USD"}}),
            json!("75000000000"),
        ),
        (
            json!({"amount": {"amountMicros": true}}),
            json!({"amount": {"amountMicros": -5.0, "currencyCode": "USD"}}),
            json!("-5"),
        ),
        (
            json!({"amount": {"currencyCode": true}}),
            json!({"amount": {"amountMicros": 5, "currencyCode": "USD"}}),
            json!("USD"),
        ),
        (
            json!({"createdBy": {"source": true}}),
            json!({"createdBy": {"source": "MANUAL", "name": "Tim"}}),
            json!("MANUAL"),
        ),
        (
            json!({"createdBy": {"name": true}}),
            json!({"createdBy": {"source": "MANUAL", "name": ""}}),
            json!(""),
        ),
        (
            json!({"phones": {"primaryPhoneCallingCode": true}}),
            json!({"phones": {"primaryPhoneCallingCode": "+43"}}),
            json!("+43"),
        ),
        (
            json!({"address": {"addressCity": true}}),
            json!({"address": {"addressCity": null}}),
            json!(null),
        ),
    ]
}

#[test]
fn every_dimension_kind_the_stored_form_can_give_exactly_is_planned_and_valued() {
    for (group_by, row, expected) in kinds() {
        let plan = the_plan(FIGURES, json!({"groupBy": group_by.clone(), "limit": 5}));
        let value = dimension_value(&plan.dimension, &data(row.clone()))
            .unwrap_or_else(|e| panic!("{group_by}: {}", e.0));
        assert_eq!(value, expected, "{group_by} of {row}");
    }
}

#[test]
fn what_the_stored_form_cannot_give_exactly_is_refused_by_name() {
    // a plan that is refused: a field the recordings do not settle, or whose raw form the store cannot make
    for group_by in [
        json!({"id": true}),
        json!({"position": true}),
        json!({"address": {"addressLat": true}}),
        json!({"address": {"addressLng": true}}),
        json!({"createdBy": {"context": true}}),
        json!({"phones": {"additionalPhones": true}}),
        json!({"amount": {"amountMicros": true, "currencyCode": true}}),
        json!({"amount": {"nope": true}}),
        json!({"amount": true}),
    ] {
        let message = refused(FIGURES, json!({"groupBy": group_by.clone(), "limit": 5}));
        assert!(message.starts_with("group-by ("), "{group_by}: {message}");
    }
    // a value: a bigint that is no exact integer, a list that is empty, an option that is no bare word
    for (group_by, row) in [
        (
            json!({"amount": {"amountMicros": true}}),
            json!({"amount": {"amountMicros": 1.5}}),
        ),
        (
            json!({"amount": {"amountMicros": true}}),
            json!({"amount": {"amountMicros": 9007199254740992i64}}),
        ),
        (json!({"traits": true}), json!({"traits": ["A B"]})),
        (json!({"traits": true}), json!({"traits": ["NULL"]})),
        (json!({"traits": true}), json!({"traits": []})),
        (json!({"facts": true}), json!({"facts": []})),
    ] {
        let plan = the_plan(FIGURES, json!({"groupBy": group_by.clone(), "limit": 5}));
        let e = dimension_value(&plan.dimension, &data(row.clone())).unwrap_err();
        assert!(
            e.0.starts_with("group-by (value)"),
            "{group_by} of {row}: {}",
            e.0
        );
    }
    // a null list: the store does not tell it from an empty one, so the grouping depends on what it cannot know
    for group_by in [json!({"traits": true}), json!({"facts": true})] {
        let plan = the_plan(FIGURES, json!({"groupBy": group_by.clone(), "limit": 5}));
        let rows = vec![data(json!({"id": "a", "traits": null, "facts": null}))];
        let e = group_rows(&plan, rows).unwrap_err();
        assert!(e.0.starts_with("group-by (value)"), "{group_by}: {}", e.0);
    }
}

// ---- item 17: the order of the groups ----------------------------------------------------------------------------------------------

fn rows_of_names(names: &[Option<&str>]) -> Vec<Data> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| data(json!({"id": i.to_string(), "name": n, "probability": i})))
        .collect()
}

fn values(groups: &[Group]) -> Vec<Value> {
    groups.iter().map(|g| g.value.clone()).collect()
}

#[test]
fn the_groups_are_ordered_as_text_by_the_reference_collation_with_the_null_group_where_the_word_says(
) {
    let rows = rows_of_names(&[
        Some("cherry"),
        None,
        Some("Banana"),
        Some("apple"),
        Some(""),
        Some("Banana"),
    ]);
    for (word, expected) in [
        (
            "AscNullsFirst",
            json!([null, "", "apple", "Banana", "cherry"]),
        ),
        (
            "AscNullsLast",
            json!(["", "apple", "Banana", "cherry", null]),
        ),
        (
            "DescNullsFirst",
            json!([null, "cherry", "Banana", "apple", ""]),
        ),
        (
            "DescNullsLast",
            json!(["cherry", "Banana", "apple", "", null]),
        ),
    ] {
        let plan = the_plan(
            FIGURES,
            json!({"groupBy": {"name": true}, "orderBy": [{"name": word}], "limit": 10}),
        );
        let groups = group_rows(&plan, rows.clone()).unwrap();
        assert_eq!(Value::Array(values(&groups)), expected, "{word}");
    }
}

#[test]
fn a_cut_is_served_only_where_the_order_decides_it() {
    let rows = rows_of_names(&[Some("c"), Some("a"), Some("b"), Some("d")]);
    let plan = the_plan(
        FIGURES,
        json!({"groupBy": {"name": true}, "orderBy": [{"name": "AscNullsFirst"}], "limit": 2}),
    );
    let groups = group_rows(&plan, rows.clone()).unwrap();
    assert_eq!(Value::Array(values(&groups)), json!(["a", "b"]));
    // ordered by the number of rows: a, b, c, d one row each: tied at the cut
    let plan = the_plan(
        FIGURES,
        json!({"groupBy": {"name": true}, "orderBy": [{"aggregate": {"totalCount": "DescNullsLast"}}], "limit": 2}),
    );
    assert!(group_rows(&plan, rows)
        .unwrap_err()
        .0
        .starts_with("group-by (cut)"));
}

#[test]
fn the_orders_that_are_not_recorded_are_refused_by_name() {
    for order_by in [
        json!([{"flag": "AscNullsFirst"}]),
        json!([{"name": "Sideways"}]),
        json!([{"nope": "AscNullsFirst"}]),
        json!([{"aggregate": {"sumNope": "AscNullsFirst"}}]),
        json!([{"aggregate": {"sumProbability": "AscNullsFirst"}}]),
    ] {
        let message = refused(
            FIGURES,
            json!({"groupBy": {"name": true}, "orderBy": order_by.clone(), "limit": 5}),
        );
        assert!(
            message.starts_with("group-by (group-order)"),
            "{order_by}: {message}"
        );
    }
}

// ---- item 18: the other aggregates --------------------------------------------------------------------------------------------------

const ALL: &str = "query A($groupBy: [OpportunityGroupByInput!]!, $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy limit: $limit) { groupByDimensionValues totalCount countUniqueValuesName countEmptyName countNotEmptyName percentageEmptyName percentageNotEmptyName countEmptyAmount minProbability maxProbability avgProbability sumProbability minAmountAmountMicros maxAmountAmountMicros avgAmountAmountMicros minScore avgScore minCloseDate maxCreatedAt } }";

#[test]
fn the_count_and_percentage_family_unique_values_min_max_and_avg_are_planned() {
    let plan = the_plan(ALL, json!({"groupBy": {"stage": true}, "limit": 5}));
    assert_eq!(plan.items.len(), 19);
}

fn metric(name: &str) -> Metric {
    let ws = workspace();
    let object = ws.object_by_id(Uuid::from_u128(OPPORTUNITY)).unwrap();
    metric_of(object, name)
        .unwrap_or_else(|e| panic!("{name}: {}", e.0))
        .unwrap_or_else(|| panic!("{name} is not an aggregate"))
}

fn values_of(key: &str, values: Vec<Value>) -> Vec<Data> {
    values
        .into_iter()
        .map(|v| data(json!({ key: v })))
        .collect()
}

#[test]
fn averages_extremes_counts_and_percentages_are_made_from_the_rows_of_a_group() {
    let numbers = |v: Vec<Value>| values_of("probability", v);
    assert_eq!(
        metric_value(
            &metric("avgProbability"),
            &numbers(vec![json!(1), json!(2)])
        )
        .unwrap(),
        json!(1.5)
    );
    assert_eq!(
        metric_value(
            &metric("avgProbability"),
            &numbers(vec![json!(1), json!(2), json!(3), json!(null)])
        )
        .unwrap(),
        json!(2)
    );
    assert_eq!(
        metric_value(&metric("avgProbability"), &numbers(vec![json!(null)])).unwrap(),
        Value::Null
    );
    assert_eq!(
        metric_value(
            &metric("minProbability"),
            &numbers(vec![json!(4.5), json!(-2.25), json!(null)])
        )
        .unwrap(),
        json!(-2.25)
    );
    assert_eq!(
        metric_value(
            &metric("maxProbability"),
            &numbers(vec![json!(4.5), json!(-2.25)])
        )
        .unwrap(),
        json!(4.5)
    );
    // `avg` is as exact as `sum`: a value with a fraction is refused, and a currency's quotient must be whole
    for rows in [vec![json!(0.5), json!(1)], vec![json!(9007199254740992i64)]] {
        let e = metric_value(&metric("avgProbability"), &numbers(rows)).unwrap_err();
        assert!(e.0.starts_with("group-by (aggregate)"), "{}", e.0);
    }
    let amounts = |v: Vec<i64>| -> Vec<Data> {
        v.into_iter()
            .map(|m| data(json!({"amount": {"amountMicros": m, "currencyCode": "USD"}})))
            .collect()
    };
    assert_eq!(
        metric_value(&metric("avgAmountAmountMicros"), &amounts(vec![1000, 2000])).unwrap(),
        json!(1500)
    );
    assert_eq!(
        metric_value(&metric("avgAmountAmountMicros"), &amounts(vec![1000, 2001])).unwrap(),
        json!(1500.5)
    );
    let e = metric_value(&metric("avgAmountAmountMicros"), &amounts(vec![1, 1, 2])).unwrap_err();
    assert!(e.0.starts_with("group-by (aggregate)"), "{}", e.0);
    assert_eq!(
        metric_value(&metric("minAmountAmountMicros"), &amounts(vec![7, 3, 5])).unwrap(),
        json!(3)
    );
    // a date-time extreme is shown to the millisecond, a RATING's is null
    let dates = values_of(
        "closeDate",
        vec![
            json!("2026-11-20T17:05:34.240123Z"),
            json!("2026-11-18T09:00:00.000000Z"),
            json!(null),
        ],
    );
    assert_eq!(
        metric_value(&metric("minCloseDate"), &dates).unwrap(),
        json!("2026-11-18T09:00:00.000Z")
    );
    assert_eq!(
        metric_value(&metric("maxCloseDate"), &dates).unwrap(),
        json!("2026-11-20T17:05:34.240Z")
    );
    // a RATING is the number of its option (the recordings of every rating field: RATING_4 is 4), null where no row has one
    let scores = values_of(
        "score",
        vec![
            json!("RATING_2"),
            json!("RATING_5"),
            json!(null),
            json!("RATING_2"),
        ],
    );
    assert_eq!(
        metric_value(&metric("minScore"), &scores).unwrap(),
        json!(2)
    );
    assert_eq!(
        metric_value(&metric("maxScore"), &scores).unwrap(),
        json!(5)
    );
    assert_eq!(
        metric_value(&metric("avgScore"), &scores).unwrap(),
        json!(3)
    );
    let pair = values_of("score", vec![json!("RATING_1"), json!("RATING_2")]);
    assert_eq!(
        metric_value(&metric("avgScore"), &pair).unwrap(),
        json!(1.5)
    );
    let none = values_of("score", vec![json!(null)]);
    assert_eq!(
        metric_value(&metric("minScore"), &none).unwrap(),
        Value::Null
    );
    let thirds = values_of(
        "score",
        vec![json!("RATING_1"), json!("RATING_1"), json!("RATING_2")],
    );
    let e = metric_value(&metric("avgScore"), &thirds).unwrap_err();
    assert!(e.0.starts_with("group-by (aggregate)"), "{}", e.0);
    // the count family: a row is empty when its columns are null or an empty text
    let names = values_of("name", vec![json!("a"), json!("a"), json!(""), json!(null)]);
    assert_eq!(
        metric_value(&metric("countEmptyName"), &names).unwrap(),
        json!(2)
    );
    assert_eq!(
        metric_value(&metric("countNotEmptyName"), &names).unwrap(),
        json!(2)
    );
    assert_eq!(
        metric_value(&metric("countUniqueValuesName"), &names).unwrap(),
        json!(1)
    );
    assert_eq!(
        metric_value(&metric("percentageEmptyName"), &names).unwrap(),
        json!(0.5)
    );
    assert_eq!(
        metric_value(
            &metric("percentageNotEmptyName"),
            &values_of("name", vec![json!("a")])
        )
        .unwrap(),
        json!(1)
    );
}
