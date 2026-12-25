//! Navigation menu items (WP-075): the rule, pure, beside the rule of the views.
//!
//! It is a module of this crate and not a crate of its own because it gives the same effects, events and refusals and reads its words
//! the same way: `compat/navigation-rules.json`, derived by `corpus/tools/derive-navigation-rules.mjs` from the recordings of
//! `contract/v2.74.0/navigation-writes/`. What those recordings say in words is `docs/upstream/23-navigation-writes-observed.md`.
//!
//! The rule sees all items of the workspace, those of other users included: the places, the default position and the cascade of a
//! delete depend on them. `targetRecordIdentifier` is not here: it is read from the records, by whoever sends the answer.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde_json::{json, Map, Value};

use crate::address::{link, Link};
use crate::coerce;
use crate::condition::{self, Condition};
use crate::rows::{jsonb_order, Kind, NavigationMenuItemRow, Row, ROWS_RELEASE};
use crate::rules::{unsupported, Refusal, Res, Rules, Stop};
use crate::{Caller, CallerKind, Context, Effects, Event, Mutation, Outcome, Source};

type M = Map<String, Value>;
type Item = NavigationMenuItemRow;

/// The four mutations of the frontend.
pub const MUTATIONS: [&str; 4] = [
    "createManyNavigationMenuItems",
    "updateManyNavigationMenuItems",
    "deleteManyNavigationMenuItems",
    "resetNavigationMenuHomeToDefault",
];

/// The data file of this rule.
pub fn rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    R.get_or_init(|| {
        Rules::from_json(include_str!("../../../compat/navigation-rules.json"))
            .unwrap_or_else(|_| Rules::none())
    })
}

/// What the rule needs to see of the workspace.
#[derive(Clone, Debug, Default)]
pub struct Stored {
    /// Every item, of every owner, in the order the state holds them.
    pub items: Vec<Item>,
    pub objects: BTreeSet<String>,
    pub views: BTreeSet<String>,
    /// The page layouts with their types.
    pub page_layouts: BTreeMap<String, String>,
    /// `None`: the state does not hold them, and an item that names one is refused by name.
    pub channels: Option<BTreeSet<String>>,
    pub workflows: Option<BTreeSet<String>>,
    pub agents: Option<BTreeSet<String>>,
}

pub fn apply(
    rules: &Rules,
    caller: &Caller,
    context: &Context,
    stored: &Stored,
    mutation: Mutation<'_>,
    source: &mut dyn Source,
) -> Outcome {
    match run(rules, caller, context, stored, mutation, source) {
        Ok(e) => Outcome::Effects(e),
        Err(Stop::Refuse(r)) => Outcome::Refusal(r),
        Err(Stop::Unsupported(u)) => Outcome::Unsupported(u),
    }
}

/// What the deletion of records does: the items that point at them go, whoever they belong to (one that names a view too stays).
pub fn records_deleted(
    rules: &Rules,
    context: &Context,
    stored: &Stored,
    records: &BTreeSet<String>,
    source: &mut dyn Source,
) -> Outcome {
    let nobody = Caller {
        kind: CallerKind::Key,
        user_workspace_id: None,
        flags: BTreeSet::new(),
    };
    let deleted: Vec<Item> = stored
        .items
        .iter()
        .filter(|i| i.view_id.is_none())
        .filter(|i| {
            i.target_record_id
                .as_ref()
                .is_some_and(|r| records.contains(r))
        })
        .cloned()
        .collect();
    let mut run = Run {
        rules,
        caller: &nobody,
        cx: context,
        stored,
        src: source,
        op: "",
        items: stored.items.clone(),
    };
    match run.finish("delete", Vec::new(), deleted, Vec::new()) {
        Ok(e) => Outcome::Effects(e),
        Err(Stop::Refuse(r)) => Outcome::Refusal(r),
        Err(Stop::Unsupported(u)) => Outcome::Unsupported(u),
    }
}

/// An item as the reads of the reference give it (overrides applied) in its stored form. The reads do not show `overrides`; what they
/// allow to say: an item of an application is hidden, and a standard item restricted, by nothing but an override.
pub fn stored_form(rules: &Rules, application_id: &str, mut row: Item) -> Item {
    if row.overrides.is_some() || row.application_id.as_deref() == Some(application_id) {
        return row;
    }
    let mut entry = M::new();
    if !row.is_active {
        row.is_active = true;
        entry.insert("isActive".into(), json!(false));
    }
    if definition(rules, &row).is_some() {
        if let Some(c) = row.conditional_availability.take() {
            entry.insert("conditionalAvailability".into(), c);
        }
    }
    if !entry.is_empty() {
        row.overrides = Some(jsonb_order(json!({ application_id: entry })));
    }
    row
}

/// What of a frame the streams of a user are sent: the events of items of the workspace and of its own.
pub fn frame_for(frame: &[Event], user_workspace_id: Option<&str>) -> Vec<Event> {
    let owner = |e: &Event| {
        if e.kind != Kind::NavigationMenuItem {
            return None;
        }
        let row = e.after.as_ref().or(e.before.as_ref())?;
        row.get("userWorkspaceId")?.as_str().map(str::to_owned)
    };
    frame
        .iter()
        .filter(|e| owner(e).is_none_or(|o| Some(o.as_str()) == user_workspace_id))
        .cloned()
        .collect()
}

/// The object and the record whose identifier the `after` of an event carries.
pub fn target_of(event: &Event) -> Option<(String, String)> {
    let row = event.after.as_ref()?;
    let id = |k: &str| row.get(k).and_then(Value::as_str).map(str::to_owned);
    Some((id("targetObjectMetadataId")?, id("targetRecordId")?))
}

fn definition<'r>(rules: &'r Rules, row: &Item) -> Option<&'r Value> {
    rules
        .get("standard")?
        .get(row.universal_identifier.as_deref()?)
}

struct Run<'a> {
    rules: &'a Rules,
    caller: &'a Caller,
    cx: &'a Context,
    stored: &'a Stored,
    src: &'a mut dyn Source,
    op: &'a str,
    /// The items as the write has made them so far.
    items: Vec<Item>,
}

/// One event to be: the item before and after, both in their stored form.
struct Change {
    before: Option<Item>,
    after: Option<Item>,
}

fn run(
    rules: &Rules,
    caller: &Caller,
    cx: &Context,
    stored: &Stored,
    m: Mutation<'_>,
    src: &mut dyn Source,
) -> Res<Effects> {
    let recorded_on = rules.string("reference").unwrap_or_default();
    if recorded_on != format!("Twenty {ROWS_RELEASE}") {
        return unsupported(
            "release-not-recorded",
            format!("{}: the rule's recordings are of \"{recorded_on}\"", m.name),
        );
    }
    let args = coerce::arguments(rules, m.name, m.variables).map_err(|stop| {
        // each fault is an error of its own in the answer, and only answers with one are recorded
        if matches!(stop, Stop::Refuse(_)) && coerce::faults(rules, m.name, m.variables) != 1 {
            return Stop::Unsupported(crate::Unsupported {
                code: "not-observed",
                detail: "several faults in the variables".into(),
            });
        }
        stop
    })?;
    let mut r = Run {
        rules,
        caller,
        cx,
        stored,
        src,
        op: m.name,
        items: stored.items.clone(),
    };
    match m.name {
        "createManyNavigationMenuItems" => r.create(objects(&args, "inputs")?),
        "updateManyNavigationMenuItems" => r.update(objects(&args, "inputs")?),
        "deleteManyNavigationMenuItems" => {
            let ids = args.get("ids").and_then(Value::as_array);
            r.delete(
                ids.into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
            )
        }
        "resetNavigationMenuHomeToDefault" => r.reset(),
        other => unsupported("mutation-not-served", other),
    }
}

fn objects(args: &M, key: &str) -> Res<Vec<M>> {
    let list = args.get(key).and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .map(|v| match v {
            Value::Object(m) => Ok(m.clone()),
            _ => unsupported("row-shape", format!("{key}: not a list of objects")),
        })
        .collect()
}

fn text(m: &M, key: &str) -> Option<String> {
    m.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// An id as the client makes it. Capitals and other versions pass the UUID type and meet rules that are not recorded.
fn check_id(id: &str) -> Res<()> {
    let b = id.as_bytes();
    let settled = b.len() == 36
        && !b.iter().any(u8::is_ascii_uppercase)
        && (b'1'..=b'8').contains(&b[14])
        && matches!(b[19], b'8' | b'9' | b'a' | b'b');
    if settled {
        return Ok(());
    }
    unsupported("value-not-observed", format!("the id {id}"))
}

fn same_owner(a: &Item, b: &Item) -> bool {
    a.user_workspace_id == b.user_workspace_id
}

const TAB: &str = "TAB";
const SECTION: &str = "SECTION";
const FOLDER: &str = "FOLDER";
const CONTAINERS: [&str; 3] = [TAB, SECTION, FOLDER];

/// The errors of one item, in order.
struct Entry {
    verb: &'static str,
    id: String,
    /// The name and the type, or `None` for the two checks whose entries name the item alone and have no status.
    named: Option<(Option<String>, String)>,
    errors: Vec<Value>,
}

/// The items a chain of parents goes through, the nearest first; it stops at a circle.
fn ancestors<'i>(items: &'i [Item], start: Option<&str>) -> Vec<&'i Item> {
    let mut found: Vec<&Item> = Vec::new();
    let mut next = start.map(str::to_owned);
    while let Some(row) = next.and_then(|id| items.iter().find(|i| i.id == id)) {
        if found.iter().any(|f| f.id == row.id) {
            break;
        }
        found.push(row);
        next = row.parent_id.clone();
    }
    found
}

impl Run<'_> {
    fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    fn is_foreign(&self, row: &Item) -> bool {
        row.application_id.as_deref() != Some(self.cx.application_id.as_str())
    }

    // ---- who --------------------------------------------------------------------------------------------------------------------

    fn check_flag(&self) -> Res<()> {
        let flag = self.rules.string("flag").unwrap_or_default();
        if self.caller.flags.contains(&flag) {
            return Ok(());
        }
        self.rules.refuse("forbidden", &[])
    }

    fn check_owner(&self, verb: &str, row: &Item) -> Res<()> {
        let Some(owner) = &row.user_workspace_id else {
            return self.check_flag();
        };
        if self.caller.kind == CallerKind::Key {
            return self.rules.refuse(&format!("key.{verb}"), &[]);
        }
        if self.caller.user_workspace_id.as_ref() != Some(owner) {
            return self.rules.refuse(&format!("not-own.{verb}"), &[]);
        }
        Ok(())
    }

    // ---- create -----------------------------------------------------------------------------------------------------------------

    fn create(&mut self, inputs: Vec<M>) -> Res<Effects> {
        let inputs = inputs
            .into_iter()
            .map(|i| self.parent_alias(i))
            .collect::<Res<Vec<M>>>()?;
        for input in &inputs {
            if text(input, "userWorkspaceId").is_none() {
                self.check_flag()?;
            } else if self.caller.kind == CallerKind::Key {
                return self.rules.refuse("key.create", &[]);
            }
        }
        let rank = |i: &M| {
            let of = text(i, "type").unwrap_or_default();
            CONTAINERS
                .iter()
                .position(|c| *c == of)
                .unwrap_or(CONTAINERS.len())
        };
        let mut order: Vec<usize> = (0..inputs.len()).collect();
        order.sort_by_key(|i| rank(&inputs[*i]));
        let now = self.src.now();
        let mut made: Vec<(usize, Item)> = Vec::new();
        for index in order {
            let row = self.made(&inputs[index], &now)?;
            self.items.push(row.clone());
            made.push((index, row));
        }

        // the checks see the items that passed them, not the ones that did not
        let mut passed = self.stored.items.clone();
        let mut entries = Vec::new();
        for (_, row) in &made {
            let mut errors = self.type_errors(row)?;
            errors.extend(self.condition_errors(row)?);
            if row.parent_id.is_some() {
                errors.extend(self.parent_errors(row, &passed)?);
            }
            if errors.is_empty() {
                passed.push(row.clone());
            } else {
                entries.push(Entry {
                    verb: "create",
                    id: row.id.clone(),
                    named: Some((row.name.clone(), row.item_type.clone())),
                    errors,
                });
            }
        }
        self.page_errors(
            "create",
            made.iter()
                .map(|(_, r)| r)
                .filter(|r| passed.iter().any(|p| p.id == r.id)),
            &mut entries,
        )?;
        self.refuse_entries(&entries)?;
        made.sort_by_key(|(index, _)| *index);
        let answer = made.iter().map(|(_, r)| r.answer()).collect();
        let created = self.items[self.stored.items.len()..]
            .iter()
            .map(|r| Change {
                before: None,
                after: Some(r.clone()),
            })
            .collect();
        self.finish("create", created, Vec::new(), answer)
    }

    /// `folderId` is the old name of `parentId`.
    fn parent_alias(&self, mut input: M) -> Res<M> {
        if let Some(folder) = input.shift_remove("folderId") {
            if input.get("parentId").is_some_and(|p| *p != folder) {
                return self.rules.refuse("parent-mismatch", &[]);
            }
            input.insert("parentId".into(), folder);
        }
        Ok(input)
    }

    fn made(&mut self, input: &M, now: &str) -> Res<Item> {
        let owner = text(input, "userWorkspaceId").and(self.caller.user_workspace_id.clone());
        if let (Some(a), Some(b)) = (input.get("inboxChannelId"), input.get("agentChatChannelId")) {
            if a != b {
                return self.rules.refuse("channel-mismatch", &[]);
            }
        }
        let channel = text(input, "inboxChannelId").or_else(|| text(input, "agentChatChannelId"));
        let parent_id = text(input, "parentId");
        let position = input
            .get("position")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| {
                self.items
                    .iter()
                    .filter(|i| i.user_workspace_id == owner && i.parent_id == parent_id)
                    .fold(0.0, |max, i| f64::max(max, i.position))
                    + 1.0
            });
        for key in ["id", "targetRecordId"] {
            if let Some(id) = text(input, key) {
                check_id(&id)?;
            }
        }
        let stored = self.stored;
        self.lookup(input, "targetObjectMetadataId", |id| {
            Some(stored.objects.contains(id))
        })?;
        self.lookup(input, "parentId", |id| {
            Some(self.items.iter().any(|i| i.id == id))
        })?;
        self.lookup(input, "viewId", |id| Some(stored.views.contains(id)))?;
        self.lookup(input, "pageLayoutId", |id| {
            Some(stored.page_layouts.contains_key(id))
        })?;
        for key in ["inboxChannelId", "agentChatChannelId"] {
            self.lookup(input, key, |id| {
                Some(stored.channels.as_ref()?.contains(id))
            })?;
        }
        self.lookup(input, "workflowId", |id| {
            Some(stored.workflows.as_ref()?.contains(id))
        })?;
        self.lookup(input, "agentId", |id| {
            Some(stored.agents.as_ref()?.contains(id))
        })?;
        let id = text(input, "id").unwrap_or_else(|| self.src.id());
        if self.item(&id).is_some() {
            return self.rules.refuse("taken", &[("id", &id)]);
        }
        let item_type = match text(input, "type").unwrap_or_default().as_str() {
            "INBOX_CHANNEL" => "AGENT_CHAT_CHANNEL".to_owned(),
            other => other.to_owned(),
        };
        Ok(Item {
            item_type,
            position,
            parent_id,
            name: text(input, "name"),
            link: text(input, "link"),
            native_page_key: text(input, "nativePageKey"),
            built_in_section_key: text(input, "builtInSectionKey"),
            visible_item_limit: input.get("visibleItemLimit").and_then(Value::as_i64),
            conditional_availability: input
                .get("conditionalAvailability")
                .filter(|v| !v.is_null())
                .cloned(),
            icon: text(input, "icon"),
            color: text(input, "color"),
            created_at: Some(now.to_owned()),
            updated_at: Some(now.to_owned()),
            view_id: text(input, "viewId"),
            user_workspace_id: owner,
            target_record_id: text(input, "targetRecordId"),
            target_object_metadata_id: text(input, "targetObjectMetadataId"),
            page_layout_id: text(input, "pageLayoutId"),
            agent_chat_channel_id: channel,
            workflow_id: text(input, "workflowId"),
            agent_id: text(input, "agentId"),
            is_active: true,
            workspace_id: Some(self.cx.workspace_id.clone()),
            application_id: Some(self.cx.application_id.clone()),
            universal_identifier: Some(id.clone()),
            id,
            overrides: None,
        })
    }

    fn lookup(&self, input: &M, arg: &str, known: impl Fn(&str) -> Option<bool>) -> Res<()> {
        let Some(id) = text(input, arg) else {
            return Ok(());
        };
        check_id(&id)?;
        match (known(&id), self.rules.string(&format!("relations.{arg}"))) {
            (Some(true), _) => Ok(()),
            (Some(false), Some(entity)) => self
                .rules
                .refuse("relation", &[("arg", arg), ("entity", &entity)]),
            _ => unsupported("lookup-not-recorded", format!("{}/{arg}", self.op)),
        }
    }

    // ---- update -----------------------------------------------------------------------------------------------------------------

    fn update(&mut self, inputs: Vec<M>) -> Res<Effects> {
        let mut updates = Vec::new();
        for input in &inputs {
            let (Some(id), Some(Value::Object(update))) = (text(input, "id"), input.get("update"))
            else {
                return unsupported("row-shape", "an update without an id or a record");
            };
            updates.push((id, self.parent_alias(update.clone())?));
        }
        let now = self.src.now();
        let mut wanted: Vec<Item> = Vec::new();
        for (id, update) in &updates {
            check_id(id)?;
            let Some(row) = self.item(id).cloned() else {
                return self.rules.refuse("not-found", &[]);
            };
            self.check_owner("update", &row)?;
            wanted.push(self.updated(row, update)?);
        }
        for (n, row) in wanted.iter().enumerate() {
            if wanted[..n].iter().any(|w| w.id == row.id) {
                return self.rules.refuse("twice", &[("id", &row.id)]);
            }
        }

        let mut changes = Vec::new();
        let mut entries = Vec::new();
        for row in wanted {
            let Some(before) = self.item(&row.id).cloned() else {
                continue;
            };
            let page_changed = before.page_layout_id != row.page_layout_id;
            if changed(&before, &row).is_empty() && !page_changed {
                continue;
            }
            let mut errors = self.type_errors(&row)?;
            if before.effective().conditional_availability
                != row.effective().conditional_availability
            {
                errors.extend(self.condition_errors(&row)?);
            }
            if row.parent_id.is_some() && before.parent_id != row.parent_id {
                errors.extend(self.parent_errors(&row, &self.items)?);
            }
            if errors.is_empty() && !page_changed {
                let mut after = row;
                after.updated_at = Some(now.clone());
                self.put(after.clone());
                changes.push(Change {
                    before: Some(before),
                    after: Some(after),
                });
                continue;
            }
            if page_changed && !errors.is_empty() {
                return unsupported("not-observed", "another page beside other errors");
            }
            let named = (!page_changed).then(|| {
                (
                    row.name.clone().or_else(|| before.name.clone()),
                    row.item_type.clone(),
                )
            });
            if page_changed {
                errors.push(self.error(
                    "not-updatable",
                    &[("property", "pageLayoutUniversalIdentifier")],
                )?);
            }
            entries.push(Entry {
                verb: "update",
                id: row.universal_identifier.clone().unwrap_or(row.id.clone()),
                named,
                errors,
            });
        }
        self.page_errors(
            "update",
            changes.iter().filter_map(|c| c.after.as_ref()),
            &mut entries,
        )?;
        self.refuse_entries(&entries)?;
        let answer = updates
            .iter()
            .filter_map(|(id, _)| self.item(id).map(Item::answer))
            .collect();
        self.finish("update", changes, Vec::new(), answer)
    }

    fn updated(&self, mut row: Item, update: &M) -> Res<Item> {
        for (key, value) in update {
            match key.as_str() {
                "position" => match value.as_f64() {
                    Some(p) => row.position = p,
                    None => {
                        return unsupported("reference-database-error", "a position of null");
                    }
                },
                "parentId" => row.parent_id = value.as_str().map(str::to_owned),
                "name" => row.name = value.as_str().map(str::to_owned),
                "link" => row.link = value.as_str().map(str::to_owned),
                "icon" => row.icon = value.as_str().map(str::to_owned),
                "color" => row.color = value.as_str().map(str::to_owned),
                "pageLayoutId" => row.page_layout_id = value.as_str().map(str::to_owned),
                "visibleItemLimit" => row.visible_item_limit = value.as_i64(),
                "conditionalAvailability" | "isActive" => {}
                other => return unsupported("not-observed", format!("a new {other}")),
            }
        }
        if let Some(condition) = update.get("conditionalAvailability") {
            if self.is_foreign(&row) {
                self.override_with(&mut row, "conditionalAvailability", condition)?;
            } else {
                row.conditional_availability = (!condition.is_null()).then(|| condition.clone());
            }
        }
        if let Some(active) = update.get("isActive").and_then(Value::as_bool) {
            if !self.is_foreign(&row) {
                return self.rules.refuse("not-hidable", &[]);
            }
            self.override_with(&mut row, "isActive", &json!(active))?;
        }
        self.lookup(update, "parentId", |id| Some(self.item(id).is_some()))?;
        self.lookup(update, "pageLayoutId", |id| {
            Some(self.stored.page_layouts.contains_key(id))
        })?;
        Ok(row)
    }

    /// Writes a property of an item of an application where the workspace's changes are; one equal to the column is taken out again.
    fn override_with(&self, row: &mut Item, property: &str, value: &Value) -> Res<()> {
        self.check_overrides(row)?;
        let base = match property {
            "isActive" => json!(row.is_active),
            _ => row.conditional_availability.clone().unwrap_or(Value::Null),
        };
        let author = &self.cx.application_id;
        let mut all = match row.overrides.take() {
            Some(Value::Object(m)) => m,
            _ => M::new(),
        };
        let mut entry = match all.shift_remove(author) {
            Some(Value::Object(m)) => m,
            _ => M::new(),
        };
        if *value == base {
            entry.shift_remove(property);
        } else {
            entry.insert(property.to_owned(), value.clone());
        }
        if !entry.is_empty() {
            all.insert(author.clone(), Value::Object(entry));
        }
        row.overrides = (!all.is_empty()).then_some(Value::Object(all));
        Ok(())
    }

    /// An import cannot tell whether the condition of an item of an installed application is the application's or the workspace's.
    fn check_overrides(&self, row: &Item) -> Res<()> {
        if row.conditional_availability.is_some() {
            return unsupported(
                "not-observed",
                format!(
                    "the item {} of an application has a condition whose author the import does not show",
                    row.id
                ),
            );
        }
        Ok(())
    }

    // ---- delete -----------------------------------------------------------------------------------------------------------------

    fn delete(&mut self, ids: Vec<String>) -> Res<Effects> {
        let mut roots: Vec<Item> = Vec::new();
        for id in ids {
            if roots.iter().any(|r| r.id == id) {
                continue;
            }
            check_id(&id)?;
            let Some(row) = self.item(&id).cloned() else {
                return self.rules.refuse("not-found", &[]);
            };
            self.check_owner("delete", &row)?;
            roots.push(row);
        }
        let now = self.src.now();
        let mut deleted: Vec<Item> = Vec::new();
        let mut hidden: Vec<Item> = Vec::new();
        let tops: Vec<Item> = roots
            .iter()
            .filter(|r| {
                !ancestors(&self.items, r.parent_id.as_deref())
                    .iter()
                    .any(|a| roots.iter().any(|other| other.id == a.id))
            })
            .cloned()
            .collect();
        for top in tops.iter().filter(|t| self.is_foreign(t)) {
            hidden.push(self.hidden(top, &now)?);
        }
        for top in tops.iter().filter(|t| !self.is_foreign(t)) {
            self.delete_tree(top, top, &now, &mut deleted, &mut hidden)?;
        }
        let answer = roots
            .iter()
            .map(|r| hidden.iter().find(|h| h.id == r.id).unwrap_or(r).answer())
            .collect();
        let changes = self.keep_changes(hidden);
        self.finish("delete", changes, deleted, answer)
    }

    fn hidden(&self, row: &Item, now: &str) -> Res<Item> {
        let mut row = row.clone();
        self.override_with(&mut row, "isActive", &json!(false))?;
        row.updated_at = Some(now.to_owned());
        Ok(row)
    }

    fn delete_tree(
        &self,
        row: &Item,
        top: &Item,
        now: &str,
        deleted: &mut Vec<Item>,
        hidden: &mut Vec<Item>,
    ) -> Res<()> {
        let children: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| i.parent_id.as_ref() == Some(&row.id) && same_owner(i, row))
            .collect();
        for child in children.iter().filter(|c| self.is_foreign(c)) {
            let mut child = self.hidden(child, now)?;
            child.parent_id = top.parent_id.clone();
            hidden.push(child);
        }
        for child in children.iter().filter(|c| !self.is_foreign(c)) {
            self.delete_tree(child, top, now, deleted, hidden)?;
        }
        deleted.push(row.clone());
        Ok(())
    }

    /// Puts the items that differ from the stored ones and gives their changes.
    fn keep_changes(&mut self, rows: Vec<Item>) -> Vec<Change> {
        let mut changes = Vec::new();
        for row in rows {
            let Some(before) = self.item(&row.id).cloned() else {
                continue;
            };
            if !changed(&before, &row).is_empty() {
                self.put(row.clone());
                changes.push(Change {
                    before: Some(before),
                    after: Some(row),
                });
            }
        }
        changes
    }

    // ---- reset ------------------------------------------------------------------------------------------------------------------

    fn reset(&mut self) -> Res<Effects> {
        self.check_flag()?;
        let now = self.src.now();
        let of_workspace: Vec<Item> = self
            .items
            .iter()
            .filter(|i| i.user_workspace_id.is_none())
            .cloned()
            .collect();
        let in_home = |items: &[Item], row: &Item| {
            row.item_type != TAB
                && !ancestors(items, row.parent_id.as_deref())
                    .iter()
                    .any(|a| a.item_type == TAB)
        };
        let mut reset = of_workspace.clone();
        // the order the reference finds its changes in is the order of its events
        let mut order: Vec<String> = Vec::new();
        let mut touch = |id: &str| {
            if !order.iter().any(|o| o == id) {
                order.push(id.to_owned());
            }
        };
        for row in of_workspace.iter().filter(|r| self.is_foreign(r)) {
            let Some(standard) = definition(self.rules, row) else {
                continue;
            };
            if !in_home(&of_workspace, row) && standard.get("home") != Some(&json!(true)) {
                continue;
            }
            let parent = match standard.get("parent").and_then(Value::as_str) {
                None => None,
                Some(uid) => {
                    let found = of_workspace
                        .iter()
                        .find(|i| i.universal_identifier.as_deref() == Some(uid));
                    let Some(found) = found else {
                        return unsupported("not-observed", "a standard item without its folder");
                    };
                    Some(found.id.clone())
                }
            };
            self.check_overrides(row)?;
            let of = |key: &str| standard.get(key).and_then(Value::as_str).map(str::to_owned);
            let next = Item {
                parent_id: parent,
                position: standard
                    .get("position")
                    .and_then(Value::as_f64)
                    .unwrap_or_default(),
                name: of("name"),
                icon: of("icon"),
                color: of("color"),
                visible_item_limit: standard.get("visibleItemLimit").and_then(Value::as_i64),
                is_active: true,
                overrides: None,
                ..row.clone()
            };
            touch(&row.id);
            put(&mut reset, next);
        }
        // what a standard folder would take along from a tab stays in the tab
        let pulled: Vec<Item> = of_workspace
            .iter()
            .filter(|row| {
                row.item_type != TAB
                    && !in_home(&of_workspace, row)
                    && definition(self.rules, row).is_none()
                    && reset
                        .iter()
                        .find(|r| r.id == row.id)
                        .is_some_and(|r| in_home(&reset, r))
            })
            .cloned()
            .collect();
        for row in &pulled {
            if pulled.iter().any(|p| Some(&p.id) == row.parent_id.as_ref()) {
                continue;
            }
            let tab = ancestors(&of_workspace, row.parent_id.as_deref())
                .into_iter()
                .find(|a| a.item_type == TAB);
            touch(&row.id);
            put(
                &mut reset,
                Item {
                    parent_id: tab.map(|t| t.id.clone()),
                    ..row.clone()
                },
            );
        }
        let gone: BTreeSet<String> = of_workspace
            .iter()
            .filter(|r| !self.is_foreign(r) && in_home(&of_workspace, r))
            .map(|r| r.id.clone())
            .collect();
        for row in reset.clone() {
            let below_gone = row.parent_id.as_ref().is_some_and(|p| gone.contains(p));
            if gone.contains(&row.id) || !below_gone {
                continue;
            }
            let left = ancestors(&reset, row.parent_id.as_deref())
                .into_iter()
                .find(|a| !gone.contains(&a.id))
                .map(|a| a.id.clone());
            touch(&row.id);
            put(
                &mut reset,
                Item {
                    parent_id: left,
                    ..row
                },
            );
        }
        for row in of_workspace.iter().filter(|r| self.is_foreign(r)) {
            if order.contains(&row.id) || row.effective().is_active || !in_home(&of_workspace, row)
            {
                continue;
            }
            self.check_overrides(row)?;
            order.push(row.id.clone());
            put(
                &mut reset,
                Item {
                    overrides: None,
                    is_active: true,
                    ..row.clone()
                },
            );
        }
        let changed_rows = order
            .iter()
            .filter_map(|id| reset.iter().find(|r| r.id == *id).cloned())
            .map(|r| Item {
                updated_at: Some(now.clone()),
                ..r
            })
            .collect();
        let changes = self.keep_changes(changed_rows);
        let mut deleted: Vec<(usize, Item)> = of_workspace
            .iter()
            .filter(|r| gone.contains(&r.id))
            .map(|r| {
                let depth = ancestors(&of_workspace, r.parent_id.as_deref()).len();
                (depth, r.clone())
            })
            .collect();
        deleted.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
        let deleted: Vec<Item> = deleted.into_iter().map(|(_, r)| r).collect();
        let mut left: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| i.user_workspace_id.is_none() && !gone.contains(&i.id))
            .collect();
        left.sort_by(|a, b| a.position.total_cmp(&b.position));
        let answer = left.into_iter().map(Item::answer).collect();
        self.finish("delete", changes, deleted, answer)
    }

    // ---- the checks -------------------------------------------------------------------------------------------------------------

    fn error(&self, key: &str, params: &[(&str, &str)]) -> Res<Value> {
        let Some(e) = self
            .rules
            .get("inner_errors")
            .and_then(|errors| errors.get(key))
        else {
            return unsupported("not-observed", format!("no recorded error {key}"));
        };
        let fill = |k: &str| {
            let mut s = e
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            for (name, value) in params {
                s = s.replace(&format!("{{{name}}}"), value);
            }
            s
        };
        Ok(
            json!({"code": e.get("code"), "message": fill("message"), "userFriendlyMessage": fill("userFriendlyMessage")}),
        )
    }

    fn type_errors(&self, row: &Item) -> Res<Vec<Value>> {
        let one = |key: &str| Ok(vec![self.error(key, &[("type", &row.item_type)])?]);
        let section = row.item_type == SECTION;
        if row.built_in_section_key.is_some() && !section {
            return one("built-in-key.place");
        }
        if let Some(limit) = row.visible_item_limit {
            if !section {
                return one("limit.place");
            }
            let bound = |k: &str| self.rules.get(k).and_then(Value::as_i64);
            if Some(limit) < bound("limit.min") || Some(limit) > bound("limit.max") {
                return one("limit");
            }
        }
        let missing = |value: &Option<String>, key: &str| {
            if value.is_some() {
                Ok(Vec::new())
            } else {
                one(key)
            }
        };
        match row.item_type.as_str() {
            FOLDER | TAB | SECTION => {
                if let Some(key) = &row.built_in_section_key {
                    // the retired section that only an upgraded workspace has keeps its key
                    if self.rules.has_in_list("built_in_sections", key) || self.is_foreign(row) {
                        return Ok(Vec::new());
                    }
                    return one("built-in-key");
                }
                let blank = row
                    .name
                    .as_deref()
                    .is_none_or(|n| n.chars().all(crate::address::is_js_whitespace));
                if blank {
                    one("name")
                } else {
                    Ok(Vec::new())
                }
            }
            "OBJECT" => missing(&row.target_object_metadata_id, "object"),
            "VIEW" => missing(&row.view_id, "view"),
            "RECORD" => {
                let mut errors = missing(&row.target_record_id, "record")?;
                errors.extend(missing(&row.target_object_metadata_id, "object")?);
                Ok(errors)
            }
            "LINK" => match row.link.as_deref().map(link) {
                Some(Link::Valid) => Ok(Vec::new()),
                None | Some(Link::Invalid) => one("link"),
                Some(Link::Unsettled) => unsupported("value-not-observed", "an address like this"),
            },
            "PAGE_LAYOUT" => missing(&row.page_layout_id, "page"),
            "AGENT_CHAT_CHANNEL" => missing(&row.agent_chat_channel_id, "channel"),
            "NATIVE_PAGE" => {
                let known = row
                    .native_page_key
                    .as_deref()
                    .is_some_and(|k| self.rules.has_in_list("native_pages", k));
                if known {
                    Ok(Vec::new())
                } else {
                    one("native")
                }
            }
            "WORKFLOW" => missing(&row.workflow_id, "workflow"),
            "AGENT" => missing(&row.agent_id, "agent"),
            other => unsupported("not-observed", format!("an item of type {other}")),
        }
    }

    fn condition_errors(&self, row: &Item) -> Res<Vec<Value>> {
        let Some(node) = row.effective().conditional_availability else {
            return Ok(Vec::new());
        };
        let (mut error, code, params) = match condition::check(self.rules, &node) {
            Condition::Valid => return Ok(Vec::new()),
            Condition::Unsettled(why) => return unsupported("value-not-observed", why),
            Condition::Unknown(name) => (
                self.error("condition.name", &[("name", &name)])?,
                "UNKNOWN_NAME",
                json!({ "name": name }),
            ),
            Condition::Fault { path, fault } => (
                self.error("condition.node", &[("path", &path), ("fault", &fault)])?,
                "INVALID_NODE",
                json!({ "path": path }),
            ),
        };
        let message = error["message"].as_str().unwrap_or_default();
        let told = message
            .split_once(": ")
            .map(|(_, m)| m)
            .unwrap_or_default()
            .to_owned();
        error["value"] = json!({"isValid": false, "errorCode": code, "errorMessage": told, "errorParams": params});
        Ok(vec![error])
    }

    fn parent_errors(&self, row: &Item, items: &[Item]) -> Res<Vec<Value>> {
        let Some(parent_id) = &row.parent_id else {
            return Ok(Vec::new());
        };
        let mut errors = Vec::new();
        let limit = self
            .rules
            .get("depth")
            .and_then(Value::as_u64)
            .unwrap_or_default() as usize;
        let chain = ancestors(items, Some(parent_id));
        if *parent_id == row.id {
            errors.push(self.error("parent.self", &[])?);
        } else if let Some(at) = chain.iter().position(|a| a.id == row.id) {
            errors.push(self.error(
                if at >= limit {
                    "parent.depth"
                } else {
                    "parent.circle"
                },
                &[],
            )?);
        } else if chain.len() >= limit {
            errors.push(self.error("parent.depth", &[])?);
        }
        let Some(parent) = items.iter().find(|i| i.id == *parent_id) else {
            errors.push(self.error("parent.unknown", &[])?);
            return Ok(errors);
        };
        let kind = [("type", row.item_type.as_str())];
        if parent.universal_identifier == self.rules.string("home_tab") {
            errors.push(self.error("place.home", &kind)?);
        } else if parent.built_in_section_key.is_some() {
            errors.push(self.error("place.built-in", &kind)?);
        } else {
            let allowed: &[&str] = match row.item_type.as_str() {
                TAB => &[],
                SECTION => &[TAB],
                FOLDER => &[TAB, SECTION],
                _ => &CONTAINERS,
            };
            if !allowed.contains(&parent.item_type.as_str()) {
                errors.push(self.error(
                    "place",
                    &[("type", &row.item_type), ("parent", &parent.item_type)],
                )?);
            }
        }
        Ok(errors)
    }

    /// The last check, over the items that passed the others: a page must be a page of its own.
    fn page_errors<'i>(
        &self,
        verb: &'static str,
        rows: impl Iterator<Item = &'i Item>,
        entries: &mut Vec<Entry>,
    ) -> Res<()> {
        let before = entries.len();
        for row in rows.filter(|r| r.item_type == "PAGE_LAYOUT") {
            let kind = row
                .page_layout_id
                .as_ref()
                .and_then(|id| self.stored.page_layouts.get(id));
            if kind.is_none_or(|k| k == "STANDALONE_PAGE") {
                continue;
            }
            if before > 0 {
                return unsupported("not-observed", "a page of another kind beside other errors");
            }
            entries.push(Entry {
                verb,
                id: row.universal_identifier.clone().unwrap_or(row.id.clone()),
                named: None,
                errors: vec![self.error("page.standalone", &[])?],
            });
        }
        Ok(())
    }

    fn refuse_entries(&self, entries: &[Entry]) -> Res<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let (Some(headline), Some(many)) = (
            self.rules
                .string(&format!("validation.headlines.{}", self.op)),
            self.rules.string("validation.manyMessage"),
        ) else {
            return unsupported("not-observed", "no recorded headline");
        };
        let list: Vec<Value> = entries
            .iter()
            .map(|e| match &e.named {
                Some((name, kind)) => json!({"status": "fail", "errors": e.errors, "flatEntityMinimalInformation":
                    {"universalIdentifier": e.id, "name": name, "type": kind}, "metadataName": "navigationMenuItem", "type": e.verb}),
                None if e.verb == "update" => json!({"flatEntityMinimalInformation": {"universalIdentifier": e.id},
                    "errors": e.errors, "metadataName": "navigationMenuItem", "type": e.verb}),
                None => json!({"errors": e.errors, "flatEntityMinimalInformation": {"universalIdentifier": e.id},
                    "metadataName": "navigationMenuItem", "type": e.verb}),
            })
            .collect();
        let n = entries.len();
        let friendly = if n > 1 {
            json!(many)
        } else {
            entries[0].errors[0]["userFriendlyMessage"].clone()
        };
        let plural = if n > 1 { "s" } else { "" };
        let body = json!({"errors": [{"message": headline, "extensions": {
            "code": "METADATA_VALIDATION_FAILED", "errors": {"navigationMenuItem": list},
            "summary": {"totalErrors": n, "navigationMenuItem": n}, "userFriendlyMessage": friendly,
            "message": format!("Validation failed for {n} navigationMenuItem{plural}")}}], "data": null});
        Err(Stop::Refuse(Refusal {
            key: "validation".into(),
            status: 200,
            body,
        }))
    }

    // ---- the effects ------------------------------------------------------------------------------------------------------------

    fn put(&mut self, row: Item) {
        put(&mut self.items, row);
    }

    fn finish(
        &mut self,
        key: &str,
        changes: Vec<Change>,
        deleted: Vec<Item>,
        answer: Vec<Value>,
    ) -> Res<Effects> {
        let key = if deleted.is_empty() && key == "delete" {
            "update"
        } else {
            key
        };
        let mut effects = Effects {
            puts: Vec::new(),
            removes: Vec::new(),
            answer: Value::Array(answer),
            frames: Vec::new(),
            hash_moves: Vec::new(),
        };
        if changes.is_empty() && deleted.is_empty() {
            return Ok(effects);
        }
        for name in self.rules.str_list(&format!("hash_moves.{key}")) {
            effects.hash_moves.push((name, self.src.token()));
        }
        let token = effects
            .hash_moves
            .iter()
            .find(|(n, _)| n == Kind::NavigationMenuItem.name())
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        let mut gone: BTreeSet<String> = deleted.iter().map(|r| r.id.clone()).collect();
        // the database takes along every item below a deleted one, of whatever owner, and tells nobody
        loop {
            let below: Vec<String> = self
                .items
                .iter()
                .filter(|i| {
                    !gone.contains(&i.id) && i.parent_id.as_ref().is_some_and(|p| gone.contains(p))
                })
                .map(|i| i.id.clone())
                .collect();
            if below.is_empty() {
                break;
            }
            gone.extend(below);
        }
        let mut told = Vec::new();
        for change in changes {
            let Some(after) = change.after else { continue };
            told.push(event(change.before.as_ref(), Some(&after), &token));
            effects.puts.push(Row::NavigationMenuItem(Item {
                conditional_availability: after.conditional_availability.clone().map(jsonb_order),
                overrides: after.overrides.clone().map(jsonb_order),
                ..after
            }));
        }
        let removed: Vec<Event> = deleted
            .iter()
            .map(|row| event(Some(row), None, &token))
            .collect();
        effects.frames = [told, removed]
            .into_iter()
            .filter(|f| !f.is_empty())
            .collect();
        effects.removes = gone
            .into_iter()
            .map(|id| (Kind::NavigationMenuItem, id))
            .collect();
        Ok(effects)
    }
}

fn put(items: &mut [Item], row: Item) {
    if let Some(slot) = items.iter_mut().find(|i| i.id == row.id) {
        *slot = row;
    }
}

/// The columns that differ, in the order the reference names them.
fn changed(before: &Item, after: &Item) -> Vec<(&'static str, Value, Value)> {
    let columns = |i: &Item| {
        let v = serde_json::to_value(i).unwrap_or(Value::Null);
        [
            "position",
            "name",
            "link",
            "visibleItemLimit",
            "conditionalAvailability",
            "icon",
            "color",
            "overrides",
            "parentId",
        ]
        .map(|k| (k, v.get(k).cloned().unwrap_or(Value::Null)))
    };
    columns(before)
        .into_iter()
        .zip(columns(after))
        .filter(|((_, b), (_, a))| a != b)
        .map(|((k, b), (_, a))| (k, b, a))
        .collect()
}

/// A value with its keys in alphabetical order, at every depth.
fn sorted_keys(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> = map.into_iter().collect();
            let sorted = sorted.into_iter().map(|(k, v)| (k, sorted_keys(v)));
            Value::Object(sorted.collect())
        }
        Value::Array(list) => list.into_iter().map(sorted_keys).collect(),
        other => other,
    }
}

/// An item as an update tells it: the reference compares the two columns that hold JSON as texts with sorted keys, and what it
/// found changed keeps that order.
fn told_after(before: &Item, after: &Item) -> Item {
    let mut told = after.clone();
    if told.conditional_availability != before.conditional_availability {
        told.conditional_availability = told.conditional_availability.map(sorted_keys);
    }
    if told.overrides != before.overrides {
        told.overrides = told.overrides.map(sorted_keys);
    }
    // it still has its old time
    told.updated_at = before.updated_at.clone();
    told
}

fn event(before: Option<&Item>, after: Option<&Item>, token: &str) -> Event {
    let after = after.map(|after| match before {
        Some(before) => told_after(before, after),
        None => after.clone(),
    });
    let after = after.as_ref();
    let flat = |i: &Item| serde_json::to_value(i.effective()).unwrap_or(Value::Null);
    let id = after.or(before).map(|i| i.id.clone()).unwrap_or_default();
    let changes = match (before, after) {
        (Some(b), Some(a)) => Some(changed(b, a)),
        _ => None,
    };
    Event {
        event_type: match (before, after) {
            (None, _) => "CREATED",
            (_, None) => "DELETED",
            _ => "UPDATED",
        },
        kind: Kind::NavigationMenuItem,
        record_id: id,
        updated_collection_hash: token.to_owned(),
        updated_fields: changes
            .as_ref()
            .map(|c| c.iter().map(|(k, _, _)| (*k).to_owned()).collect()),
        before: before.map(flat),
        after: after.map(flat),
        diff: changes.map(|c| {
            Value::Object(
                c.into_iter()
                    .map(|(k, b, a)| (k.to_owned(), json!({"before": b, "after": a})))
                    .collect(),
            )
        }),
    }
}
