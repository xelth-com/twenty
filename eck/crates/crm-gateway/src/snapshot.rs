//! What the gateway serves records by, made from the stored state (WP-087): the model of the workspace, which objects are served, the
//! write definitions, the rule of what a write leaves behind, the permission table and the definitions as `/rest` reads them. It
//! is made when a state is loaded, never changed afterwards, and held beside that state ([`crate::state::Current`]): a request
//! takes both once and is answered by one model from start to end. What a role allows and what `search` reads are pure functions of it
//! and kept with it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use anyhow::{bail, Context};
use crm_core::metadata::{workspace_from_api_json, WorkspaceMetadata};
use crm_core::order::TextOrder;
use crm_exec::effects::{EffectRules, EFFECT_STATE_QUERY};
use crm_exec::{Options, SearchDefinitions, WriteSetup};
use crm_perm::Computed;
use crm_state::norm::State;
use crm_store::{ImportMark, Store, StoreError, MIN_NATIVE_IMPORT_FORMAT};
use serde_json::Value;
use tracing::{info, warn};
use uuid::Uuid;

use crate::locale::SOURCE;
use crate::permissions::{Permissions, RoleInputs, Table};
use crate::rest::RestMetadata;

/// What of the configuration of native serving the model depends on.
pub struct ModelConfig {
    /// Objects served, by singular or plural name; `None`: every object of the import mark.
    objects: Option<Vec<String>>,
    text_order: TextOrder,
    /// The store directory, for the messages.
    store: PathBuf,
    /// **Tests only** (cargo feature `test-hooks`, which the crate's own tests turn on and no binary does): the permissions every
    /// caller gets, whatever its role.
    #[cfg(feature = "test-hooks")]
    fixed: Option<Arc<Computed>>,
}

impl ModelConfig {
    pub fn new(objects: Option<Vec<String>>, text_order: TextOrder, store: &Path) -> ModelConfig {
        ModelConfig {
            objects,
            text_order,
            store: store.to_owned(),
            #[cfg(feature = "test-hooks")]
            fixed: None,
        }
    }

    /// Tests only: every caller gets these permissions (see the field).
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn fixed_for_tests(mut self, computed: Computed) -> ModelConfig {
        self.fixed = Some(Arc::new(computed));
        self
    }
}

/// Where the snapshot beside a loaded state comes from.
pub enum Models {
    /// It is made from the state and the import mark read with it.
    OfState(ModelConfig),
    /// The same one, whatever state is loaded: tests over a state that holds no definitions.
    Given(Arc<WorkspaceSnapshot>),
}

pub struct WorkspaceSnapshot {
    pub(crate) workspace: WorkspaceMetadata,
    pub(crate) options: Options,
    /// `Err`: no record can be written, and why.
    pub(crate) setup: Result<WriteSetup, String>,
    pub(crate) permissions: Permissions,
    pub(crate) rest: RestMetadata,
    /// What a role's permissions are computed from. `Err`: nothing is served to a caller with a role, and why.
    pub(crate) roles: Result<RoleInputs, String>,
    #[cfg(feature = "test-hooks")]
    fixed: Option<Arc<Computed>>,
    computed: Mutex<HashMap<(String, Table), Arc<Computed>>>,
    /// By locale.
    search: Mutex<HashMap<String, Arc<SearchDefinitions>>>,
}

fn held<T>(memo: &Mutex<T>) -> MutexGuard<'_, T> {
    memo.lock().unwrap_or_else(|e| e.into_inner())
}

impl WorkspaceSnapshot {
    /// `ask` answers a read of that state in the language it is stored in. `Err`: records and state are not of one import, or the state
    /// holds no model.
    pub(crate) fn of_state(
        config: &ModelConfig,
        import: Option<&ImportMark>,
        state: &State,
        ask: &dyn Fn(&str) -> Result<Value, String>,
    ) -> anyhow::Result<WorkspaceSnapshot> {
        let started = Instant::now();
        let mark = served_mark(import, &config.store)?;
        let definitions = state
            .definitions_document()
            .context("the definitions of the stored state")?;
        let workspace = workspace_from_api_json(&definitions)
            .map_err(|e| anyhow::anyhow!("the definitions of the stored state do not load: {e}"))?;
        let options = options_of(&workspace, mark, config)?;
        #[allow(unused_mut)]
        let mut snapshot = WorkspaceSnapshot::made_of(workspace, options, &definitions, ask)?;
        #[cfg(feature = "test-hooks")]
        {
            snapshot.fixed = config.fixed.clone();
        }
        info!(
            objects = snapshot.workspace.objects().len(),
            served = snapshot.options.served.len(),
            ms = started.elapsed().as_millis() as u64,
            "the model is made from the workspace state"
        );
        Ok(snapshot)
    }

    /// A model from parts, for tests: records are read by it, and it knows no role, no write and nothing of `/rest`. The names are
    /// objects' singular or plural names; one that names no active object is an error.
    pub fn from_parts(
        workspace: WorkspaceMetadata,
        objects: &[String],
        text_order: TextOrder,
    ) -> anyhow::Result<WorkspaceSnapshot> {
        let mut served = HashSet::new();
        for name in objects {
            let object = workspace
                .object_by_name_singular(name)
                .or_else(|| workspace.object_by_name_plural(name))
                .with_context(|| format!("native serving: no object named {name:?}"))?;
            if !object.is_active {
                bail!("native serving: the object {name:?} is not active");
            }
            served.insert(object.id);
        }
        let options = options(served, text_order);
        WorkspaceSnapshot::made_of(workspace, options, &Value::Null, &|_| {
            Err("the model was made from parts".into())
        })
    }

    fn made_of(
        workspace: WorkspaceMetadata,
        options: Options,
        definitions: &Value,
        ask: &dyn Fn(&str) -> Result<Value, String>,
    ) -> anyhow::Result<WorkspaceSnapshot> {
        let effects =
            ask(EFFECT_STATE_QUERY).and_then(|answer| EffectRules::new(&workspace, &answer));
        if let Err(why) = &effects {
            warn!(%why, "the workspace state does not say what a write leaves behind (cascades, timeline activities): every record write is refused by name");
        }
        let roles = RoleInputs::read(ask);
        if let Err(why) = &roles {
            warn!(%why, "the workspace state does not say what a role allows: every request of a caller with a role is refused by name");
        }
        let mut search = HashMap::new();
        match ask(SearchDefinitions::QUERY)
            .and_then(|answer| SearchDefinitions::from_answer(&answer))
        {
            Ok(found) => {
                search.insert(SOURCE.to_owned(), Arc::new(found));
            }
            Err(why) => {
                warn!(%why, "the workspace state does not say what is searched: `search` is refused by name")
            }
        }
        Ok(WorkspaceSnapshot {
            setup: WriteSetup::from_definitions(definitions, effects),
            permissions: Permissions::new(definitions)
                .map_err(|e| anyhow::anyhow!("the permission table does not load: {e}"))?,
            rest: RestMetadata::new(definitions),
            roles,
            workspace,
            options,
            #[cfg(feature = "test-hooks")]
            fixed: None,
            computed: Mutex::default(),
            search: Mutex::new(search),
        })
    }

    /// The fixed permissions of a test, if any.
    #[cfg(feature = "test-hooks")]
    pub(crate) fn fixed(&self) -> Option<Arc<Computed>> {
        self.fixed.clone()
    }

    /// What a role allows by one of the two tables.
    pub(crate) fn computed(&self, table: Table, role_id: &str) -> Result<Arc<Computed>, String> {
        let key = (role_id.to_owned(), table);
        if let Some(found) = held(&self.computed).get(&key) {
            return Ok(found.clone());
        }
        let roles = self.roles.as_ref().map_err(String::clone)?;
        let computed = Arc::new(roles.computed(
            self.permissions.table(table),
            role_id,
            "records are refused to this caller",
        )?);
        held(&self.computed).insert(key, computed.clone());
        Ok(computed)
    }

    pub(crate) fn searched_in(&self, locale: &str) -> Option<Arc<SearchDefinitions>> {
        held(&self.search).get(locale).cloned()
    }

    pub(crate) fn keep_searched(&self, locale: &str, found: Arc<SearchDefinitions>) {
        held(&self.search).insert(locale.to_owned(), found);
    }

    /// Defines the table of every object.
    pub(crate) async fn ensure_objects(&self, store: &dyn Store) -> Result<(), StoreError> {
        for object in self.workspace.objects() {
            store
                .ensure_object(self.workspace.workspace_id(), object.id)
                .await?;
        }
        Ok(())
    }
}

fn options(served: HashSet<Uuid>, text_order: TextOrder) -> Options {
    Options {
        served,
        text_order,
        withheld: HashMap::new(),
        viewer_scoped: HashSet::new(),
        text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
        search_scan_max: crm_exec::SEARCH_SCAN_MAX,
        group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
    }
}

/// What is served by an import mark: every object of it unless the configuration names some. Refused: the mark of another
/// workspace, a marked object the definitions do not have, an object asked for that is not in the mark.
fn options_of(
    workspace: &WorkspaceMetadata,
    mark: &ImportMark,
    config: &ModelConfig,
) -> anyhow::Result<Options> {
    let at = config.store.display();
    const NOT_ONE_IMPORT: &str = "the records and the workspace state of this store are not of one import. Import both into \
         a new directory (`crm-import --state ...`)";
    if mark.workspace != workspace.workspace_id() {
        bail!(
            "native serving: the records of the store at {at} are the import of workspace {}, but the \
             definitions are of workspace {}: {NOT_ONE_IMPORT}",
            mark.workspace,
            workspace.workspace_id()
        );
    }
    for marked in &mark.objects {
        if workspace.object_by_id(marked.id).is_none() {
            bail!(
                "native serving: the import mark of the store at {at} lists the object `{}` ({}), which the \
                 definitions do not have: {NOT_ONE_IMPORT}",
                marked.name,
                marked.id
            );
        }
    }
    let mut served = HashSet::new();
    match &config.objects {
        None => served.extend(mark.objects.iter().map(|marked| marked.id)),
        Some(names) => {
            for name in names {
                let object = workspace
                    .object_by_name_singular(name)
                    .or_else(|| workspace.object_by_name_plural(name))
                    .with_context(|| format!("native serving: no object named {name:?}"))?;
                if mark.object(object.id).is_none() {
                    bail!(
                        "native serving: the object {name:?} is not in the import mark of \
                         the store at {at} (it was not imported: the key could not read it, \
                         or it was left out of the import). Marked: {}. Name one of those, \
                         or leave ECK_CRM_NATIVE_OBJECTS unset to serve them all",
                        mark.objects
                            .iter()
                            .map(|marked| marked.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                served.insert(object.id);
            }
        }
    }
    if served.is_empty() {
        bail!("native serving: the import mark of the store at {at} lists no object");
    }
    let mut options = options(served, config.text_order);
    options.withheld = mark
        .objects
        .iter()
        .filter(|marked| !marked.withheld.is_empty())
        .map(|marked| (marked.id, marked.withheld.iter().cloned().collect()))
        .collect();
    for id in &mark.viewer_scoped {
        if workspace.object_by_id(*id).is_none() {
            bail!(
                "native serving: the import mark of the store at {at} lists the viewer-scoped object {id}, which the \
                 definitions do not have: {NOT_ONE_IMPORT}"
            );
        }
        options.viewer_scoped.insert(*id);
    }
    Ok(options)
}

/// The import mark of a store that may be served, or what to do about one that has none or is of an older format.
pub(crate) fn served_mark<'a>(
    mark: Option<&'a ImportMark>,
    store_path: &Path,
) -> anyhow::Result<&'a ImportMark> {
    let at = store_path.display();
    let Some(mark) = mark else {
        bail!(
            "native serving: the store at {at} has no import mark, so it is not known to be \
             a whole import: it is empty, or was imported before marks existed, \
             or its last import did not end clean. Run `crm-import --verify` against the \
             reference (it writes the mark when the store is complete), or, for a store that \
             was verified before, `crm-import --mark-only --objects ...`; or point \
             ECK_CRM_NATIVE_STORE at the store directory itself, not above it"
        );
    };
    if mark.format < MIN_NATIVE_IMPORT_FORMAT {
        bail!(
            "native serving: the store at {at} is import format {}, and this code needs format {} or newer: \
             a store imported before WP-052 holds null where the reference holds an empty text, so some \
             filters (`in: [\"\"]`, `ilike \"%%\"`, `is: NOT_NULL`) would answer wrongly. Import again \
             (`crm-import --from <reference> --key-file <key> --to <store directory>`, then `--verify`, which \
             writes the mark), and point ECK_CRM_NATIVE_STORE at the new store",
            mark.format,
            MIN_NATIVE_IMPORT_FORMAT
        );
    }
    Ok(mark)
}
