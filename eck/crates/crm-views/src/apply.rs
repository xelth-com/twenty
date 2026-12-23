//! The seventeen mutations. Each clause names the doc-14 rule or recording it comes from; where the recordings stop the rule stops
//! (`unsupported`, with a code of [`crate::rules::REASONS`]).

use serde_json::{json, Map, Value};

use crate::coerce;
use crate::rows::{patched, Kind, Row, Stored, ViewFieldRow, ViewGroupRow, ViewRow};
use crate::rules::{unsupported, Entry, Res, Rules, Stop};
use crate::{Caller, CallerKind, Context, Effects, Event, Meta, Mutation, Source};

type M = Map<String, Value>;

struct Ev {
    event_type: &'static str,
    kind: Kind,
    record_id: String,
    before: Option<Value>,
    after: Option<Value>,
    updated_fields: Option<Vec<String>>,
    diff: Option<Value>,
}

struct Run<'a> {
    rules: &'a Rules,
    caller: &'a Caller,
    cx: &'a Context,
    meta: &'a Meta,
    src: &'a mut dyn Source,
    op: &'a str,
    /// The stored rows as the write has made them so far.
    cur: Stored,
    puts: Vec<Row>,
    removes: Vec<(Kind, String)>,
    frames: Vec<Vec<Ev>>,
}

pub(crate) fn run(
    rules: &Rules,
    caller: &Caller,
    cx: &Context,
    meta: &Meta,
    stored: &Stored,
    m: Mutation<'_>,
    src: &mut dyn Source,
) -> Res<Effects> {
    // the rows are of another release than the data file's recordings, so no clause of it settles a write to them (stage 6)
    let recorded_on = rules.string("reference").unwrap_or_default();
    if recorded_on != format!("Twenty {}", crate::rows::ROWS_RELEASE) {
        return unsupported(
            "release-not-recorded",
            format!(
                "{}: the view rows are those of {} and the rule's recordings are of \"{recorded_on}\"",
                m.name,
                crate::rows::ROWS_RELEASE
            ),
        );
    }
    let args = coerce::arguments(rules, m.name, m.variables)?;
    let mut r = Run {
        rules,
        caller,
        cx,
        meta,
        src,
        op: m.name,
        cur: stored.clone(),
        puts: Vec::new(),
        removes: Vec::new(),
        frames: Vec::new(),
    };
    match m.name {
        "createView" => r.create_view(&args),
        "updateView" => r.update_view(&args),
        "destroyView" => r.destroy_view(&args),
        "createManyViewFields" => r.create_view_fields(&args),
        "updateViewField" => r.update_view_field(&args),
        "createViewSort" => r.create_view_sort(&args),
        "updateViewSort" => r.update_view_sort(&args),
        "destroyViewSort" => r.destroy_view_sort(&args),
        "createViewFilterGroup" => r.create_filter_group(&args),
        "updateViewFilterGroup" => r.update_filter_group(&args),
        "destroyViewFilterGroup" => r.destroy_filter_group(&args),
        "createViewFilter" => r.create_view_filter(&args),
        "updateViewFilter" => r.update_view_filter(&args),
        "destroyViewFilter" => r.destroy_view_filter(&args),
        "createManyViewGroups" => r.create_view_groups(&args),
        "updateManyViewGroups" => r.update_view_groups(&args),
        "destroyViewField" => r.destroy_view_field(&args),
        other => {
            let why = rules
                .string(&format!("unsupported_mutations.{other}"))
                .unwrap_or_else(|| "not served".into());
            unsupported("mutation-not-served", format!("{other}: {why}"))
        }
    }
}

// ---- small helpers on JSON ----------------------------------------------------------------------------------------------------------
fn obj<'v>(v: &'v Value, k: &str) -> Res<&'v M> {
    match v.get(k) {
        Some(Value::Object(m)) => Ok(m),
        _ => unsupported("row-shape", format!("{k} is not an object")),
    }
}

fn text(m: &M, k: &str) -> Option<String> {
    m.get(k).and_then(Value::as_str).map(str::to_string)
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn kind_of_value(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
        Value::String(_) => "string",
        Value::Number(_) => "number",
        Value::Bool(_) => "boolean",
    }
}

fn changed(before: &Value, after: &Value) -> (Vec<String>, Value) {
    let mut fields = Vec::new();
    let mut diff = Map::new();
    if let (Value::Object(b), Value::Object(a)) = (before, after) {
        for (k, av) in a {
            if k == "updatedAt" {
                continue;
            }
            let bv = b.get(k).unwrap_or(&Value::Null);
            if !same(bv, av) {
                fields.push(k.clone());
                diff.insert(k.clone(), json!({"before": bv, "after": av}));
            }
        }
    }
    (fields, Value::Object(diff))
}

/// JSON equality that does not tell 3 from 3.0.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

/// What is wrong with a field of the related record that a column, a sort or a filter names.
#[derive(Clone, Copy, PartialEq)]
enum TargetError {
    NotManyToOne,
    OtherObject,
}

const LABEL_MAX_UTF16: usize = 63;

/// JavaScript's `\s`: Rust's white space without U+0085 and with U+FEFF.
fn is_js_whitespace(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

fn normalized_label(label: &str) -> Option<String> {
    let words: Vec<&str> = label
        .split(is_js_whitespace)
        .filter(|word| !word.is_empty())
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// The label of an input as the reference stores it: spaces collapsed, an empty one is null.
fn normalize_label(input: &mut M) {
    if let Some(Value::String(s)) = input.get("label") {
        let label = normalized_label(s).map_or(Value::Null, Value::String);
        input.insert("label".into(), label);
    }
}

impl Run<'_> {
    // ---- who -----------------------------------------------------------------------------------------------------------------------
    fn has_flag(&self) -> bool {
        self.rules
            .string("who.flag")
            .is_some_and(|f| self.caller.flags.contains(&f))
    }

    fn served_type(&self, t: &str) -> bool {
        self.rules.has_in_list("view_types_served", t)
    }

    /// Whether the caller may write to the view: the clauses of rule 15 within decisions 1-3.
    fn guard_write(&self, view: &ViewRow) -> Res<()> {
        // one workspace (WP-064 stage 3, part I): a view that says it belongs to another workspace than the caller's is never written
        if view
            .workspace_id
            .as_deref()
            .is_some_and(|w| w != self.cx.workspace_id)
        {
            return unsupported(
                "other-workspace",
                "the view belongs to another workspace than the caller's",
            );
        }
        if !self.served_type(&view.view_type) {
            return unsupported("view-type", format!("a view of type {}", view.view_type));
        }
        if view.is_private {
            return unsupported("unlisted", "a write to a private view");
        }
        // fail closed: an object the rule was told nothing about is not one the caller may be shown to read
        match self.meta.objects.get(&view.object_metadata_id) {
            None => {
                return unsupported(
                    "object-not-readable",
                    "the rule was told nothing about the object of the view",
                )
            }
            Some(o) if !o.readable => {
                return unsupported(
                    "object-not-readable",
                    "the object of the view is not readable by the caller",
                )
            }
            Some(_) => {}
        }
        // the engine-owned default views (key INDEX) were never written by the observation: only a mutation the corpus shows
        // answered on one may be, and never a destroy (WP-064 stage 1 review)
        if view.key.is_some() && self.op != "createView" {
            let allowed = self.op != "destroyView"
                && self
                    .rules
                    .has_in_list("index_views.observed_mutations", self.op);
            if !allowed {
                return unsupported(
                    "index-view-not-observed",
                    format!("{} on a view with key {:?}", self.op, view.key),
                );
            }
        }
        if !self.has_flag() {
            return self.rules.refuse("forbidden.modify-view", &[]);
        }
        Ok(())
    }

    /// A row under someone else's private view is "not found" for every caller, whatever it may do (v2.74.0, W.*.*-unlisted.*).
    fn guard_private(
        &mut self,
        view: &ViewRow,
        name: &str,
        verb: &'static str,
        row_uid: Option<String>,
    ) -> Res<()> {
        let own = view.created_by_user_workspace_id.is_some()
            && view.created_by_user_workspace_id == self.caller.user_workspace_id;
        if !view.is_private || own || !self.rules.has_in_list("private_not_found_seen", self.op) {
            return Ok(());
        }
        let uid = row_uid.unwrap_or_else(|| self.src.id());
        let mut entry = Entry::new(name, verb)
            .identify("universalIdentifier", Some(&uid))
            .error_with(
                "private.not-found",
                vec![("name", name.to_owned()), ("uid", uid.clone())],
            );
        entry.private = true;
        let operation = self.op[..1].to_uppercase() + &self.op[1..];
        self.rules.validation(&operation, &[entry])
    }

    /// A lookup that failed: the recorded refusal where the probes covered this mutation and argument, `unsupported` otherwise.
    fn relation_missing<T>(&self, arg: &str) -> Res<T> {
        let key = format!("{}/{}", self.op, arg);
        let entity = self.rules.string(&format!("relation_entity.{arg}"));
        match entity {
            Some(entity) if self.rules.has_in_list("relation_lookups_seen", &key) => self
                .rules
                .refuse("not-found.relation", &[("arg", arg), ("entity", &entity)]),
            _ => unsupported("lookup-not-recorded", key),
        }
    }

    /// The view a child is written to: it must exist; a caller without the flag cannot tell (doc 14 open 4).
    fn view_of(&self, view_id: &str, arg: &str) -> Res<ViewRow> {
        match self.cur.view(view_id) {
            Some(v) => Ok(v.clone()),
            None if !self.has_flag() => unsupported(
                "guest-and-no-view",
                "a caller without the flag names a view that is not there",
            ),
            None => self.relation_missing(arg),
        }
    }

    /// A key of the input whose value no accepted recording carries (a new key of the release) is not written.
    fn check_seen_keys(&self, kind: Kind, input: &M) -> Res<()> {
        let list = format!("unseen_keys.{}", kind.name());
        for (k, v) in input {
            if !v.is_null() && self.rules.has_in_list(&list, k) {
                return unsupported("not-observed", format!("{}: {k}", self.op));
            }
        }
        Ok(())
    }

    // ---- making and keeping rows --------------------------------------------------------------------------------------------------
    fn token_value(&mut self, tok: &str, key: &str, input: &M) -> Value {
        match tok {
            "$id" if key == "id" => input
                .get("id")
                .cloned()
                .filter(|v| !v.is_null())
                .unwrap_or_else(|| json!(self.src.id())),
            "$id" => json!(self.src.id()),
            "$caller" => self
                .caller
                .user_workspace_id
                .clone()
                .map_or(Value::Null, Value::String),
            "$application" => json!(self.cx.application_id),
            "$workspace" => json!(self.cx.workspace_id),
            "$now" => json!(self.src.now()),
            other => json!(other),
        }
    }

    /// A new row of the kind: the fill-ins (GraphQL, then flat), then what the input says, then the times.
    fn make_row(&mut self, kind: Kind, input: &M, now: &str, skip: &[&str]) -> Res<Row> {
        let mut row = M::new();
        let name = kind.name();
        // keys whose value is the row's own id (`$row-id`): a filter group's `universalIdentifier` (3 of 3 recorded events)
        let mut row_id_keys: Vec<String> = Vec::new();
        for section in [format!("fillins.{name}"), format!("flat.fillins.{name}")] {
            let Some(Value::Object(fill)) = self.rules.get(&section).cloned() else {
                continue;
            };
            for (k, v) in fill {
                if skip.contains(&k.as_str()) {
                    continue;
                }
                if v.as_str() == Some("$row-id") {
                    row_id_keys.push(k);
                    continue;
                }
                let v = match v.as_str() {
                    Some(t) if t.starts_with('$') && t != "$operand-default" => {
                        self.token_value(t, &k, input)
                    }
                    _ => v,
                };
                if v.as_str() == Some("$operand-default") {
                    continue;
                }
                row.insert(k, v);
            }
        }
        for (k, v) in input {
            row.insert(k.clone(), v.clone());
        }
        if !row.contains_key("id") {
            row.insert("id".into(), json!(self.src.id()));
        }
        for k in row_id_keys {
            if !row.contains_key(&k) {
                let id = row.get("id").cloned().unwrap_or(Value::Null);
                row.insert(k, id);
            }
        }
        row.insert("createdAt".into(), json!(now));
        row.insert("updatedAt".into(), json!(now));
        match Row::from_value(kind, Value::Object(row)) {
            Ok(r) => Ok(r),
            Err(e) => unsupported("row-shape", e.to_string()),
        }
    }

    fn put(&mut self, row: Row) {
        match &row {
            Row::View(r) => replace(&mut self.cur.views, r.clone(), |x| &x.id),
            Row::ViewField(r) => replace(&mut self.cur.view_fields, r.clone(), |x| &x.id),
            Row::ViewFilter(r) => replace(&mut self.cur.view_filters, r.clone(), |x| &x.id),
            Row::ViewFilterGroup(r) => {
                replace(&mut self.cur.view_filter_groups, r.clone(), |x| &x.id)
            }
            Row::ViewSort(r) => replace(&mut self.cur.view_sorts, r.clone(), |x| &x.id),
            Row::ViewGroup(r) => replace(&mut self.cur.view_groups, r.clone(), |x| &x.id),
        }
        self.puts
            .retain(|p| !(p.kind() == row.kind() && p.id() == row.id()));
        self.puts.push(row);
    }

    fn remove(&mut self, kind: Kind, id: &str) {
        match kind {
            Kind::View => self.cur.views.retain(|x| x.id != id),
            Kind::ViewField => self.cur.view_fields.retain(|x| x.id != id),
            Kind::ViewFilter => self.cur.view_filters.retain(|x| x.id != id),
            Kind::ViewFilterGroup => self.cur.view_filter_groups.retain(|x| x.id != id),
            Kind::ViewSort => self.cur.view_sorts.retain(|x| x.id != id),
            Kind::ViewGroup => self.cur.view_groups.retain(|x| x.id != id),
            Kind::ViewFieldGroup => self.cur.view_field_groups.retain(|x| x.id != id),
        }
        self.removes.push((kind, id.to_string()));
    }

    fn event(&mut self, frame: usize, e: Ev) {
        while self.frames.len() <= frame {
            self.frames.push(Vec::new());
        }
        self.frames[frame].push(e);
    }

    /// The flat row of an event with its keys in the order the reference sends them (`flat.event_key_order`, derived from the recorded
    /// frames): the order is the entity's, not the order of the row's own struct. A key the table does not know goes last.
    fn flat_for_event(&self, row: &Row) -> Value {
        let v = row.to_value();
        let Value::Object(mut m) = v else { return v };
        if let Some(Value::Object(only)) = self
            .rules
            .get(&format!("flat.event_only.{}", row.kind().name()))
        {
            for (k, x) in only {
                m.entry(k.clone()).or_insert_with(|| x.clone());
            }
        }
        let Some(order) = self
            .rules
            .get(&format!("flat.event_key_order.{}", row.kind().name()))
            .and_then(Value::as_array)
        else {
            return Value::Object(m);
        };
        let mut out = Map::new();
        for k in order.iter().filter_map(Value::as_str) {
            if let Some(x) = m.get(k) {
                out.insert(k.to_string(), x.clone());
            }
        }
        for (k, x) in &m {
            if !out.contains_key(k) {
                out.insert(k.clone(), x.clone());
            }
        }
        Value::Object(out)
    }

    fn created(&self, row: &Row) -> Ev {
        Ev {
            event_type: "CREATED",
            kind: row.kind(),
            record_id: row.id().to_string(),
            before: None,
            after: Some(self.flat_for_event(row)),
            updated_fields: None,
            diff: None,
        }
    }

    fn deleted(&self, row: &Row) -> Ev {
        Ev {
            event_type: "DELETED",
            kind: row.kind(),
            record_id: row.id().to_string(),
            before: Some(self.flat_for_event(row)),
            after: None,
            updated_fields: None,
            diff: None,
        }
    }

    fn updated(&self, before: &Row, after: &Row) -> Ev {
        let (b, a) = (self.flat_for_event(before), self.flat_for_event(after));
        let (fields, diff) = changed(&b, &a);
        Ev {
            event_type: "UPDATED",
            kind: after.kind(),
            record_id: after.id().to_string(),
            before: Some(b),
            after: Some(a),
            updated_fields: Some(fields),
            diff: Some(diff),
        }
    }

    /// The effects of the write: the hash table row `key` says which collections move; each gets a token, and the events carry it.
    fn finish(&mut self, key: &str, mut answer: Value) -> Res<Effects> {
        jsonb_filter_values(&mut answer);
        let Some(list) = self
            .rules
            .get(&format!("hash_moves.{key}.moves"))
            .and_then(Value::as_array)
            .cloned()
        else {
            return unsupported(
                "not-observed",
                format!("the hashes that move on {key} were not observed"),
            );
        };
        let mut moves: Vec<(String, String)> = Vec::new();
        if !self.puts.is_empty() || !self.removes.is_empty() {
            for c in list.iter().filter_map(Value::as_str) {
                moves.push((c.to_string(), self.src.token()));
            }
        }
        let mut frames = Vec::new();
        for f in std::mem::take(&mut self.frames) {
            // a frame no event fell into (a regroup that destroyed no group) is not a frame: the reference sends none
            if f.is_empty() {
                continue;
            }
            let mut out = Vec::new();
            for e in f {
                let Some((_, tok)) = moves.iter().find(|(c, _)| c == e.kind.name()) else {
                    return unsupported(
                        "not-observed",
                        format!("the hash of {} does not move on {key}", e.kind.name()),
                    );
                };
                out.push(Event {
                    event_type: e.event_type,
                    kind: e.kind,
                    record_id: e.record_id,
                    updated_collection_hash: tok.clone(),
                    updated_fields: e.updated_fields,
                    before: e.before,
                    after: e.after,
                    diff: e.diff,
                });
            }
            frames.push(out);
        }
        Ok(Effects {
            puts: std::mem::take(&mut self.puts),
            removes: std::mem::take(&mut self.removes),
            answer,
            frames,
            hash_moves: moves,
        })
    }

    /// The view as the reference answers it: the flat row and its six lists, as they are now.
    fn view_json(&self, view_id: &str) -> Res<Value> {
        let Some(v) = self.cur.view(view_id) else {
            return unsupported("row-shape", "the view is gone");
        };
        let mut out = Row::View(v.clone()).to_value();
        // while an override is present the GraphQL view answers it (the base value stays in the flat row)
        if let (Value::Object(m), Some(Value::Object(entry))) = (
            &mut out,
            v.overrides
                .as_ref()
                .and_then(|o| o.get(&self.cx.application_id)),
        ) {
            for (k, x) in entry {
                if m.contains_key(k) {
                    m.insert(k.clone(), x.clone());
                }
            }
        }
        let list = |rows: Vec<Value>| Value::Array(rows);
        if let Value::Object(m) = &mut out {
            m.insert(
                "viewFields".into(),
                list(
                    self.cur
                        .view_fields
                        .iter()
                        .filter(|r| r.view_id == view_id)
                        .map(|r| Row::ViewField(r.clone()).to_value())
                        .collect(),
                ),
            );
            let groups = self
                .cur
                .view_field_groups
                .iter()
                .filter(|g| g.view_id == view_id)
                .map(|g| {
                    let mut o = g.rest.clone();
                    for k in ["__kind", "__typename", "viewFields"] {
                        o.remove(k);
                    }
                    o.insert("id".into(), json!(g.id));
                    o.insert("viewId".into(), json!(g.view_id));
                    let inside: Vec<Value> = self
                        .cur
                        .view_fields
                        .iter()
                        .filter(|f| f.view_field_group_id.as_deref() == Some(g.id.as_str()))
                        .map(|f| Row::ViewField(f.clone()).to_value())
                        .collect();
                    o.insert("viewFields".into(), Value::Array(inside));
                    Value::Object(o)
                });
            m.insert("viewFieldGroups".into(), list(groups.collect()));
            m.insert(
                "viewFilters".into(),
                list(
                    self.cur
                        .view_filters
                        .iter()
                        .filter(|r| r.view_id == view_id)
                        .map(|r| Row::ViewFilter(r.clone()).to_value())
                        .collect(),
                ),
            );
            m.insert(
                "viewFilterGroups".into(),
                list(
                    self.cur
                        .view_filter_groups
                        .iter()
                        .filter(|r| r.view_id == view_id)
                        .map(|r| Row::ViewFilterGroup(r.clone()).to_value())
                        .collect(),
                ),
            );
            m.insert(
                "viewSorts".into(),
                list(
                    self.cur
                        .view_sorts
                        .iter()
                        .filter(|r| r.view_id == view_id)
                        .map(|r| Row::ViewSort(r.clone()).to_value())
                        .collect(),
                ),
            );
            m.insert(
                "viewGroups".into(),
                list(
                    self.cur
                        .view_groups
                        .iter()
                        .filter(|r| r.view_id == view_id)
                        .map(|r| Row::ViewGroup(r.clone()).to_value())
                        .collect(),
                ),
            );
        }
        Ok(out)
    }

    fn view_entry(
        &mut self,
        name: &str,
        verb: &'static str,
        row_uid: Option<String>,
        view: Option<&ViewRow>,
        field_uid: Option<String>,
    ) -> Entry {
        let uid = row_uid.unwrap_or_else(|| self.src.id());
        Entry::new(name, verb)
            .identify("universalIdentifier", Some(&uid))
            .identify(
                "viewUniversalIdentifier",
                view.and_then(|v| v.universal_identifier.as_deref()),
            )
            .identify("fieldMetadataUniversalIdentifier", field_uid.as_deref())
    }

    fn field_uid(&self, field_id: &str) -> Option<String> {
        self.meta
            .fields
            .get(field_id)
            .and_then(|f| f.universal_identifier.clone())
    }

    /// Whether the field can group a view: `Ok(true)` for a field type seen accepted on a field of the view's own object, `Ok(false)`
    /// for a type seen refused (on any object), `unsupported` for what the probes did not cover (a SELECT of another object, a
    /// number, a to-many relation).
    fn group_by_valid(&self, view_object: &str, field_id: &str) -> Res<bool> {
        let Some(f) = self.meta.fields.get(field_id) else {
            return unsupported("lookup-not-recorded", "the group-by field");
        };
        let key = match (f.field_type.as_str(), f.relation_type.as_deref()) {
            ("RELATION", Some(r)) => format!("RELATION/{r}"),
            (t, _) => t.to_string(),
        };
        if self
            .rules
            .has_in_list("group_by.refused_on_any_object", &key)
        {
            return Ok(false);
        }
        if self
            .rules
            .has_in_list("group_by.accepted_on_own_object", &key)
            && f.object_metadata_id == view_object
        {
            return Ok(true);
        }
        unsupported(
            "not-observed",
            format!("a group-by field of type {key}, on the view's own object or not"),
        )
    }

    /// The groups a view with a group-by field gets (doc 14 rule 2): one per option of a SELECT field, positions 0..n-1, visible; one
    /// with `fieldValue ""` for a many-to-one relation.
    fn make_groups(&mut self, view_id: &str, field_id: &str, now: &str) -> Res<Vec<Row>> {
        let Some(f) = self.meta.fields.get(field_id).cloned() else {
            return unsupported("lookup-not-recorded", "the group-by field");
        };
        let values: Vec<String> = if f.field_type == "SELECT" {
            f.options
        } else {
            vec![String::new()]
        };
        let mut out = Vec::new();
        for (i, v) in values.into_iter().enumerate() {
            let mut input = M::new();
            input.insert("viewId".into(), json!(view_id));
            input.insert("fieldValue".into(), json!(v));
            input.insert("position".into(), json!(i));
            out.push(self.make_row(Kind::ViewGroup, &input, now, &[])?);
        }
        Ok(out)
    }

    // ---- view ------------------------------------------------------------------------------------------------------------------
    /// Rules 4 and 10 on the keys of a view input, shared by create and update.
    fn check_view_keys(&self, input: &M, creating: bool) -> Res<()> {
        for (k, v) in input {
            if k == "id" {
                continue;
            }
            if v.is_null() && !self.rules.has_in_list("null_accepted.view", k) {
                return unsupported("reference-database-error", format!("{k}: null"));
            }
            match k.as_str() {
                "translations" => return unsupported("not-observed", "translations"),
                "calendarLayout" | "calendarFieldMetadataId" | "calendarEndFieldMetadataId" => {
                    return unsupported("view-type", k.to_string())
                }
                "type" => {
                    if let Some(t) = v.as_str() {
                        if !self.served_type(t) {
                            return unsupported("view-type", format!("type {t}"));
                        }
                    }
                }
                "isPrivate" => {
                    if v.as_bool() != Some(false) {
                        return unsupported("unlisted", "a private view");
                    }
                }
                "name" if !creating => {
                    if v.as_str() == Some("") {
                        return self.rules.refuse("bad-input.name-empty", &[]);
                    }
                }
                "groupLoadLimit" => {
                    let allowed: Vec<i64> = self
                        .rules
                        .get("limits.groupLoadLimit")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_i64).collect())
                        .unwrap_or_default();
                    if let Some(n) = v.as_i64() {
                        if !allowed.contains(&n) {
                            if creating {
                                return unsupported(
                                    "not-observed",
                                    "groupLoadLimit outside the allowed set, on create",
                                );
                            }
                            let list = allowed
                                .iter()
                                .map(i64::to_string)
                                .collect::<Vec<_>>()
                                .join(", ");
                            return self.rules.refuse(
                                "bad-input.group-load-limit",
                                &[("value", &n.to_string()), ("allowed", &list)],
                            );
                        }
                    }
                }
                "kanbanColumnWidth" => {
                    let min = self
                        .rules
                        .get("limits.kanbanColumnWidthMin")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    if let Some(n) = v.as_i64() {
                        if n < min {
                            if creating {
                                return unsupported(
                                    "not-observed",
                                    "kanbanColumnWidth under its floor, on create",
                                );
                            }
                            return self
                                .rules
                                .refuse("bad-input.column-width", &[("min", &min.to_string())]);
                        }
                    }
                }
                "kanbanAggregateOperationFieldMetadataId" => {
                    if let Some(f) = v.as_str() {
                        if !self.meta.fields.contains_key(f) {
                            return self
                                .relation_missing("kanbanAggregateOperationFieldMetadataId");
                        }
                    }
                }
                "mainGroupByFieldMetadataId" => {
                    if let Some(f) = v.as_str() {
                        if !self.meta.fields.contains_key(f) {
                            return self.relation_missing("mainGroupByFieldMetadataId");
                        }
                    }
                }
                _ => {}
            }
        }
        self.check_seen_keys(Kind::View, input)
    }

    /// The refusals of the metadata engine on the view as it would be (kanban needs a valid group-by).
    #[allow(clippy::too_many_arguments)] // the facts of one check, passed as they are known at the two call sites
    fn check_view_rules(
        &mut self,
        verb: &'static str,
        view_type: &str,
        object: &str,
        group_by: Option<&str>,
        group_by_given: bool,
        becomes_board: bool,
        view_uid: Option<String>,
    ) -> Res<()> {
        let make = |me: &mut Self| me.view_entry("view", verb, view_uid.clone(), None, None);
        if let (true, Some(f)) = (group_by_given, group_by) {
            let foreign = self
                .meta
                .fields
                .get(f)
                .is_some_and(|field| field.object_metadata_id != object);
            if verb == "update" && foreign {
                let e = make(self).error("view.group-by-other-object");
                return self.rules.validation("UpdateView", &[e]);
            }
            if !self.group_by_valid(object, f)? {
                if verb == "create" && view_type != "KANBAN" {
                    return unsupported(
                        "not-observed",
                        "an invalid group-by field on a view that is made and is not a board",
                    );
                }
                let mut entries = vec![make(self).error("view.kanban-group-by-type")];
                if verb == "create" {
                    let e = self
                        .view_entry("viewGroup", verb, None, None, None)
                        .error("view-group.view-not-found")
                        .identify("viewUniversalIdentifier", view_uid.as_deref());
                    entries.push(e);
                }
                let op = if verb == "create" {
                    "CreateView"
                } else {
                    "UpdateView"
                };
                return self.rules.validation(op, &entries);
            }
        }
        // checked when the view is made, becomes a board or its group-by changes (a board that has none and is renamed is let through)
        if view_type == "KANBAN" && group_by.is_none() && (becomes_board || group_by_given) {
            let e = make(self).error("view.kanban-needs-group-by");
            return self.rules.validation(
                if verb == "create" {
                    "CreateView"
                } else {
                    "UpdateView"
                },
                &[e],
            );
        }
        Ok(())
    }

    fn create_view(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        let private = input
            .get("isPrivate")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let vtype = text(&input, "type").unwrap_or_else(|| "TABLE".into());
        if !self.served_type(&vtype) {
            return unsupported("view-type", format!("type {vtype}"));
        }
        if private {
            if self.caller.kind == CallerKind::Key {
                return self.rules.refuse("forbidden.create-workspace-view", &[]);
            }
            return unsupported("unlisted", "an UNLISTED view made");
        }
        if !self.has_flag() {
            return self.rules.refuse("forbidden.create-workspace-view", &[]);
        }
        let now = self.src.now();
        if let Some(id) = text(&input, "id") {
            if self.cur.id_taken(&id) {
                return unsupported("reference-database-error", "an id that exists");
            }
        }
        let Some(oid) = text(&input, "objectMetadataId") else {
            return unsupported("row-shape", "no object");
        };
        let Some(object) = self.meta.objects.get(&oid).cloned() else {
            return self.relation_missing("objectMetadataId");
        };
        if !object.readable {
            return unsupported(
                "object-not-readable",
                "the object of the view is not readable by the caller",
            );
        }
        self.check_view_keys(&input, true)?;
        if input.get("key").is_some_and(|k| !k.is_null()) {
            return if object.index_view_id.is_some() {
                let e = self
                    .view_entry("view", "create", None, None, None)
                    .error("view.index-reserved")
                    .error("view.index-exists");
                self.rules.validation("CreateView", &[e])
            } else {
                unsupported(
                    "not-observed",
                    "key INDEX on an object without an INDEX view",
                )
            };
        }
        let group_by = text(&input, "mainGroupByFieldMetadataId");
        let uid = self.src.id();
        self.check_view_rules(
            "create",
            &vtype,
            &oid,
            group_by.as_deref(),
            group_by.is_some(),
            true,
            Some(uid.clone()),
        )?;
        let mut input = input;
        input.insert("universalIdentifier".into(), json!(uid));
        let Row::View(view) = self.make_row(Kind::View, &input, &now, &[])? else {
            return unsupported("row-shape", "a view");
        };
        let id = view.id.clone();
        let row = Row::View(view);
        self.put(row.clone());
        let ev = self.created(&row);
        self.event(0, ev);
        if let Some(f) = group_by {
            for g in self.make_groups(&id, &f, &now)? {
                self.put(g.clone());
                let ev = self.created(&g);
                self.event(1, ev);
            }
        }
        let answer = self.view_json(&id)?;
        self.finish("createView", answer)
    }

    fn update_view(&mut self, args: &M) -> Res<Effects> {
        let id = text(args, "id").unwrap_or_default();
        let mut input = obj(&Value::Object(args.clone()), "input")?.clone();
        input.remove("id"); // the argument wins (doc 14 2.3)
        let Some(view) = self.cur.view(&id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view.update", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        self.guard_private(&view, "view", "update", view.universal_identifier.clone())?;
        // a caller without the flag may not share a view of its own (recorded); every other write to UNLISTED is refused by name
        if view.is_private
            && !self.has_flag()
            && input.get("isPrivate").and_then(Value::as_bool) == Some(false)
        {
            return self.rules.refuse("forbidden.modify-view", &[]);
        }
        self.guard_write(&view)?;
        // an INDEX view is written only with the keys the sanctioned observation answered on one (WP-064 stage 2b-3, `index/`): the
        // kinds of updateView it showed (rename, icon, compact), nothing else (a type, a visibility, a group-by, a board option)
        if view.key.is_some() {
            for k in input.keys() {
                if !self
                    .rules
                    .has_in_list("index_views.observed_update_keys", k)
                {
                    return unsupported(
                        "index-view-not-observed",
                        format!("updateView with {k} on a view with key {:?}", view.key),
                    );
                }
            }
        }
        self.check_view_keys(&input, false)?;
        if view.key.is_some() {
            return self.update_index_view(&view, &input);
        }
        let now = self.src.now();
        let new_type = text(&input, "type").unwrap_or_else(|| view.view_type.clone());
        let group_key = input.contains_key("mainGroupByFieldMetadataId");
        let new_group = if group_key {
            text(&input, "mainGroupByFieldMetadataId")
        } else {
            view.main_group_by_field_metadata_id.clone()
        };
        if new_type != view.view_type && !group_key && new_group.is_some() {
            return unsupported("not-observed", "a change of type without a group-by key");
        }
        if group_key && new_group == view.main_group_by_field_metadata_id {
            return unsupported("not-observed", "the group-by field set to what it is");
        }
        self.check_view_rules(
            "update",
            &new_type,
            &view.object_metadata_id,
            new_group.as_deref(),
            group_key,
            new_type == "KANBAN" && view.view_type != "KANBAN",
            view.universal_identifier.clone(),
        )?;
        let Ok(Row::View(mut next)) = patched(&Row::View(view.clone()), &input) else {
            return unsupported("row-shape", "the patched view");
        };
        let regroup = group_key;
        if next == view && !regroup {
            let answer = self.view_json(&id)?;
            return self.finish("updateView", answer);
        }
        next.updated_at = Some(now.clone());
        let after = Row::View(next);
        let before = Row::View(view);
        self.put(after.clone());
        let ev = self.updated(&before, &after);
        self.event(0, ev);
        if regroup {
            // the groups are announced in the order they were made (recorded `V.kan.groupby`, `S.cas.*`: the reference lists them from the
            // view's own list of group ids, which an update does not touch; positions and updates do not change it). The state keeps that
            // order for the groups of a view (an update of a group keeps its place), so the stored order is the made order.
            let made: Vec<&ViewGroupRow> = self
                .cur
                .view_groups
                .iter()
                .filter(|g| g.view_id == id)
                .collect();
            let old: Vec<Row> = made
                .into_iter()
                .map(|g| Row::ViewGroup(g.clone()))
                .collect();
            for g in &old {
                self.remove(Kind::ViewGroup, g.id());
                let ev = self.deleted(g);
                self.event(1, ev);
            }
            if let Some(f) = new_group {
                for g in self.make_groups(&id, &f, &now)? {
                    self.put(g.clone());
                    let ev = self.created(&g);
                    self.event(2, ev);
                }
            }
        }
        let key = if group_key {
            "updateView:group-by"
        } else if input.contains_key("kanbanAggregateOperation")
            || input.contains_key("kanbanAggregateOperationFieldMetadataId")
        {
            "updateView:aggregate"
        } else {
            "updateView"
        };
        let answer = self.view_json(&id)?;
        self.finish(key, answer)
    }

    /// A write to an INDEX view (key set), served ONLY as the second observation on one (`index/I2.*`, stage 2b-3b) showed it, from
    /// `index_views.write` of the data file. The reference writes `name`, `icon` and `isCompact` of such a view into the entry of the custom
    /// application in `overrides` (`universalOverrides` alongside; the base columns stay); the answer and the state's GraphQL view carry the
    /// override; the event is an `UPDATED view` whose `updatedFields` is `["overrides"]`, whose `diff` is the whole `overrides` column
    /// before and after, and whose rows are the view with the override applied and no `overrides` key; the hash row is the data file's.
    /// What the recordings show: ONE key per write; an entry of the custom application that holds exactly the keys the view was found with
    /// (`entry_start_keys`: the name), or those and the key written; the root `overrides` holding that application only. A write that is
    /// not one of those is refused by name: an icon or a compact mode set when the entry has none and the value is the base's, replaced
    /// when the entry has it, a name written on a view with no override, two keys in one write, a write that changes nothing.
    fn update_index_view(&mut self, view: &ViewRow, input: &M) -> Res<Effects> {
        let no = |why: &str| -> Res<Effects> {
            unsupported(
                "index-view-not-observed",
                format!("updateView on a view with key {:?}: {why}", view.key),
            )
        };
        let Some(write) = self.rules.get("index_views.write").cloned() else {
            return no("the event and the hashes of a write to one were not observed");
        };
        if input.len() != 1 {
            return no("only one key per write was observed");
        }
        let Some((key, value)) = input.iter().next() else {
            return no("only one key per write was observed");
        };
        let Some(kind) = write.get("kinds").and_then(|k| k.get(key.as_str())) else {
            return no(&format!("{key} was not observed"));
        };
        let removable = kind
            .get("removed_when_equal_to_base")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let start: Vec<String> = write
            .get("entry_start_keys")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let app = self.cx.application_id.clone();
        // the entry the view holds now, and the whole column
        let (whole_before, entry_before) = match &view.overrides {
            Some(Value::Object(root)) if root.len() == 1 => match root.get(&app) {
                Some(Value::Object(e)) => (Value::Object(root.clone()), e.clone()),
                _ => return no("the view holds no override entry of the custom application"),
            },
            _ => return no("the view's overrides are not the one entry of the custom application that was observed"),
        };
        if view.universal_overrides != view.overrides {
            return no("the view's universalOverrides are not its overrides");
        }
        let mut have: Vec<&str> = entry_before.keys().map(String::as_str).collect();
        have.sort_unstable();
        let mut start_sorted: Vec<&str> = start.iter().map(String::as_str).collect();
        start_sorted.sort_unstable();
        let mut with_key = start_sorted.clone();
        if !with_key.contains(&key.as_str()) {
            with_key.push(key.as_str());
            with_key.sort_unstable();
        }
        let holds_key = entry_before.contains_key(key);
        if have != start_sorted && have != with_key {
            return no("the entry holds keys other than the ones the view was found with");
        }
        // the base value of the key: the flat row's own column
        let base = match Row::View(view.clone()).to_value().get(key) {
            Some(b) => b.clone(),
            None => return no(&format!("{key} has no base value in the row")),
        };
        let in_start = start.iter().any(|s| s == key);
        let mut entry_after = entry_before.clone();
        if in_start {
            // a key the view was found with (the name): set, whatever the value (observed over a different value and over the base's)
            entry_after.insert(key.clone(), value.clone());
        } else if holds_key {
            if !(removable && *value == base) {
                return no(&format!("{key} replaced where the entry already holds it"));
            }
            entry_after.shift_remove(key);
        } else {
            if *value == base {
                return no(&format!(
                    "{key} set to the base value where the entry has no {key}"
                ));
            }
            // the key just written is listed first (the recorded event)
            let mut fresh = Map::new();
            fresh.insert(key.clone(), value.clone());
            for (k, v) in &entry_before {
                fresh.insert(k.clone(), v.clone());
            }
            entry_after = fresh;
        }
        if entry_after == entry_before {
            return no("a write that changes nothing");
        }
        let stored_entry = match crate::rows::jsonb_order(Value::Object(entry_after.clone())) {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        let column = |entry: &Map<String, Value>| {
            let mut root = Map::new();
            root.insert(app.clone(), Value::Object(entry.clone()));
            Value::Object(root)
        };
        let mut next = view.clone();
        let stored = column(&stored_entry);
        next.overrides = Some(stored.clone());
        next.universal_overrides = Some(stored);
        next.updated_at = Some(self.src.now());
        let before_row = Row::View(view.clone());
        let after_row = Row::View(next.clone());
        let (b, a) = (
            self.resolved_for_event(&before_row, &entry_before),
            self.resolved_for_event(&after_row, &entry_after),
        );
        let fields: Vec<String> = write
            .pointer("/event/updated_fields")
            .and_then(Value::as_array)
            .map(|x| {
                x.iter()
                    .filter_map(|y| y.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let diff_keys: Vec<String> = write
            .pointer("/event/diff_keys")
            .and_then(Value::as_array)
            .map(|x| {
                x.iter()
                    .filter_map(|y| y.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if fields != ["overrides"] || diff_keys != ["overrides"] {
            return no("the data file's event is not the one this rule builds");
        }
        let mut diff = Map::new();
        diff.insert(
            "overrides".into(),
            json!({ "before": crate::rows::jsonb_order(whole_before), "after": column(&entry_after) }),
        );
        self.put(after_row.clone());
        self.event(
            0,
            Ev {
                event_type: "UPDATED",
                kind: Kind::View,
                record_id: view.id.clone(),
                before: Some(b),
                after: Some(a),
                updated_fields: Some(fields),
                diff: Some(Value::Object(diff)),
            },
        );
        let answer = self.view_json(&view.id)?;
        self.finish("updateView:index", answer)
    }

    /// The flat row of an event for a view that has an override entry: the entry applied to the keys it covers and no `overrides` /
    /// `universalOverrides` key (the recorded events of a write to an INDEX view).
    fn resolved_for_event(&self, row: &Row, entry: &Map<String, Value>) -> Value {
        let Value::Object(mut m) = self.flat_for_event(row) else {
            return Value::Null;
        };
        m.shift_remove("overrides");
        m.shift_remove("universalOverrides");
        for (k, x) in entry {
            if m.contains_key(k) {
                m.insert(k.clone(), x.clone());
            }
        }
        Value::Object(m)
    }

    fn destroy_view(&mut self, args: &M) -> Res<Effects> {
        let id = text(args, "id").unwrap_or_default();
        let Some(view) = self.cur.view(&id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view.destroy", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        self.guard_private(&view, "view", "delete", view.universal_identifier.clone())?;
        self.guard_write(&view)?;
        if self.cur.pointed_at.contains(&id) {
            return unsupported(
                "not-observed",
                "a view that a navigation item or a widget points at (doc 14 open 1)",
            );
        }
        // everything that belongs to the view goes with it, without an event of its own (rule 6, 13)
        let kids = ViewKids::of(&self.cur, &id);
        for (k, i) in kids.ids() {
            self.remove(k, &i);
        }
        let row = Row::View(view);
        self.remove(Kind::View, &id);
        let ev = self.deleted(&row);
        self.event(0, ev);
        self.finish("destroyView", json!(true))
    }

    // ---- view fields -------------------------------------------------------------------------------------------------------------
    fn label_field(&self, view: &ViewRow) -> Res<Option<String>> {
        match self.meta.objects.get(&view.object_metadata_id) {
            Some(o) => Ok(o.label_identifier_field_metadata_id.clone()),
            None => unsupported(
                "object-not-readable",
                "the rule was told nothing about the object of the view",
            ),
        }
    }

    fn label_entries(
        &mut self,
        view: &ViewRow,
        verb: &'static str,
        row: &ViewFieldRow,
    ) -> Res<Vec<String>> {
        // doc 14 2.5, 2.6: the label-identifier view field is visible and has the lowest position; a new field is not put below it
        let Some(label) = self.label_field(view)? else {
            return Ok(Vec::new());
        };
        let lv = self
            .cur
            .view_fields
            .iter()
            .rev()
            .find(|f| f.view_id == view.id && f.field_metadata_id == label && f.is_canonical)
            .cloned();
        let Some(lv) = lv else { return Ok(Vec::new()) };
        let mut keys = Vec::new();
        if lv.id == row.id {
            if !lv.is_visible {
                keys.push("view-field.label-visible".to_string());
            }
            if self
                .cur
                .view_fields
                .iter()
                .any(|o| o.view_id == view.id && o.id != lv.id && o.position <= lv.position)
            {
                keys.push("view-field.label-lowest".to_string());
            }
        } else if verb == "create" && row.position < lv.position {
            keys.push("view-field.below-label".to_string());
        }
        Ok(keys)
    }

    fn create_view_fields(&mut self, args: &M) -> Res<Effects> {
        let Some(Value::Array(inputs)) = args.get("inputs") else {
            return unsupported("row-shape", "inputs");
        };
        let now = self.src.now();
        let mut rows: Vec<ViewFieldRow> = Vec::new();
        let mut views: Vec<ViewRow> = Vec::new();
        for i in inputs {
            let Value::Object(input) = i else {
                return unsupported("row-shape", "an input");
            };
            if let Some(id) = text(input, "id") {
                if self.cur.id_taken(&id) {
                    return unsupported("reference-database-error", "an id that exists");
                }
            }
            let vid = text(input, "viewId").unwrap_or_default();
            let view = self.view_of(&vid, "viewId")?;
            self.guard_write(&view)?;
            self.check_seen_keys(Kind::ViewField, input)?;
            let mut input = input.clone();
            normalize_label(&mut input);
            let input = &input;
            let fid = text(input, "fieldMetadataId").unwrap_or_default();
            if !self.meta.fields.contains_key(&fid) {
                return self.relation_missing("fieldMetadataId");
            }
            if let Some(t) = text(input, "relationTargetFieldMetadataId") {
                if !self.meta.fields.contains_key(&t) {
                    return self.relation_missing("relationTargetFieldMetadataId");
                }
            }
            if let Some(g) = text(input, "viewFieldGroupId") {
                match self.cur.view_field_groups.iter().find(|x| x.id == g) {
                    None => return self.relation_missing("viewFieldGroupId"),
                    Some(group) if group.view_id != vid => {
                        return unsupported(
                            "not-observed",
                            "a new view field in another view's group",
                        )
                    }
                    Some(_) => {}
                }
            }
            for k in ["isVisible", "isCanonical", "position", "size"] {
                if input.get(k).is_some_and(Value::is_null) {
                    return unsupported("reference-database-error", format!("{k}: null"));
                }
            }
            let Row::ViewField(row) = self.make_row(Kind::ViewField, input, &now, &[])? else {
                return unsupported("row-shape", "a view field");
            };
            // later lookups of the batch see the earlier rows
            self.cur.view_fields.push(row.clone());
            rows.push(row);
            views.push(view);
        }
        // the rules of the metadata engine, row by row, on the state after the whole batch
        let mut entries = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            let view = views[idx].clone();
            let label = self.label_field(&view)?;
            let fuid = self.field_uid(&row.field_metadata_id);
            let too_long = Self::label_too_long(row);
            let mut keys: Vec<String> = Vec::new();
            keys.extend(self.view_field_target_error(row)?.map(str::to_string));
            if row.is_canonical
                && self.cur.view_fields.iter().any(|o| {
                    o.view_id == row.view_id
                        && o.field_metadata_id == row.field_metadata_id
                        && o.id != row.id
                        && o.is_canonical
                        && rows
                            .iter()
                            .position(|r| r.id == o.id)
                            .is_none_or(|p| p < idx)
                })
            {
                keys.push("view-field.exists".into());
            }
            if !row.is_canonical && label.as_deref() == Some(row.field_metadata_id.as_str()) {
                keys.push("view-field.label-extra-column".into());
            }
            keys.extend(self.label_entries(&view, "create", row)?);
            if too_long.is_some() || !keys.is_empty() {
                let mut e = self.view_entry(
                    "viewField",
                    "create",
                    row.universal_identifier.clone(),
                    Some(&view),
                    fuid,
                );
                if let Some(params) = too_long {
                    e = e.error_with("view-field.label-too-long", params);
                }
                for k in keys {
                    e = e.error(&k);
                }
                entries.push(e);
            }
        }
        if !entries.is_empty() {
            return self.rules.validation("CreateManyViewFields", &entries);
        }
        self.cur
            .view_fields
            .retain(|f| !rows.iter().any(|r| r.id == f.id));
        let mut answer = Vec::new();
        for r in rows {
            let row = Row::ViewField(r);
            self.put(row.clone());
            let ev = self.created(&row);
            self.event(0, ev);
            answer.push(row.to_value());
        }
        self.finish("createManyViewFields", Value::Array(answer))
    }

    fn update_view_field(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        let id = text(&input, "id").unwrap_or_default();
        let mut upd = obj(&Value::Object(input), "update")?.clone();
        normalize_label(&mut upd);
        let Some(row) = self.cur.view_fields.iter().find(|f| f.id == id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-field.update", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a view field without its view");
        };
        self.guard_private(
            &view,
            "viewField",
            "update",
            row.universal_identifier.clone(),
        )?;
        self.guard_write(&view)?;
        self.check_seen_keys(Kind::ViewField, &upd)?;
        let mut foreign_group = false;
        for (k, v) in &upd {
            match k.as_str() {
                "isVisible" | "size" | "position" if v.is_null() => {
                    return unsupported("reference-database-error", format!("{k}: null"))
                }
                "relationTargetFieldMetadataId" => {
                    if v.as_str()
                        .is_some_and(|t| !self.meta.fields.contains_key(t))
                    {
                        return self.relation_missing("relationTargetFieldMetadataId");
                    }
                }
                "viewFieldGroupId" => {
                    if let Some(g) = v.as_str() {
                        let group = self.cur.view_field_groups.iter().find(|x| x.id == g);
                        match group {
                            None => return self.relation_missing("viewFieldGroupId"),
                            Some(group) => {
                                foreign_group = group.view_id != row.view_id
                                    && row.view_field_group_id.as_deref() != Some(g);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let Ok(Row::ViewField(mut next)) = patched(&Row::ViewField(row.clone()), &upd) else {
            return unsupported("row-shape", "the patched view field");
        };
        if next == row {
            return self.finish("updateViewField", Row::ViewField(row).to_value());
        }
        let target_changed =
            next.relation_target_field_metadata_id != row.relation_target_field_metadata_id;
        // a column of another application keeps its target: the change would land in its overrides, which the reference refuses
        if target_changed && !self.own_view_field(&row, &view) {
            return unsupported(
                "not-observed",
                "relationTargetFieldMetadataId on a column of another application",
            );
        }
        let now = self.src.now();
        next.updated_at = Some(now);
        self.cur.view_fields.retain(|f| f.id != id);
        self.cur.view_fields.push(next.clone());
        let keys = self.label_entries(&view, "update", &next)?;
        self.cur.view_fields.retain(|f| f.id != id);
        self.cur.view_fields.push(row.clone());
        if foreign_group && !keys.is_empty() {
            return unsupported("not-observed", "two errors of one view field");
        }
        let mut keys = if foreign_group {
            vec!["view-field.group-of-other-view".to_owned()]
        } else {
            keys
        };
        if let Some(k) = self.view_field_target_error(&next)? {
            keys.insert(usize::from(foreign_group), k.to_owned());
        }
        let too_long = Self::label_too_long(&next);
        if too_long.is_some() || !keys.is_empty() {
            let fuid = self.field_uid(&row.field_metadata_id);
            let mut e = self.view_entry(
                "viewField",
                "update",
                row.universal_identifier.clone(),
                Some(&view),
                fuid,
            );
            if let Some(params) = too_long {
                e = e.error_with("view-field.label-too-long", params);
            }
            for k in keys {
                e = e.error(&k);
            }
            return self.rules.validation("UpdateViewField", &[e]);
        }
        let (before, after) = (Row::ViewField(row), Row::ViewField(next));
        self.put(after.clone());
        let ev = self.updated(&before, &after);
        self.event(0, ev);
        let moves = if target_changed {
            "updateViewField:relation-target"
        } else {
            "updateViewField"
        };
        self.finish(moves, after.to_value())
    }

    fn destroy_view_field(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        let id = text(&input, "id").unwrap_or_default();
        let Some(row) = self.cur.view_fields.iter().find(|f| f.id == id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-field.destroy", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a view field without its view");
        };
        self.guard_write(&view)?;
        if !self.own_view_field(&row, &view) {
            return unsupported("not-observed", "destroy of a column of another application");
        }
        let label = self.label_field(&view)?;
        if row.is_canonical && label.as_deref() == Some(row.field_metadata_id.as_str()) {
            let fuid = self.field_uid(&row.field_metadata_id);
            let e = self
                .view_entry(
                    "viewField",
                    "delete",
                    row.universal_identifier.clone(),
                    Some(&view),
                    fuid,
                )
                .error("view-field.label-deleted");
            return self.rules.validation("DestroyViewField", &[e]);
        }
        let row = Row::ViewField(row);
        self.remove(Kind::ViewField, &id);
        let ev = self.deleted(&row);
        self.event(0, ev);
        let answer = row.to_value();
        self.finish("destroyViewField", answer)
    }

    /// Whether the column is the workspace's own. An imported column does not say its application: it is taken to be its view's, so one a user
    /// added to a standard view before the import is not told from a standard one.
    fn own_view_field(&self, row: &ViewFieldRow, view: &ViewRow) -> bool {
        row.application_id
            .as_deref()
            .or(view.application_id.as_deref())
            == Some(self.cx.application_id.as_str())
    }

    fn label_too_long(row: &ViewFieldRow) -> Option<Vec<(&'static str, String)>> {
        let label = row.label.as_deref()?;
        (label.encode_utf16().count() > LABEL_MAX_UTF16).then(|| {
            vec![
                ("max", LABEL_MAX_UTF16.to_string()),
                ("value", label.to_string()),
            ]
        })
    }

    fn view_field_target_error(&self, row: &ViewFieldRow) -> Res<Option<&'static str>> {
        let Some(target) = row.relation_target_field_metadata_id.as_deref() else {
            return Ok(None);
        };
        if row.is_canonical {
            return Ok(Some("view-field.target-canonical"));
        }
        Ok(self
            .target_error(&row.field_metadata_id, target)?
            .map(|e| match e {
                TargetError::NotManyToOne => "view-field.lookup-not-many-to-one",
                TargetError::OtherObject => "view-field.target-other-object",
            }))
    }

    /// Whether `target` is a field of the record that the many-to-one relation `field` points at. The reference also refuses a target that is
    /// inactive or itself a relation: not recorded.
    fn target_error(&self, field: &str, target: &str) -> Res<Option<TargetError>> {
        let (Some(f), Some(t)) = (self.meta.fields.get(field), self.meta.fields.get(target)) else {
            return unsupported("lookup-not-recorded", "a field of the related record");
        };
        if f.field_type == "MORPH_RELATION" {
            return unsupported("not-observed", "a field of a record of several objects");
        }
        if f.field_type != "RELATION" || f.relation_type.as_deref() != Some("MANY_TO_ONE") {
            return Ok(Some(TargetError::NotManyToOne));
        }
        let Some(object) = f.relation_target_object_id.as_deref() else {
            return unsupported("lookup-not-recorded", "the object of the relation");
        };
        if t.object_metadata_id != object {
            return Ok(Some(TargetError::OtherObject));
        }
        if !t.is_active || t.field_type == "RELATION" || t.field_type == "MORPH_RELATION" {
            return unsupported(
                "not-observed",
                "an inactive field or a relation of the related record",
            );
        }
        Ok(None)
    }

    // ---- sorts ---------------------------------------------------------------------------------------------------------------------
    fn create_view_sort(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        if let Some(id) = text(&input, "id") {
            if self.cur.id_taken(&id) {
                return unsupported("reference-database-error", "an id that exists");
            }
        }
        let vid = text(&input, "viewId").unwrap_or_default();
        let view = self.view_of(&vid, "viewId")?;
        self.guard_private(&view, "viewSort", "create", None)?;
        self.guard_write(&view)?;
        let fid = text(&input, "fieldMetadataId").unwrap_or_default();
        if !self.meta.fields.contains_key(&fid) {
            return self.relation_missing("fieldMetadataId");
        }
        if input.get("direction").is_some_and(Value::is_null) {
            return unsupported("not-observed", "direction null on create");
        }
        self.check_seen_keys(Kind::ViewSort, &input)?;
        let mut keys = Vec::new();
        if let Some(target) = text(&input, "relationTargetFieldMetadataId") {
            if !self.meta.fields.contains_key(&target) {
                return self.relation_missing("relationTargetFieldMetadataId");
            }
            keys.extend(self.view_sort_target_error(&fid, &target)?);
        }
        let now = self.src.now();
        let row = self.make_row(Kind::ViewSort, &input, &now, &[])?;
        if self
            .cur
            .view_sorts
            .iter()
            .any(|s| s.view_id == vid && s.field_metadata_id == fid)
        {
            keys.push("view-sort.exists");
        }
        if !keys.is_empty() {
            let mut e = self.view_entry("viewSort", "create", None, Some(&view), None);
            for k in keys {
                e = e.error(k);
            }
            return self.rules.validation("CreateViewSort", &[e]);
        }
        self.put(row.clone());
        let ev = self.created(&row);
        self.event(0, ev);
        self.finish("createViewSort", row.to_value())
    }

    fn update_view_sort(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        let id = text(&input, "id").unwrap_or_default();
        let upd = obj(&Value::Object(input), "update")?.clone();
        let Some(row) = self.cur.view_sorts.iter().find(|s| s.id == id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-sort", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a sort without its view");
        };
        self.guard_write(&view)?;
        if upd.get("direction").is_some_and(Value::is_null) {
            let e = self
                .view_entry(
                    "viewSort",
                    "update",
                    row.universal_identifier.clone(),
                    Some(&view),
                    None,
                )
                .error("view-sort.direction-required");
            return self.rules.validation("UpdateViewSort", &[e]);
        }
        if upd
            .get("subFieldName")
            .is_some_and(|v| !v.is_null() && !v.is_string())
        {
            return unsupported("row-shape", "subFieldName");
        }
        let Ok(Row::ViewSort(mut next)) = patched(&Row::ViewSort(row.clone()), &upd) else {
            return unsupported("row-shape", "the patched sort");
        };
        if next == row {
            return self.finish("updateViewSort", Row::ViewSort(row).to_value());
        }
        self.check_seen_keys(Kind::ViewSort, &upd)?;
        let target_changed =
            next.relation_target_field_metadata_id != row.relation_target_field_metadata_id;
        if let Some(target) = next.relation_target_field_metadata_id.clone() {
            if !self.meta.fields.contains_key(&target) {
                return self.relation_missing("relationTargetFieldMetadataId");
            }
            if let Some(k) = self.view_sort_target_error(&row.field_metadata_id, &target)? {
                let e = self
                    .view_entry(
                        "viewSort",
                        "update",
                        row.universal_identifier.clone(),
                        Some(&view),
                        None,
                    )
                    .error(k);
                return self.rules.validation("UpdateViewSort", &[e]);
            }
        }
        next.updated_at = Some(self.src.now());
        let (before, after) = (Row::ViewSort(row), Row::ViewSort(next));
        self.put(after.clone());
        let ev = self.updated(&before, &after);
        self.event(0, ev);
        let moves = if target_changed {
            "updateViewSort:relation-target"
        } else {
            "updateViewSort"
        };
        self.finish(moves, after.to_value())
    }

    fn view_sort_target_error(&self, field: &str, target: &str) -> Res<Option<&'static str>> {
        Ok(self.target_error(field, target)?.map(|e| match e {
            TargetError::NotManyToOne => "view-sort.target-not-many-to-one",
            TargetError::OtherObject => "view-sort.target-other-object",
        }))
    }

    fn destroy_view_sort(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        let id = text(&input, "id").unwrap_or_default();
        let Some(row) = self.cur.view_sorts.iter().find(|s| s.id == id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-sort", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a sort without its view");
        };
        self.guard_write(&view)?;
        let row = Row::ViewSort(row);
        self.remove(Kind::ViewSort, &id);
        let ev = self.deleted(&row);
        self.event(0, ev);
        self.finish("destroyViewSort", json!(true))
    }

    // ---- filter groups -----------------------------------------------------------------------------------------------------------
    fn create_filter_group(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        if let Some(id) = text(&input, "id") {
            if self.cur.id_taken(&id) {
                return unsupported("reference-database-error", "an id that exists");
            }
        }
        let vid = text(&input, "viewId").unwrap_or_default();
        let view = self.view_of(&vid, "viewId")?;
        self.guard_write(&view)?;
        let foreign_parent = match text(&input, "parentViewFilterGroupId") {
            None => false,
            Some(p) => match self.cur.view_filter_groups.iter().find(|g| g.id == p) {
                None => return self.relation_missing("parentViewFilterGroupId"),
                Some(parent) => parent.view_id != vid,
            },
        };
        let now = self.src.now();
        let row = self.make_row(Kind::ViewFilterGroup, &input, &now, &[])?;
        if foreign_parent {
            let e = self
                .view_entry(
                    "viewFilterGroup",
                    "create",
                    Some(row.id().to_owned()),
                    None,
                    None,
                )
                .error("view-filter-group.parent-of-other-view");
            return self.rules.validation("CreateViewFilterGroup", &[e]);
        }
        self.put(row.clone());
        let ev = self.created(&row);
        self.event(0, ev);
        self.finish("createViewFilterGroup", row.to_value())
    }

    fn update_filter_group(&mut self, args: &M) -> Res<Effects> {
        let id = text(args, "id").unwrap_or_default();
        let mut input = obj(&Value::Object(args.clone()), "input")?.clone();
        // an input id other than the argument finds nothing (doc 14 2.3)
        if let Some(other) = text(&input, "id") {
            if other != id {
                return self.rules.refuse("not-found.view-filter-group", &[]);
            }
        }
        input.remove("id");
        let Some(row) = self
            .cur
            .view_filter_groups
            .iter()
            .find(|g| g.id == id)
            .cloned()
        else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-filter-group", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a group without its view");
        };
        self.guard_write(&view)?;
        if let Some(v) = input.get("viewId") {
            if v.as_str() != Some(row.view_id.as_str()) {
                return unsupported("not-observed", "a filter group moved to another view");
            }
            input.remove("viewId");
        }
        if let Some(p) = text(&input, "parentViewFilterGroupId") {
            if p == id {
                let e = self
                    .view_entry(
                        "viewFilterGroup",
                        "update",
                        row.universal_identifier.clone(),
                        Some(&view),
                        None,
                    )
                    .error("view-filter-group.own-parent");
                return self.rules.validation("UpdateViewFilterGroup", &[e]);
            }
            match self.cur.view_filter_groups.iter().find(|g| g.id == p) {
                None => return self.relation_missing("parentViewFilterGroupId"),
                Some(parent)
                    if parent.view_id != row.view_id
                        && row.parent_view_filter_group_id.as_deref() != Some(p.as_str()) =>
                {
                    return unsupported(
                        "not-observed",
                        "a filter group put into another view's group",
                    )
                }
                Some(_) => {}
            }
        }
        if input.get("logicalOperator").is_some_and(Value::is_null) {
            return unsupported("reference-database-error", "logicalOperator: null");
        }
        let Ok(Row::ViewFilterGroup(mut next)) =
            patched(&Row::ViewFilterGroup(row.clone()), &input)
        else {
            return unsupported("row-shape", "the patched group");
        };
        if next == row {
            return self.finish(
                "updateViewFilterGroup",
                Row::ViewFilterGroup(row).to_value(),
            );
        }
        next.updated_at = Some(self.src.now());
        let (before, after) = (Row::ViewFilterGroup(row), Row::ViewFilterGroup(next));
        self.put(after.clone());
        let ev = self.updated(&before, &after);
        self.event(0, ev);
        self.finish("updateViewFilterGroup", after.to_value())
    }

    fn destroy_filter_group(&mut self, args: &M) -> Res<Effects> {
        let id = text(args, "id").unwrap_or_default();
        let Some(row) = self
            .cur
            .view_filter_groups
            .iter()
            .find(|g| g.id == id)
            .cloned()
        else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-filter-group", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a group without its view");
        };
        self.guard_write(&view)?;
        if self
            .cur
            .view_filter_groups
            .iter()
            .any(|g| g.parent_view_filter_group_id.as_deref() == Some(id.as_str()))
        {
            return unsupported(
                "not-observed",
                "a filter group that holds another group (doc 14 open 7)",
            );
        }
        // the filters inside go with it, silently (rule 6, 13)
        let inside: Vec<String> = self
            .cur
            .view_filters
            .iter()
            .filter(|f| f.view_filter_group_id.as_deref() == Some(id.as_str()))
            .map(|f| f.id.clone())
            .collect();
        for f in inside {
            self.remove(Kind::ViewFilter, &f);
        }
        let row = Row::ViewFilterGroup(row);
        self.remove(Kind::ViewFilterGroup, &id);
        let ev = self.deleted(&row);
        self.event(0, ev);
        self.finish("destroyViewFilterGroup", json!(true))
    }

    // ---- filters -------------------------------------------------------------------------------------------------------------------
    /// The operand must suit the field type and the value the operand (doc 14 2.5, 2.7).
    fn check_filter(
        &mut self,
        verb: &'static str,
        view: &ViewRow,
        row_uid: Option<String>,
        field_id: &str,
        operand: &str,
        value: &Value,
    ) -> Res<()> {
        let Some(field) = self.meta.fields.get(field_id).cloned() else {
            return self.relation_missing("fieldMetadataId");
        };
        let ty = field.field_type.clone();
        let op_name = if verb == "create" {
            "CreateViewFilter"
        } else {
            "UpdateViewFilter"
        };
        if let Some(list) = self
            .rules
            .get(&format!("operands.supported.{ty}"))
            .and_then(Value::as_array)
            .cloned()
        {
            let list: Vec<String> = list
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
            if !list.iter().any(|o| o == operand) {
                let e = self
                    .view_entry("viewFilter", verb, row_uid, Some(view), None)
                    .error_with(
                        "view-filter.operand-unsupported",
                        vec![
                            ("operand", operand.to_string()),
                            ("type", ty),
                            ("supported", list.join(", ")),
                        ],
                    );
                return self.rules.validation(op_name, &[e]);
            }
        }
        let observed = self
            .rules
            .get("operands.observed")
            .and_then(|o| o.get(format!("{ty}/{operand}")))
            .cloned();
        let check = self
            .rules
            .get("operands.value_checks")
            .and_then(|o| o.get(format!("{ty}/{operand}")))
            .cloned();
        if observed.is_none() && check.is_none() {
            return unsupported("operand-not-observed", format!("{ty}/{operand}"));
        }
        let vk = kind_of_value(value);
        let invalid = |me: &mut Self, expected: &str| -> Res<()> {
            let e = me
                .view_entry("viewFilter", verb, row_uid.clone(), Some(view), None)
                .error_with(
                    "view-filter.value-invalid",
                    vec![
                        ("value", value.to_string()),
                        ("operand", operand.to_string()),
                        ("type", ty.clone()),
                        ("expected", expected.to_string()),
                    ],
                );
            me.rules.validation(op_name, &[e])
        };
        if let Some(c) = check {
            let expected = c
                .get("expected")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let ok = match (c.get("validator").and_then(Value::as_str), value) {
                (Some("iso-date"), Value::String(s)) => match iso_date(s) {
                    Some(true) => true,
                    Some(false) => return invalid(self, &expected),
                    None => return unsupported("value-not-observed", "a string near an ISO date"),
                },
                (Some("number"), Value::Number(_)) => true,
                (Some("number"), Value::String(_)) => return invalid(self, &expected),
                (Some("array-of-options"), Value::Array(a)) => {
                    if a.iter().all(|x| {
                        x.as_str()
                            .is_some_and(|s| field.options.iter().any(|o| o == s))
                    }) {
                        true
                    } else {
                        return unsupported(
                            "value-not-observed",
                            "an array with a value that is no option",
                        );
                    }
                }
                (Some("array-of-options"), Value::String(_)) => return invalid(self, &expected),
                (Some("uuid-or-variable"), Value::String(s)) => {
                    if is_uuid(s) || (s.contains("{{") && s.contains("}}")) {
                        true
                    } else {
                        return invalid(self, &expected);
                    }
                }
                (Some("uuid-or-variable"), Value::Object(_)) => true,
                _ => false,
            };
            if !ok {
                return unsupported("value-not-observed", format!("{ty}/{operand} with a {vk}"));
            }
            return Ok(());
        }
        let accepted = observed
            .as_ref()
            .and_then(|o| o.get("accepted"))
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(vk)));
        if accepted {
            Ok(())
        } else {
            unsupported("value-not-observed", format!("{ty}/{operand} with a {vk}"))
        }
    }

    /// The errors of a filter that points out of its view: at a field of another object, at a group of another view. Each was recorded
    /// alone, so one beside another error of the filter is not served.
    #[allow(clippy::too_many_arguments)] // the facts of one check, passed as they are known at the two call sites
    fn check_filter_place(
        &mut self,
        verb: &'static str,
        view: &ViewRow,
        row_uid: Option<String>,
        field_changed: Option<&str>,
        group_changed: Option<&str>,
        operand_and_value: Res<()>,
    ) -> Res<()> {
        let foreign_field = field_changed
            .and_then(|f| self.meta.fields.get(f))
            .is_some_and(|f| f.object_metadata_id != view.object_metadata_id);
        let foreign_group = group_changed
            .and_then(|g| self.cur.view_filter_groups.iter().find(|x| x.id == g))
            .is_some_and(|g| g.view_id != view.id);
        let key = match (foreign_field, foreign_group) {
            (false, false) => return operand_and_value,
            (true, false) => "view-filter.other-object-field",
            (false, true) if verb == "create" => "view-filter.group-of-other-view",
            (false, true) => {
                return unsupported("not-observed", "a filter moved into another view's group")
            }
            (true, true) => return unsupported("not-observed", "two errors of one view filter"),
        };
        match operand_and_value {
            Ok(()) => {}
            Err(Stop::Unsupported(u)) => return Err(Stop::Unsupported(u)),
            Err(Stop::Refuse(_)) => {
                return unsupported("not-observed", "two errors of one view filter")
            }
        }
        let e = self
            .view_entry("viewFilter", verb, row_uid, None, None)
            .error(key);
        let op = if verb == "create" {
            "CreateViewFilter"
        } else {
            "UpdateViewFilter"
        };
        self.rules.validation(op, &[e])
    }

    fn create_view_filter(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        if let Some(id) = text(&input, "id") {
            if self.cur.id_taken(&id) {
                return unsupported("reference-database-error", "an id that exists");
            }
        }
        let vid = text(&input, "viewId").unwrap_or_default();
        let view = self.view_of(&vid, "viewId")?;
        self.guard_private(&view, "viewFilter", "create", None)?;
        self.guard_write(&view)?;
        let fid = text(&input, "fieldMetadataId").unwrap_or_default();
        let Some(field) = self.meta.fields.get(&fid).cloned() else {
            return self.relation_missing("fieldMetadataId");
        };
        if let Some(g) = text(&input, "viewFilterGroupId") {
            if !self.cur.view_filter_groups.iter().any(|x| x.id == g) {
                return self.relation_missing("viewFilterGroupId");
            }
        }
        let operand = match text(&input, "operand") {
            Some(o) => o,
            None => match self
                .rules
                .string(&format!("operands.default.{}", field.field_type))
            {
                Some(o) => o,
                None => {
                    return unsupported(
                        "operand-not-observed",
                        format!("no default operand for {}", field.field_type),
                    )
                }
            },
        };
        let value = input.get("value").cloned().unwrap_or(Value::Null);
        let uid = self.src.id();
        self.check_seen_keys(Kind::ViewFilter, &input)?;
        let target = text(&input, "relationTargetFieldMetadataId");
        let target_error = match target.as_deref() {
            Some(t) => self.filter_target_error(&fid, t)?,
            None => None,
        };
        let compared = target.as_deref().unwrap_or(&fid);
        let checked = self.check_filter(
            "create",
            &view,
            Some(uid.clone()),
            compared,
            &operand,
            &value,
        );
        let group = text(&input, "viewFilterGroupId");
        if target_error.is_some() && (group.is_some() || matches!(checked, Err(Stop::Refuse(_)))) {
            return unsupported("not-observed", "two errors of one view filter");
        }
        self.check_filter_place(
            "create",
            &view,
            Some(uid.clone()),
            Some(&fid),
            group.as_deref(),
            checked,
        )?;
        if let Some(key) = target_error {
            let e = self
                .view_entry("viewFilter", "create", Some(uid), None, None)
                .error(key);
            return self.rules.validation("CreateViewFilter", &[e]);
        }
        let now = self.src.now();
        let mut input = input;
        input.insert("operand".into(), json!(operand));
        input.insert("universalIdentifier".into(), json!(uid));
        let row = self.make_row(Kind::ViewFilter, &input, &now, &[])?;
        self.put(row.clone());
        let ev = self.created(&row);
        self.event(0, ev);
        self.finish("createViewFilter", row.to_value())
    }

    fn update_view_filter(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        let id = text(&input, "id").unwrap_or_default();
        let upd = obj(&Value::Object(input), "update")?.clone();
        let Some(row) = self.cur.view_filters.iter().find(|f| f.id == id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-filter.update", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a filter without its view");
        };
        self.guard_write(&view)?;
        for (k, v) in &upd {
            if v.is_null() && !self.rules.has_in_list("null_accepted.viewFilter", k) {
                return unsupported("reference-database-error", format!("{k}: null"));
            }
        }
        if let Some(g) = text(&upd, "viewFilterGroupId") {
            if !self.cur.view_filter_groups.iter().any(|x| x.id == g) {
                return self.relation_missing("viewFilterGroupId");
            }
        }
        let Ok(Row::ViewFilter(mut next)) = patched(&Row::ViewFilter(row.clone()), &upd) else {
            return unsupported("row-shape", "the patched filter");
        };
        if next == row {
            return self.finish("updateViewFilter", Row::ViewFilter(row).to_value());
        }
        self.check_seen_keys(Kind::ViewFilter, &upd)?;
        let target_changed =
            next.relation_target_field_metadata_id != row.relation_target_field_metadata_id;
        if let Some(t) = next.relation_target_field_metadata_id.clone() {
            if self
                .filter_target_error(&next.field_metadata_id, &t)?
                .is_some()
            {
                return unsupported("not-observed", "a wrong relation target on update");
            }
        }
        let mut checked = Ok(());
        if upd.contains_key("operand")
            || upd.contains_key("value")
            || upd.contains_key("fieldMetadataId")
            || target_changed
        {
            let (f, o, v) = (
                next.relation_target_field_metadata_id
                    .clone()
                    .unwrap_or_else(|| next.field_metadata_id.clone()),
                next.operand.clone(),
                next.value.clone(),
            );
            checked = self.check_filter(
                "update",
                &view,
                row.universal_identifier.clone(),
                &f,
                &o,
                &v,
            );
        }
        let field_changed = (next.field_metadata_id != row.field_metadata_id)
            .then(|| next.field_metadata_id.clone());
        let group_changed = (next.view_filter_group_id != row.view_filter_group_id)
            .then(|| next.view_filter_group_id.clone())
            .flatten();
        self.check_filter_place(
            "update",
            &view,
            row.universal_identifier.clone(),
            field_changed.as_deref(),
            group_changed.as_deref(),
            checked,
        )?;
        next.updated_at = Some(self.src.now());
        let (before, after) = (Row::ViewFilter(row), Row::ViewFilter(next));
        self.put(after.clone());
        let ev = self.updated(&before, &after);
        self.event(0, ev);
        let moves = if target_changed {
            "updateViewFilter:relation-target"
        } else {
            "updateViewFilter"
        };
        self.finish(moves, after.to_value())
    }

    /// What is wrong with the related field a filter compares. A filter may also go through a one-to-many relation, and the values of a
    /// SELECT are checked against its options: neither is recorded.
    fn filter_target_error(&self, field: &str, target: &str) -> Res<Option<&'static str>> {
        if !self.meta.fields.contains_key(target) {
            return self.relation_missing("relationTargetFieldMetadataId");
        }
        let type_of = |id: &str| self.meta.fields.get(id).map(|f| f.field_type.as_str());
        if matches!(type_of(target), Some("SELECT" | "MULTI_SELECT")) {
            return unsupported(
                "not-observed",
                "a filter on an option of the related record",
            );
        }
        match self.target_error(field, target)? {
            None => Ok(None),
            Some(TargetError::OtherObject) => Ok(Some("view-filter.target-other-object")),
            Some(TargetError::NotManyToOne) if type_of(field) == Some("RELATION") => unsupported(
                "not-observed",
                "a filter through a relation that is not many-to-one",
            ),
            Some(TargetError::NotManyToOne) => Ok(Some("view-filter.target-no-relation")),
        }
    }

    fn destroy_view_filter(&mut self, args: &M) -> Res<Effects> {
        let input = obj(&Value::Object(args.clone()), "input")?.clone();
        let id = text(&input, "id").unwrap_or_default();
        let Some(row) = self.cur.view_filters.iter().find(|f| f.id == id).cloned() else {
            return if self.has_flag() {
                self.rules.refuse("not-found.view-filter.destroy", &[])
            } else {
                unsupported("guest-and-no-view", "")
            };
        };
        let Some(view) = self.cur.view(&row.view_id).cloned() else {
            return unsupported("row-shape", "a filter without its view");
        };
        self.guard_write(&view)?;
        let row = Row::ViewFilter(row);
        self.remove(Kind::ViewFilter, &id);
        let ev = self.deleted(&row);
        self.event(0, ev);
        let answer = row.to_value();
        self.finish("destroyViewFilter", answer)
    }

    // ---- groups --------------------------------------------------------------------------------------------------------------------
    fn create_view_groups(&mut self, args: &M) -> Res<Effects> {
        let Some(Value::Array(inputs)) = args.get("inputs") else {
            return unsupported("row-shape", "inputs");
        };
        let now = self.src.now();
        let mut rows = Vec::new();
        for i in inputs {
            let Value::Object(input) = i else {
                return unsupported("row-shape", "an input");
            };
            if let Some(id) = text(input, "id") {
                if self.cur.id_taken(&id) {
                    return unsupported("reference-database-error", "an id that exists");
                }
            }
            let vid = text(input, "viewId").unwrap_or_default();
            // an unknown view is answered as a view that is not grouped (doc 14 2.5)
            let view = match self.cur.view(&vid) {
                Some(v) => v.clone(),
                None if !self.has_flag() => return unsupported("guest-and-no-view", ""),
                None => return self.rules.refuse("bad-input.not-grouped", &[]),
            };
            self.guard_write(&view)?;
            if view.main_group_by_field_metadata_id.is_none() {
                return self.rules.refuse("bad-input.not-grouped", &[]);
            }
            if input.get("isVisible").is_some_and(Value::is_null)
                || input.get("position").is_some_and(Value::is_null)
            {
                return unsupported(
                    "reference-database-error",
                    "null in a column that is not null",
                );
            }
            rows.push(self.make_row(Kind::ViewGroup, input, &now, &[])?);
        }
        let mut answer = Vec::new();
        for row in rows {
            self.put(row.clone());
            let ev = self.created(&row);
            self.event(0, ev);
            answer.push(row.to_value());
        }
        self.finish("createManyViewGroups", Value::Array(answer))
    }

    fn update_view_groups(&mut self, args: &M) -> Res<Effects> {
        let Some(Value::Array(inputs)) = args.get("inputs") else {
            return unsupported("row-shape", "inputs");
        };
        let mut staged: Vec<(Row, Row)> = Vec::new();
        let mut answer: Vec<Row> = Vec::new();
        let now = self.src.now();
        for i in inputs {
            let Value::Object(input) = i else {
                return unsupported("row-shape", "an input");
            };
            let id = text(input, "id").unwrap_or_default();
            if answer.iter().any(|r| r.id() == id) {
                return unsupported("not-observed", "the same view group twice in one batch");
            }
            let Some(row) = self.cur.view_groups.iter().find(|g| g.id == id).cloned() else {
                return if self.has_flag() {
                    self.rules.refuse("not-found.view-group.update", &[])
                } else {
                    unsupported("guest-and-no-view", "")
                };
            };
            let Some(view) = self.cur.view(&row.view_id).cloned() else {
                return unsupported("row-shape", "a group without its view");
            };
            self.guard_write(&view)?;
            let upd = obj(i, "update")?;
            if upd.contains_key("fieldMetadataId") {
                return unsupported(
                    "not-observed",
                    "fieldMetadataId of a view group (the flat row has no such key)",
                );
            }
            for (k, v) in upd {
                if v.is_null() {
                    return unsupported("reference-database-error", format!("{k}: null"));
                }
            }
            let Ok(Row::ViewGroup(mut next)) = patched(&Row::ViewGroup(row.clone()), upd) else {
                return unsupported("row-shape", "the patched group");
            };
            if next != row {
                next.updated_at = Some(now.clone());
                staged.push((Row::ViewGroup(row), Row::ViewGroup(next.clone())));
            }
            answer.push(Row::ViewGroup(next));
        }
        for (before, after) in staged {
            self.put(after.clone());
            let ev = self.updated(&before, &after);
            self.event(0, ev);
        }
        let json = answer.iter().map(Row::to_value).collect();
        self.finish("updateManyViewGroups", Value::Array(json))
    }
}

/// `Some(true)`: an ISO date or date time; `Some(false)`: nothing like one; `None`: close enough to one that the reference's answer
/// is not known.
fn iso_date(s: &str) -> Option<bool> {
    let b = s.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| r.clone().all(|i| b.get(i).is_some_and(u8::is_ascii_digit));
    if !(digits(0..4) && b.get(4) == Some(&b'-')) {
        return Some(false);
    }
    let date_ok = digits(5..7) && b.get(7) == Some(&b'-') && digits(8..10);
    if !date_ok {
        return None;
    }
    let (m, d) = (
        s.get(5..7)?.parse::<u32>().ok()?,
        s.get(8..10)?.parse::<u32>().ok()?,
    );
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    if s.len() == 10 {
        return Some(true);
    }
    if b.get(10) == Some(&b'T')
        && digits(11..13)
        && b.get(13) == Some(&b':')
        && digits(14..16)
        && (s.ends_with('Z') || s.len() == 16 || s.len() >= 19)
    {
        return Some(true);
    }
    None
}

fn replace<T: Clone>(list: &mut Vec<T>, row: T, id: impl Fn(&T) -> &String) {
    let key = id(&row).clone();
    match list.iter_mut().find(|x| *id(x) == key) {
        Some(slot) => *slot = row,
        None => list.push(row),
    }
}

/// Everything that belongs to a view (not the view).
struct ViewKids {
    fields: Vec<String>,
    filters: Vec<String>,
    groups_f: Vec<String>,
    sorts: Vec<String>,
    groups: Vec<String>,
    field_groups: Vec<String>,
}

impl ViewKids {
    fn of(s: &Stored, id: &str) -> ViewKids {
        let pick = |v: Vec<(&String, &String)>| {
            v.into_iter()
                .filter(|(_, vid)| *vid == id)
                .map(|(i, _)| i.clone())
                .collect::<Vec<_>>()
        };
        ViewKids {
            fields: pick(s.view_fields.iter().map(|r| (&r.id, &r.view_id)).collect()),
            filters: pick(s.view_filters.iter().map(|r| (&r.id, &r.view_id)).collect()),
            groups_f: pick(
                s.view_filter_groups
                    .iter()
                    .map(|r| (&r.id, &r.view_id))
                    .collect(),
            ),
            sorts: pick(s.view_sorts.iter().map(|r| (&r.id, &r.view_id)).collect()),
            groups: pick(s.view_groups.iter().map(|r| (&r.id, &r.view_id)).collect()),
            field_groups: pick(
                s.view_field_groups
                    .iter()
                    .map(|r| (&r.id, &r.view_id))
                    .collect(),
            ),
        }
    }

    fn ids(&self) -> Vec<(Kind, String)> {
        let mut out = Vec::new();
        for (k, l) in [
            (Kind::ViewField, &self.fields),
            (Kind::ViewFilter, &self.filters),
            (Kind::ViewFilterGroup, &self.groups_f),
            (Kind::ViewSort, &self.sorts),
            (Kind::ViewGroup, &self.groups),
            (Kind::ViewFieldGroup, &self.field_groups),
        ] {
            for i in l {
                out.push((k, i.clone()));
            }
        }
        out
    }
}

#[allow(dead_code)]
fn _unused(_: ViewGroupRow, _: Stop) {}

/// The `value` of a filter in an answer is a jsonb column: its object keys come back by length, then bytes (the event carries it as sent).
fn jsonb_filter_values(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if m.contains_key("operand") {
                if let Some(x) = m.get_mut("value") {
                    *x = crate::rows::jsonb_order(std::mem::take(x));
                }
            }
            for x in m.values_mut() {
                jsonb_filter_values(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(jsonb_filter_values),
        _ => {}
    }
}
