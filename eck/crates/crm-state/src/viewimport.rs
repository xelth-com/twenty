//! The normaliser's second step: the six view types (as entities of the normal walk) become flat rows.
//!
//! The walk of an answer is the same as for everything else (so two sightings of one view still merge, and still conflict, field
//! by field). At the end of an import the entities of the six types and of `MinimalView` are taken out of the copy and made into
//! the rows of [`crate::viewstate`]:
//!
//! * the GraphQL objects become flat rows (the keys of the row type; `isCustom` and `isOverridden` are not keys but are checked and
//!   then derived), the REST list rows, when given, are the base (a key both have must agree, a disagreement is a
//!   [`Conflict`]; a row only one source has stops the import of views, with the reason);
//! * the physical order of every table is the merge of the orders the answers showed (the nested lists of a view, the
//!   whole-table roots, `MinimalMetadata.views`); two answers that contradict each other are an
//!   [`OrderContradiction`] (counted and reported, never a conflict and never a stop): the order `FindAllViews` shows is taken;
//! * `MinimalMetadata.collectionHashes` becomes the stored tokens, `MinimalMetadata.views` is derived;
//! * the roots that list the rows are dropped (they are derived), and nothing left may still refer to a type that is gone.

use std::collections::{BTreeMap, BTreeSet};

use crm_views::rows::{Kind, Row};
use serde_json::{json, Map, Value};

use crate::norm::{Conflict, EntityKey, OrderContradiction, RootKey, State};
use crate::viewstate::{
    flat_keys, is_row_root, is_row_type, kind_of, list_of, type_of, Held, KINDS,
};
use crate::StateError;

type Doc = Map<String, Value>;

const NOT_KEYS: [&str; 9] = [
    "viewFields",
    "viewFilters",
    "viewFilterGroups",
    "viewSorts",
    "viewGroups",
    "viewFieldGroups",
    "__typename",
    "isCustom",
    "isOverridden",
];

fn err<T>(m: impl Into<String>) -> Result<T, StateError> {
    Err(StateError::Ingest(m.into()))
}

pub(crate) fn extract(
    st: &mut State,
    rest: &BTreeMap<Kind, Vec<Doc>>,
    conflicts: &mut Vec<Conflict>,
) -> Result<(), StateError> {
    // ---- the minimalMetadata root: the tokens, and the order of the views --------------------------------------------------
    let mut minimal_seq: Option<Vec<String>> = None;
    let root_key = RootKey {
        field: "minimalMetadata".into(),
        args: "{}".into(),
    };
    if let Some(Value::Object(top)) = st.roots.get_mut(&root_key) {
        if let Some(h) = top.remove("collectionHashes") {
            let Value::Array(list) = h else {
                return err("minimalMetadata.collectionHashes is not a list");
            };
            let mut tokens = Vec::new();
            for x in list {
                let (Some(Value::String(n)), Some(Value::String(t)), 2) = (
                    x.get("collectionName"),
                    x.get("hash"),
                    x.as_object().map_or(0, Map::len),
                ) else {
                    return err("a collection hash is not {collectionName, hash}");
                };
                if tokens.iter().any(|(c, _): &(String, String)| c == n) {
                    return err(format!(
                        "minimalMetadata.collectionHashes names the collection {n} twice: the import stops"
                    ));
                }
                tokens.push((n.clone(), t.clone()));
            }
            st.hashes = tokens;
        }
        if let Some(v) = top.remove("views") {
            let Value::Array(list) = v else {
                return err("minimalMetadata.views is not a list");
            };
            let mut ids = Vec::new();
            for x in &list {
                match ref_id(x, "MinimalView") {
                    Some(id) => ids.push(id),
                    None => {
                        return err(
                            "minimalMetadata.views holds something that is not a MinimalView",
                        )
                    }
                }
            }
            minimal_seq = Some(ids);
        }
    }

    let navigation = st.take_navigation()?;

    // ---- take the entities out -----------------------------------------------------------------------------------------------
    let mut docs: BTreeMap<Kind, BTreeMap<String, Doc>> = BTreeMap::new();
    let mut minimal: BTreeMap<String, Doc> = BTreeMap::new();
    let taken: Vec<EntityKey> = st
        .entities
        .keys()
        .filter(|k| is_row_type(&k.type_name))
        .cloned()
        .collect();
    for k in taken {
        let Some(doc) = st.entities.remove(&k) else {
            continue;
        };
        match kind_of(&k.type_name) {
            Some(kind) => {
                docs.entry(kind).or_default().insert(k.id, doc);
            }
            None => {
                minimal.insert(k.id, doc);
            }
        }
    }
    let have_rest = !rest.is_empty();
    if docs.is_empty() && minimal.is_empty() && !have_rest && minimal_seq.is_none() {
        drop_row_roots(st);
        st.put_navigation(navigation)?;
        return dangling(st);
    }
    let views = docs.remove(&Kind::View).unwrap_or_default();
    if views.is_empty()
        && (docs.values().any(|d| !d.is_empty()) || have_rest || !minimal.is_empty())
    {
        return err("view rows were met without any view (a View was never selected with its id)");
    }

    // ---- the nested lists of every view ----------------------------------------------------------------------------------------
    let mut nested: BTreeMap<Kind, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    let mut group_order: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (vid, doc) in &views {
        for kind in KINDS.into_iter().skip(1).chain([Kind::ViewFieldGroup]) {
            let name = list_of(kind);
            let list = match doc.get(name) {
                Some(Value::Array(a)) => a,
                Some(_) => return err(format!("view {vid}: {name} differs by where it was seen")),
                None => {
                    return err(format!(
                    "view {vid}: {name} was never selected, so the view's rows are not all known"
                ))
                }
            };
            let mut ids = Vec::with_capacity(list.len());
            for x in list {
                match ref_id(x, type_of(kind)) {
                    Some(id) => ids.push(id),
                    None => {
                        return err(format!(
                            "view {vid}: {name} holds something that is not a {}",
                            type_of(kind)
                        ))
                    }
                }
            }
            if kind == Kind::ViewFieldGroup {
                for g in &ids {
                    if !st.entities.contains_key(&EntityKey {
                        type_name: "ViewFieldGroup".into(),
                        id: g.clone(),
                    }) {
                        return err(format!(
                            "view {vid}: the view field group {g} was never selected with its id"
                        ));
                    }
                }
                group_order.insert(vid.clone(), ids);
            } else {
                nested.entry(kind).or_default().insert(vid.clone(), ids);
            }
        }
    }

    // ---- flat maps: the GraphQL objects, the REST rows as the base -------------------------------------------------------------
    let mut flat: BTreeMap<Kind, BTreeMap<String, Doc>> = BTreeMap::new();
    let mut all: BTreeMap<Kind, BTreeMap<String, Doc>> = docs;
    all.insert(Kind::View, views);
    let mut custom_pairs: Vec<(String, bool, String)> = Vec::new();
    for kind in KINDS {
        let mut keys = flat_keys(kind);
        if kind == Kind::View {
            // optional columns of a view (`skip_serializing_if` keeps them out of the keys of the skeleton row): the override of an INDEX
            // view (the rename of "All Rockets", WP-064 stage 2b-3). REST has them; leaving them out lost the override at every import.
            keys.extend(["overrides".to_string(), "universalOverrides".to_string()]);
        }
        let mut by_id: BTreeMap<String, Doc> = BTreeMap::new();
        for (id, doc) in all.remove(&kind).unwrap_or_default() {
            let mut m = Doc::new();
            let mut is_custom = None;
            let mut is_overridden = None;
            for (k, v) in &doc {
                if v.as_object().is_some_and(|o| o.contains_key("$variants")) {
                    return err(format!(
                        "{} {id}: {k} differs by where it was seen",
                        type_of(kind)
                    ));
                }
                match k.as_str() {
                    "isCustom" => is_custom = v.as_bool(),
                    "isOverridden" => is_overridden = v.as_bool(),
                    n if NOT_KEYS.contains(&n) => {}
                    n if keys.iter().any(|x| x == n) => {
                        m.insert(k.clone(), v.clone());
                    }
                    n => {
                        return err(format!(
                            "{} {id}: {n} is not a key of the flat row",
                            type_of(kind)
                        ))
                    }
                }
            }
            if let (Some(c), Some(Value::String(app))) = (is_custom, m.get("applicationId")) {
                custom_pairs.push((id.clone(), c, app.clone()));
            }
            if kind == Kind::ViewField {
                match (is_overridden, m.get("overrides").map(|o| !o.is_null())) {
                    (Some(false), None) => {
                        m.insert("overrides".into(), Value::Null);
                    }
                    (Some(true), None) => {
                        return err(format!(
                            "viewField {id}: isOverridden is true and the overrides are not known"
                        ))
                    }
                    (Some(a), Some(b)) if a != b => {
                        return err(format!(
                            "viewField {id}: isOverridden is {a} and the overrides say {b}"
                        ))
                    }
                    _ => {}
                }
            }
            by_id.insert(id, m);
        }
        if let Some(rest_rows) = rest.get(&kind) {
            let mine: BTreeSet<&String> = by_id.keys().collect();
            let theirs: BTreeMap<String, &Doc> = rest_rows
                .iter()
                .filter_map(|r| {
                    r.get("id")
                        .and_then(Value::as_str)
                        .map(|i| (i.to_string(), r))
                })
                .collect();
            let only_rest: Vec<&String> = theirs.keys().filter(|i| !mine.contains(i)).collect();
            let only_graphql: Vec<&&String> =
                mine.iter().filter(|i| !theirs.contains_key(**i)).collect();
            if !only_rest.is_empty() || !only_graphql.is_empty() {
                return err(format!(
                    "{}: {} row(s) only the REST list has (first: {}), {} only GraphQL has (first: {}): the import of views stops",
                    type_of(kind),
                    only_rest.len(),
                    only_rest.first().map(|s| s.as_str()).unwrap_or("-"),
                    only_graphql.len(),
                    only_graphql.first().map(|s| s.as_str()).unwrap_or("-"),
                ));
            }
            for (id, base) in theirs {
                let mut merged = Doc::new();
                for (k, v) in base {
                    if keys.contains(k) {
                        merged.insert(k.clone(), v.clone());
                    }
                }
                if let Some(gql) = by_id.get(&id) {
                    for (k, v) in gql {
                        match merged.get(k) {
                            None => {
                                merged.insert(k.clone(), v.clone());
                            }
                            Some(r) if same(r, v) => {}
                            Some(r) => conflicts.push(Conflict {
                                type_name: type_of(kind).into(),
                                id: id.clone(),
                                field: k.clone(),
                                first_path: "REST".into(),
                                second_path: "GraphQL".into(),
                                first: r.clone(),
                                second: v.clone(),
                            }),
                        }
                    }
                }
                by_id.insert(id, merged);
            }
        }
        flat.insert(kind, by_id);
    }

    // ---- which application is the workspace's own ------------------------------------------------------------------------------
    let custom: BTreeSet<&String> = custom_pairs
        .iter()
        .filter(|(_, c, _)| *c)
        .map(|(_, _, a)| a)
        .collect();
    if custom.len() > 1 {
        return err("views that are custom come from more than one application");
    }
    let custom_application_id = custom.iter().next().map(|s| (*s).clone());
    if let Some(c) = &custom_application_id {
        if let Some((id, ..)) = custom_pairs.iter().find(|(_, is, app)| !*is && app == c) {
            return err(format!(
                "view {id} is not custom and comes from the custom application"
            ));
        }
    }

    // ---- the rows --------------------------------------------------------------------------------------------------------------
    let mut rows: BTreeMap<Kind, BTreeMap<String, (Row, BTreeSet<String>)>> = BTreeMap::new();
    // one workspace (WP-064 stage 3, part I): every view row that names its workspace names the same one
    let mut workspace: Option<(String, String)> = None;
    for kind in KINDS {
        let keys = flat_keys(kind);
        let mut out = BTreeMap::new();
        for (id, m) in flat.remove(&kind).unwrap_or_default() {
            if let Some(Value::String(w)) = m.get("workspaceId") {
                match &workspace {
                    None => workspace = Some((w.clone(), format!("{} {id}", type_of(kind)))),
                    Some((first, by)) if first != w => {
                        return err(format!(
                            "{} {id} is of the workspace {w}, {by} of the workspace {first}: view rows of another workspace stop the import of views",
                            type_of(kind)
                        ))
                    }
                    Some(_) => {}
                }
            }
            let absent: BTreeSet<String> = keys
                .iter()
                .filter(|k| !m.contains_key(*k))
                .cloned()
                .collect();
            let row = Row::from_value(kind, Value::Object(m)).map_err(|e| {
                StateError::Ingest(format!(
                    "{} {id} is not a row of its kind: {e}",
                    type_of(kind)
                ))
            })?;
            if row.id() != id {
                return err(format!("{} {id}: the row has another id", type_of(kind)));
            }
            out.insert(id, (row, absent));
        }
        rows.insert(kind, out);
    }

    // ---- the lists of the views and the children agree ----------------------------------------------------------------------------
    for kind in KINDS.into_iter().skip(1) {
        let by_view = nested.get(&kind).cloned().unwrap_or_default();
        let mut listed: BTreeSet<&String> = BTreeSet::new();
        for (vid, ids) in &by_view {
            for id in ids {
                let Some((row, _)) = rows[&kind].get(id) else {
                    return err(format!(
                        "view {vid}: {} {id} is listed and never selected with its fields",
                        type_of(kind)
                    ));
                };
                if crate::viewstate::view_id_of(row) != Some(vid.as_str()) {
                    return err(format!(
                        "view {vid}: {} {id} is listed and says it belongs to another view",
                        type_of(kind)
                    ));
                }
                if !listed.insert(id) {
                    return err(format!("{} {id} is listed twice", type_of(kind)));
                }
            }
        }
        for (id, (row, _)) in &rows[&kind] {
            if !listed.contains(id) {
                return err(format!(
                    "{} {id} (view {}) is in no view's list: the answers do not show all of that view's {}",
                    type_of(kind),
                    crate::viewstate::view_id_of(row).unwrap_or("?"),
                    list_of(kind)
                ));
            }
        }
    }

    // ---- MinimalView against the rows ------------------------------------------------------------------------------------------------
    if !minimal.is_empty() {
        if minimal.keys().collect::<BTreeSet<_>>()
            != rows[&Kind::View].keys().collect::<BTreeSet<_>>()
        {
            return err(
                "MinimalMetadata.views and the views of the rows are not the same set of views",
            );
        }
        for (id, doc) in &minimal {
            let Some((Row::View(v), _)) = rows[&Kind::View].get(id) else {
                continue;
            };
            for (k, mine) in [
                ("type", Some(Value::String(v.view_type.clone()))),
                (
                    "key",
                    Some(v.key.clone().map_or(Value::Null, Value::String)),
                ),
                (
                    "objectMetadataId",
                    Some(Value::String(v.object_metadata_id.clone())),
                ),
                ("universalIdentifier", Some(json!(v.universal_identifier))),
                ("name", Some(json!(v.name))),
                ("icon", Some(json!(v.icon))),
                ("position", Some(json!(v.position))),
                ("isPrivate", Some(json!(v.is_private))),
                ("isActive", Some(json!(v.is_active))),
            ] {
                if let (Some(a), Some(b)) = (doc.get(k), mine) {
                    if !same(a, &b) {
                        conflicts.push(Conflict {
                            type_name: "MinimalView".into(),
                            id: id.clone(),
                            field: k.into(),
                            first_path: "minimalMetadata".into(),
                            second_path: "View row".into(),
                            first: a.clone(),
                            second: b,
                        });
                    }
                }
            }
        }
    }

    // ---- the physical order ------------------------------------------------------------------------------------------------------------
    let root_ids = |field: &str| -> Option<Vec<String>> {
        match st.roots.get(&RootKey {
            field: field.into(),
            args: "{}".into(),
        }) {
            Some(Value::Array(a)) => a.iter().map(ref_id_any).collect(),
            _ => None,
        }
    };
    let mut ord_of: BTreeMap<(Kind, String), u64> = BTreeMap::new();
    let mut next = 0u64;
    let mut view_order: Vec<String> = Vec::new();
    for kind in KINDS {
        let ids: Vec<&String> = rows[&kind].keys().collect();
        // every answer's order of this table, named by where it was seen; the order of `FindAllViews` (`getViews`, the nested
        // lists of its views) comes first and is the one taken when the answers contradict each other
        let mut seqs: Vec<(String, Vec<String>)> = Vec::new();
        let mut initial: Vec<String> = Vec::new();
        if kind == Kind::View {
            if let Some(s) = root_ids("getViews") {
                seqs.push(("getViews".into(), s.clone()));
                initial.extend(s);
            }
            if let Some(s) = &minimal_seq {
                seqs.push(("MinimalMetadata.views".into(), s.clone()));
                initial.extend(s.iter().cloned());
            }
        } else {
            for vid in &view_order {
                if let Some(l) = nested.get(&kind).and_then(|m| m.get(vid)) {
                    seqs.push((format!("the {} of view {vid}", list_of(kind)), l.clone()));
                    initial.extend(l.iter().cloned());
                }
            }
            let global = match kind {
                Kind::ViewFilter => root_ids("getViewFilters").map(|s| ("getViewFilters", s)),
                Kind::ViewFilterGroup => {
                    root_ids("getViewFilterGroups").map(|s| ("getViewFilterGroups", s))
                }
                Kind::ViewSort => root_ids("getViewSorts").map(|s| ("getViewSorts", s)),
                Kind::ViewGroup => root_ids("getViewGroups").map(|s| ("getViewGroups", s)),
                _ => None,
            };
            if let Some((name, g)) = global {
                seqs.push((name.into(), g));
            }
        }
        initial.extend(ids.iter().map(|s| (*s).clone()));
        let mut seen = BTreeSet::new();
        initial.retain(|i| rows[&kind].contains_key(i) && seen.insert(i.clone()));
        let plain: Vec<Vec<String>> = seqs.iter().map(|(_, s)| s.clone()).collect();
        // Not a conflict, not a stop (the supervisor's decision after stage 2b-3b): the order of a view's children, and of the
        // views, is not contract. The order `FindAllViews` shows is taken, and each answer that disagrees with it is counted.
        let order = merge_order(&initial, &plain).unwrap_or_else(|| initial.clone());
        let place: BTreeMap<&String, usize> =
            order.iter().enumerate().map(|(i, s)| (s, i)).collect();
        for (source, seq) in &seqs {
            let known: Vec<usize> = seq.iter().filter_map(|s| place.get(s).copied()).collect();
            let inversions = known.windows(2).filter(|w| w[0] > w[1]).count();
            if inversions > 0 {
                st.order_contradictions.push(OrderContradiction {
                    type_name: type_of(kind).into(),
                    source: source.clone(),
                    rows: known.len(),
                    inversions,
                });
            }
        }
        if kind == Kind::View {
            view_order = order.clone();
        }
        for id in order {
            ord_of.insert((kind, id), next);
            next += 1;
        }
    }

    // ---- into the state --------------------------------------------------------------------------------------------------------------------
    st.views.rows.clear();
    for (kind, by_id) in rows {
        for (id, (row, absent)) in by_id {
            let ord = ord_of.get(&(kind, id.clone())).copied().unwrap_or(next);
            st.views.rows.insert((kind, id), Held { ord, row, absent });
        }
    }
    st.views.next_ord = next;
    st.views.field_group_order = group_order;
    st.views.custom_application_id = custom_application_id;
    // the groups' own `viewFields` are derived from the rows
    for (k, doc) in st.entities.iter_mut() {
        if k.type_name == "ViewFieldGroup" {
            doc.remove("viewFields");
        }
    }
    drop_row_roots(st);
    st.put_navigation(navigation)?;
    dangling(st)?;
    st.check_links()
}

fn drop_row_roots(st: &mut State) {
    st.roots.retain(|k, _| !is_row_root(&k.field));
}

/// Nothing left in the copy may refer to a type the copy no longer keeps.
fn dangling(st: &State) -> Result<(), StateError> {
    fn walk(v: &Value, at: &str) -> Result<(), StateError> {
        match v {
            Value::Object(m) => {
                if let Some(Value::String(t)) = m.get("$ref") {
                    if is_row_type(t) {
                        return err(format!(
                            "{at} still refers to a {t}, which is read from rows now"
                        ));
                    }
                }
                m.values().try_for_each(|x| walk(x, at))
            }
            Value::Array(a) => a.iter().try_for_each(|x| walk(x, at)),
            _ => Ok(()),
        }
    }
    for (k, doc) in &st.entities {
        for v in doc.values() {
            walk(v, &format!("{}:{}", k.type_name, k.id))?;
        }
    }
    for (k, v) in &st.roots {
        walk(v, &format!("root {}({})", k.field, k.args))?;
    }
    Ok(())
}

fn ref_id(v: &Value, type_name: &str) -> Option<String> {
    let m = v.as_object()?;
    (m.get("$ref")?.as_str()? == type_name).then(|| m.get("id")?.as_str().map(str::to_string))?
}

fn ref_id_any(v: &Value) -> Option<String> {
    v.as_object()?.get("id")?.as_str().map(str::to_string)
}

/// Two JSON values that agree: equal, numbers by value.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// A total order of `initial` that keeps every sequence in `seqs` in its order (the places of the first sighting break ties),
/// or `None` when two sequences contradict each other.
fn merge_order(initial: &[String], seqs: &[Vec<String>]) -> Option<Vec<String>> {
    let rank: BTreeMap<&String, usize> = initial.iter().enumerate().map(|(i, s)| (s, i)).collect();
    let mut indegree: BTreeMap<&String, usize> = initial.iter().map(|s| (s, 0)).collect();
    let mut edges: BTreeMap<&String, BTreeSet<&String>> = BTreeMap::new();
    for seq in seqs {
        let known: Vec<&String> = seq.iter().filter(|s| rank.contains_key(s)).collect();
        for w in known.windows(2) {
            if w[0] != w[1] && edges.entry(w[0]).or_default().insert(w[1]) {
                *indegree.entry(w[1]).or_insert(0) += 1;
            }
        }
    }
    let mut ready: BTreeSet<(usize, &String)> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(s, _)| (rank[*s], *s))
        .collect();
    let mut out = Vec::with_capacity(initial.len());
    while let Some((_, id)) = ready.pop_first() {
        out.push(id.clone());
        for n in edges.get(id).into_iter().flatten() {
            if let Some(d) = indegree.get_mut(n) {
                *d -= 1;
                if *d == 0 {
                    ready.insert((rank[*n], *n));
                }
            }
        }
    }
    (out.len() == initial.len()).then_some(out)
}
