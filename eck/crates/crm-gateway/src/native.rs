//! Native serving (WP-036): answers the record requests the gateway can serve
//! from its own store, refuses by name the ones it cannot, and leaves the rest
//! to the proxy.
//!
//! In this development mode the gateway does not check who is asking, so it
//! starts native serving only on a loopback address.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context};
use axum::http::{header, HeaderMap};
use crm_auth::StoredSession;
use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, Document, OperationKind, RefuseReason,
    StaticRequest, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::metadata::compare::{check_report, compare_definitions};
use crm_core::metadata::{
    workspace_from_api_json, OperationLookup, ResolverMethod, WorkspaceMetadata,
};
use crm_core::order::TextOrder;
use crm_exec::effects::{EffectRules, EFFECT_STATE_QUERY};
use crm_exec::{ExecError, Executor, Options, ProductionPhones, SearchDefinitions, WriteSetup};
use crm_store::{
    read_workspace, ImportMark, Options as StoreOptions, StandaloneStore, Store,
    MIN_NATIVE_IMPORT_FORMAT,
};
use serde_json::{json, Map, Value};
use tracing::{info, warn};
use uuid::Uuid;

use crm_exec::{Caller, Gate};
use crm_perm::{CallerKind, Computed};
use crm_store::AuthStore;

use crate::caller::CallerResolver;
use crate::config::{NativeConfig, Unserved};
use crate::identity::{Authenticated, Identity, IdentityConfig};
use crate::locale::{self, Spoken};
use crate::permissions::Permissions;
use crate::rest::RestMetadata;
use crate::state::StateServing;

/// The header of a natively answered response.
pub const SERVED_HEADER: &str = "x-eck-served";
/// `extensions.code` of a refusal (ARCHITECTURE D4).
pub const UNSUPPORTED_CODE: &str = "eck_unsupported";

/// Upstream static root fields whose answers are computed from records and
/// would be empty from a Node server without them (`search`).
pub(crate) const RECORD_DERIVED_STATIC_FIELDS: &[&str] = &["search"];

/// The record reads the engine answers.
pub(crate) const SERVED_READS: [ResolverMethod; 3] = [
    ResolverMethod::FindMany,
    ResolverMethod::FindOne,
    ResolverMethod::GroupBy,
];

/// What the gateway does with one `POST /graphql`.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// Answered from the store: the JSON body of the response.
    Answer(Value),
    /// A record request that is not served: the JSON body of the refusal.
    Refused(Value),
    /// Not ours (or not served and `ECK_CRM_UNSERVED=forward`): the proxy.
    Forward,
}

/// Native writes (WP-037): the write definitions and the development-mode caller resolution (none when
/// native identity is on: the caller is then the one the gateway authenticated).
struct Writes {
    setup: WriteSetup,
    resolver: Option<CallerResolver>,
}

/// Where the caller of a mutation comes from.
enum CallerSource<'a> {
    /// Development mode without identity: the reference tells (`caller.rs`).
    Reference {
        authorization: Option<&'a str>,
        host: Option<&'a str>,
    },
    /// Native identity: the gateway authenticated the request (WP-065b).
    Authenticated(&'a Authenticated),
}

pub struct Native {
    store: Arc<dyn Store>,
    workspace: WorkspaceMetadata,
    options: Options,
    unserved: Unserved,
    /// `None` unless `ECK_CRM_NATIVE_WRITES=on`.
    writes: Option<Writes>,
    /// Native serving of workspace state on `/metadata` (WP-062); `None` unless
    /// a state was loaded (always by [`Native::open`]).
    state: Option<Arc<StateServing>>,
    /// Whether `/metadata` reads of workspace state are answered from it (`ECK_CRM_NATIVE_STATE=on`).
    serves_state: bool,
    /// The store as the interface of identity; set by [`Native::open`].
    auth_handle: Option<Arc<dyn AuthStore>>,
    /// Native identity (WP-065b); `None` unless `ECK_CRM_NATIVE_IDENTITY=on`.
    identity: Option<Arc<Identity>>,
    /// The permission table and the objects' identifiers (WP-067). With native identity on, a record request of an
    /// authenticated caller is served only under them: without them it is refused, never served unchecked.
    permissions: Option<Arc<Permissions>>,
    /// The definitions as `/rest` reads them (WP-081); set by [`Native::open`].
    rest: Option<Arc<RestMetadata>>,
    /// The definitions document of the stored state (WP-087); set by [`Native::open`].
    definitions: Option<Value>,
}

impl Native {
    /// Opens the store of the configuration. Fails unless `listen` is a
    /// loopback address, the store is there (nothing is ever created: a
    /// directory that holds no store is an error naming it), the store
    /// carries an import mark (WP-050) and a workspace state of one
    /// workspace, the configured definitions file is what that state holds,
    /// and every object asked for is in the mark.
    pub async fn open(config: &NativeConfig, listen: SocketAddr) -> anyhow::Result<Native> {
        check_loopback(listen)?;
        let text = std::fs::read(&config.definitions)
            .with_context(|| format!("reading {}", config.definitions.display()))?;
        let file: Value = serde_json::from_slice(&text)
            .with_context(|| format!("{} is not JSON", config.definitions.display()))?;
        let store = StandaloneStore::open_existing(
            &config.store,
            StoreOptions {
                query_timeout: Duration::from_secs(30),
            },
        )
        .await
        .with_context(|| {
            format!(
                "native serving: cannot open the store at {} (a store directory is made by \
                 `crm-import`, and is the one holding `manifest`, `wal` and `sstables`)",
                config.store.display()
            )
        })?;
        // a store whose last migration did not finish is not served (the rename that gives a migrated store its name is no safety)
        if let Some(record) = crm_store::read_seed_record(&store)
            .await
            .with_context(|| format!("reading the seed record of {}", config.store.display()))?
        {
            if let Some(migration) = record.unfinished_migration() {
                anyhow::bail!(
                    "migration-incomplete: the store at {} holds a migration from {} to {} started at {} that did not finish                      (state {}): it is not served; run the migration again into a new directory",
                    config.store.display(),
                    migration.from_release,
                    migration.to_release,
                    migration.at,
                    migration.state
                );
            }
        }
        let stored = read_workspace(&store).await.with_context(|| {
            format!(
                "reading the marks and the state of {}",
                config.store.display()
            )
        })?;
        served_mark(stored.import.as_ref(), &config.store)?;
        let store = Arc::new(store);
        let state = StateServing::of(store.clone(), config.unserved, stored.state)
            .with_context(|| format!("the store at {}", config.store.display()))?;
        let definitions = state.definitions().await?;
        same_definitions(&file, &definitions, config)?;
        let workspace = workspace_from_api_json(&definitions)
            .map_err(|e| anyhow::anyhow!("the definitions do not load: {e}"))?;
        let auth_handle: Arc<dyn AuthStore> = store.clone();
        let mut native = Native::from_mark(
            store,
            workspace,
            stored.import.as_ref(),
            config.objects.as_deref(),
            config.unserved,
            config.text_order,
            &config.store,
        )?;
        native.auth_handle = Some(auth_handle);
        native.state = Some(Arc::new(state));
        native.permissions =
            Some(Arc::new(Permissions::new(&definitions).map_err(|e| {
                anyhow::anyhow!("the permission table does not load: {e}")
            })?));
        native.rest = Some(Arc::new(RestMetadata::new(&definitions)));
        native.definitions = Some(definitions);
        if config.text_order == TextOrder::CodePoint {
            warn!(
                "ECK_CRM_TEXT_ORDER=code-point: text columns are ordered by code point, which is NOT the                  reference's order (Postgres collation). For measuring that difference only."
            );
        }
        native.ensure_objects().await?;
        match native.unserved {
            Unserved::Forward => warn!(
                "ECK_CRM_UNSERVED=forward: record requests that are not served natively go to the reference \
                 server. For comparison against a reference that holds the same data and for demonstrations; \
                 not a deployment."
            ),
            Unserved::Refuse => info!("record requests that are not served natively are refused (eck_unsupported)"),
        }
        info!(
            store = %config.store.display(),
            objects = native.options.served.len(),
            "native serving is on"
        );
        Ok(native)
    }

    /// Builds the serving state from an opened store and its import mark,
    /// refusing a store that is not the import of these definitions: no mark
    /// (an empty directory, a store imported before the mark existed, an
    /// import that did not end clean), the mark of another workspace, a
    /// marked object the definitions do not have, or an object asked for
    /// that is not in the mark. Every object of the mark is served unless
    /// `objects` names some (by singular or plural name).
    pub fn from_mark(
        store: Arc<dyn Store>,
        workspace: WorkspaceMetadata,
        mark: Option<&ImportMark>,
        objects: Option<&[String]>,
        unserved: Unserved,
        text_order: TextOrder,
        store_path: &Path,
    ) -> anyhow::Result<Native> {
        let at = store_path.display();
        let mark = served_mark(mark, store_path)?;
        if mark.workspace != workspace.workspace_id() {
            bail!(
                "native serving: the store at {at} is the import of workspace {}, but the \
                 definitions are of workspace {}. Point ECK_CRM_NATIVE_DEFINITIONS at the \
                 definitions.json that was written beside this store",
                mark.workspace,
                workspace.workspace_id()
            );
        }
        for marked in &mark.objects {
            if workspace.object_by_id(marked.id).is_none() {
                bail!(
                    "native serving: the import mark of the store at {at} lists the object `{}` \
                     ({}), which the definitions do not have: they are not the definitions this \
                     store was imported with. Point ECK_CRM_NATIVE_DEFINITIONS at the \
                     definitions.json written beside the store",
                    marked.name,
                    marked.id
                );
            }
        }
        let mut served = HashSet::new();
        match objects {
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
        let withheld: HashMap<Uuid, HashSet<String>> = mark
            .objects
            .iter()
            .filter(|marked| !marked.withheld.is_empty())
            .map(|marked| (marked.id, marked.withheld.iter().cloned().collect()))
            .collect();
        // The objects whose records depend on who asks (WP-052). An id the definitions do not have is a mark of other
        // definitions, like a marked object they do not have.
        let mut viewer_scoped = HashSet::new();
        for id in &mark.viewer_scoped {
            if workspace.object_by_id(*id).is_none() {
                bail!(
                    "native serving: the import mark of the store at {at} lists the viewer-scoped object {id},                      which the definitions do not have: they are not the definitions this store was imported                      with. Point ECK_CRM_NATIVE_DEFINITIONS at the definitions.json written beside the store"
                );
            }
            viewer_scoped.insert(*id);
        }
        let mut native = Native::assemble(store, workspace, served, withheld, unserved, text_order);
        native.options.viewer_scoped = viewer_scoped;
        Ok(native)
    }

    fn assemble(
        store: Arc<dyn Store>,
        workspace: WorkspaceMetadata,
        served: HashSet<Uuid>,
        withheld: HashMap<Uuid, HashSet<String>>,
        unserved: Unserved,
        text_order: TextOrder,
    ) -> Native {
        Native {
            store,
            workspace,
            options: Options {
                served,
                text_order,
                withheld,
                viewer_scoped: HashSet::new(),
                text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
                search_scan_max: crm_exec::SEARCH_SCAN_MAX,
                group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
            },
            unserved,
            writes: None,
            state: None,
            serves_state: false,
            auth_handle: None,
            identity: None,
            permissions: None,
            rest: None,
            definitions: None,
        }
    }

    /// Turns native identity on (`ECK_CRM_NATIVE_IDENTITY=on`): the store must hold the identity of the
    /// definitions' workspace (`crm-import --identity`). Call it before [`Native::enable_writes`], which
    /// then asks nothing of the reference.
    pub async fn enable_identity(
        &mut self,
        config: IdentityConfig,
        listen: SocketAddr,
    ) -> anyhow::Result<()> {
        let auth = self
            .auth_handle
            .clone()
            .context("native identity needs the store opened by Native::open")?;
        let workspace = self.workspace.workspace_id().to_string();
        let identity = Identity::open(auth, config, &workspace, listen).await?;
        info!(
            bridge = identity.bridge().is_some(),
            "native identity is on: every request to /graphql and /metadata needs a caller"
        );
        if identity.bridge().is_some() {
            warn!(
                "DEVELOPMENT MODE: the bridge to the reference is on - at sign-in the same credentials are signed in at \
                 the reference, whose session cookie is kept in memory so that forwarded requests reach it as the same \
                 person. Our cookie, tokens and keys are never sent to it."
            );
        }
        self.identity = Some(Arc::new(identity));
        Ok(())
    }

    /// The permission table with this store's fields.
    pub fn permission_table(&self) -> Option<&crm_perm::Intrinsics> {
        self.permissions.as_deref().map(|p| &p.intrinsics)
    }

    /// The definitions as `/rest` reads them.
    pub(crate) fn rest(&self) -> Option<&RestMetadata> {
        self.rest.as_deref()
    }

    /// Tests: the definitions `/rest` reads.
    pub fn set_rest(&mut self, rest: RestMetadata) {
        self.rest = Some(Arc::new(rest));
    }

    /// The computed permissions of an authenticated caller, or why they are not known.
    pub(crate) async fn computed_of_caller(
        &self,
        caller: &Authenticated,
    ) -> Result<Computed, String> {
        self.computed_of(&CallerSource::Authenticated(caller))
            .await?
            .map(|(computed, _)| computed)
            .ok_or_else(|| "what the caller may do is not known".to_owned())
    }

    /// The same as the reference has it, with what this server does not serve (the chats) included.
    pub(crate) async fn recorded_of_caller(
        &self,
        caller: &Authenticated,
    ) -> Result<Computed, String> {
        let table = self.permissions.as_ref().map(|p| p.as_recorded());
        self.computed_by(table.as_ref(), &CallerSource::Authenticated(caller))
            .await?
            .map(|(computed, _)| computed)
            .ok_or_else(|| "what the caller may do is not known".to_owned())
    }

    /// The permission table from parts (tests; `open` sets it from the definitions).
    pub fn set_permissions(&mut self, permissions: Permissions) {
        self.permissions = Some(Arc::new(permissions));
    }

    /// What a request is asked of: the caller's computed permissions, **per request** from the stored state; `None` when no caller was
    /// authenticated (development mode without native identity, which does not check who asks and serves loopback only). An
    /// authenticated caller whose role is not found, is refused by `compute`, or whose permissions cannot be computed gets the
    /// reason, and every record request is refused with it.
    async fn computed_of(
        &self,
        source: &CallerSource<'_>,
    ) -> Result<Option<(Computed, CallerKind)>, String> {
        self.computed_by(self.permissions.as_deref(), source).await
    }

    async fn computed_by(
        &self,
        permissions: Option<&Permissions>,
        source: &CallerSource<'_>,
    ) -> Result<Option<(Computed, CallerKind)>, String> {
        let CallerSource::Authenticated(auth) = source else {
            return Ok(None);
        };
        let permissions = permissions
            .ok_or("the permission table is not set up, so what the caller may do is not known")?;
        #[cfg(feature = "test-hooks")]
        if let Some(fixed) = permissions.fixed() {
            return Ok(Some((
                fixed.clone(),
                match auth {
                    Authenticated::ApiKey { .. } => CallerKind::Key,
                    Authenticated::Session { .. } => CallerKind::Session,
                },
            )));
        }
        let state = self
            .state
            .as_ref()
            .ok_or("native state is not on, so what the caller's role allows cannot be computed")?;
        let kind = match auth {
            Authenticated::ApiKey { .. } => CallerKind::Key,
            Authenticated::Session { .. } => CallerKind::Session,
        };
        let role_id = match auth {
            Authenticated::ApiKey { key } => key.role_id.as_str().to_owned(),
            Authenticated::Session { session, .. } => {
                let identity = self.identity.as_ref().ok_or("native identity is not on")?;
                identity
                    .store()
                    .membership_by_id(&session.membership_id)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or("the session's membership is gone")?
                    .role_id
                    .ok_or("the caller's membership has no role, so what the caller may do is not known")?
                    .as_str()
                    .to_owned()
            }
        };
        permissions
            .computed_for_role(state, &role_id)
            .await
            .map(|computed| Some((computed, kind)))
    }

    /// Whether native writes are on (`ECK_CRM_NATIVE_WRITES=on`): a view write is served only then, and only with native
    /// identity (it needs to know who asks).
    pub fn writes_enabled(&self) -> bool {
        self.writes.is_some() && self.identity.is_some()
    }

    /// Who asks, as a view write needs to know it (WP-064): the caller's permission flags and the objects it may read, from
    /// its role as `crm-perm` computes them **per request** from the stored state; the user workspace of a session (here the
    /// membership's id, which is the workspace member's id) or none for a key. A caller whose permissions cannot be
    /// computed gets the reason, and the write is refused by name with it.
    pub async fn view_caller(
        &self,
        auth: &Authenticated,
    ) -> Result<crate::state::ViewCaller, String> {
        let (computed, _) = self
            .computed_of(&CallerSource::Authenticated(auth))
            .await?
            .ok_or("nobody is known to be asking")?;
        let (user_workspace_id, workspace_id, kind) = match auth {
            Authenticated::ApiKey { key } => (
                None,
                key.workspace_id.as_str().to_owned(),
                crm_views::CallerKind::Key,
            ),
            Authenticated::Session { session, .. } => (
                Some(session.membership_id.as_str().to_owned()),
                session.workspace_id.as_str().to_owned(),
                crm_views::CallerKind::User,
            ),
        };
        Ok(crate::state::ViewCaller {
            kind,
            user_workspace_id,
            workspace_id,
            flags: computed.permission_flags.iter().cloned().collect(),
            readable_objects: computed
                .objects
                .iter()
                .filter(|o| o.can_read)
                .map(|o| o.object_id.clone())
                .collect(),
        })
    }

    /// The locale of an authenticated caller ([`crate::locale`]): a member's own, a key's from the request.
    pub async fn locale_of(&self, auth: &Authenticated, headers: &HeaderMap) -> Spoken {
        let asked = locale::of_header(headers);
        let Authenticated::Session { session, .. } = auth else {
            return Ok(asked);
        };
        let row = match self.member_row(session).await {
            Ok((_, row)) => row,
            Err(why) => return locale::unless_asked(asked, &why),
        };
        match row.pointer("/data/locale").and_then(Value::as_str) {
            Some(own) => Ok(locale::of_text(Some(own))),
            None => locale::unless_asked(asked, "the member's record is not in the store"),
        }
    }

    /// The id and the row of the member a session is of; the row is null when the store does not hold it.
    async fn member_row(&self, session: &StoredSession) -> Result<(String, Value), String> {
        let identity = self.identity.as_ref().ok_or("native identity is not on")?;
        let membership = identity
            .store()
            .membership_by_id(&session.membership_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("the session's membership is gone")?;
        let object = self
            .workspace
            .object_by_name_singular("workspaceMember")
            .ok_or("the workspace has no workspaceMember object")?;
        let mut bindings = crm_store::Bindings::new();
        bindings.insert("t".into(), crm_store::table_of(object.id).into());
        bindings.insert("id".into(), membership.member_id.clone().into());
        let answers = self
            .store
            .read("SELECT data FROM type::record($t, $id)", bindings)
            .await
            .map_err(|e| e.to_string())?;
        let row = answers
            .first()
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .cloned()
            .unwrap_or(Value::Null);
        Ok((membership.member_id, row))
    }

    /// Native identity, when it is on.
    pub fn identity(&self) -> Option<&Arc<Identity>> {
        self.identity.as_ref()
    }

    /// Native identity from parts (tests).
    pub fn set_identity(&mut self, identity: Arc<Identity>) {
        self.identity = Some(identity);
    }

    /// Turns the answering of `/metadata` reads from the workspace state on (`ECK_CRM_NATIVE_STATE=on`). [`Native::open`] has
    /// loaded the state; it is loaded here for a `Native` made from parts.
    pub async fn enable_state(&mut self) -> anyhow::Result<()> {
        if self.state.is_none() {
            self.state = Some(Arc::new(
                StateServing::open(self.store.clone(), self.unserved).await?,
            ));
        }
        self.serves_state = true;
        Ok(())
    }

    /// Whether `/metadata` reads of workspace state are answered here.
    pub fn serves_state(&self) -> bool {
        self.serves_state
    }

    /// Tests: the definitions [`Native::enable_writes`] reads.
    pub fn set_definitions(&mut self, definitions: Value) {
        self.definitions = Some(definitions);
    }

    /// The stored workspace state, when it is loaded.
    pub fn state(&self) -> Option<&Arc<StateServing>> {
        self.state.as_ref()
    }

    /// Turns native writes on (`ECK_CRM_NATIVE_WRITES=on`): the reference - which tells who is calling, in development mode -
    /// has to be reachable.
    pub async fn enable_writes(&mut self, upstream: &str) -> anyhow::Result<()> {
        let definitions = self
            .definitions
            .as_ref()
            .context("native writes: no definitions are loaded")?;
        let setup =
            WriteSetup::from_definitions(definitions, ProductionPhones::new()).map_err(|e| {
                anyhow::anyhow!("native writes: the definitions do not serve writes: {e}")
            })?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .context("native writes: cannot build the HTTP client")?;
        let resolver = if self.identity.is_some() {
            warn!(
                "ECK_CRM_NATIVE_WRITES=on: mutations of imported objects are performed by this store, each with its event, \
                 and are never forwarded, with the cascades and timeline activities the reference makes. Its other reactions to a \
                 change (search column, webhooks, workflows) are not here yet. Who is calling is the member (or key) native identity authenticated."
            );
            None
        } else {
            let resolver = CallerResolver::new(client, upstream);
            if !resolver.reference_reachable().await {
                bail!(
                    "native writes (ECK_CRM_NATIVE_WRITES=on) need the reference at {upstream}: in development mode it \
                     tells who is calling (createdBy / updatedBy), and it did not answer"
                );
            }
            warn!(
                "ECK_CRM_NATIVE_WRITES=on: mutations of imported objects are performed by this store, each with its event, \
                 and are never forwarded, with the cascades and timeline activities the reference makes. Its other reactions to a \
                 change (search column, webhooks, workflows) are not here yet. Who is calling is asked of the reference (development mode)."
            );
            Some(resolver)
        };
        self.writes = Some(Writes { setup, resolver });
        let answered = match &self.state {
            Some(state) => state.ask(EFFECT_STATE_QUERY).await,
            None => Err("no workspace state is loaded".into()),
        };
        // a gateway without the rules still reads: only its record writes are refused
        if let Err(why) = answered.and_then(|state| {
            self.set_effects(&state)
                .map_err(|error| format!("{error:#}"))
        }) {
            warn!(
                "what a write leaves behind (cascades, timeline activities) follows from the workspace state, which does not say it: \
                 every record write is refused by name until a start that can read it: {why}"
            );
        }
        let effects = self.writes.as_ref().and_then(|w| w.setup.effects());
        if let Some((timeline, index)) = effects.and_then(|rules| rules.index()) {
            self.store
                .ensure_index(timeline, &index)
                .await
                .context("native writes: the index of the timeline")?;
        }
        Ok(())
    }

    /// Makes the rule of what a write leaves behind (WP-073) from the answer of [`EFFECT_STATE_QUERY`]. After `enable_writes`,
    /// which does it itself where the workspace state is stored.
    pub fn set_effects(&mut self, state: &Value) -> anyhow::Result<()> {
        let rules = EffectRules::new(&self.workspace, state)
            .map_err(|e| anyhow::anyhow!("native writes: what a write leaves behind: {e}"))?;
        if let Some(writes) = &mut self.writes {
            writes.setup.set_effects(rules);
        }
        Ok(())
    }

    /// Builds the serving state from an opened store **with no import mark
    /// check** - for tests over a store built in memory. The names are
    /// objects' singular or plural names; one that names no object is an
    /// error. [`Native::from_mark`] is what a gateway uses.
    pub fn new(
        store: Arc<dyn Store>,
        workspace: WorkspaceMetadata,
        objects: &[String],
        unserved: Unserved,
        text_order: TextOrder,
    ) -> anyhow::Result<Native> {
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
        Ok(Native::assemble(
            store,
            workspace,
            served,
            HashMap::new(),
            unserved,
            text_order,
        ))
    }

    /// Marks the objects whose records depend on who asks (WP-052). [`Native::from_mark`] takes them from the import
    /// mark; this is for a state built without one (tests).
    pub fn set_viewer_scoped(&mut self, objects: HashSet<Uuid>) {
        self.options.viewer_scoped = objects;
    }

    /// Defines the table of every object at start-up.
    pub async fn ensure_objects(&self) -> anyhow::Result<()> {
        self.executor()
            .ensure_objects()
            .await
            .context("defining the object tables")
    }

    fn executor(&self) -> Executor<'_> {
        self.executor_with(None)
    }

    fn executor_with<'a>(&'a self, gate: Option<&'a Gate<'a>>) -> Executor<'a> {
        Executor {
            store: self.store.as_ref(),
            workspace: &self.workspace,
            options: &self.options,
            gate,
        }
    }

    /// The gate of one request: the caller's computed permissions with the enforcement table.
    ///
    /// A caller whose permissions were computed never gets no gate: without the table the request is refused, not run unchecked.
    fn gate_of<'a>(
        &'a self,
        computed: Option<&'a (Computed, CallerKind)>,
    ) -> Result<Option<Gate<'a>>, String> {
        let Some((computed, caller)) = computed else {
            return Ok(None);
        };
        let permissions = self
            .permissions
            .as_ref()
            .ok_or("the permission table is not set up, so what the caller may do is not known")?;
        Ok(Some(Gate {
            computed,
            enforcement: permissions.intrinsics.enforcement(),
            universal: &permissions.universal,
            caller: *caller,
            audit: None,
        }))
    }

    fn unserved_verdict(&self, why: String) -> Verdict {
        match self.unserved {
            Unserved::Forward => {
                info!(%why, "forwarded: not served natively");
                Verdict::Forward
            }
            Unserved::Refuse => {
                info!(%why, "refused: not served natively");
                Verdict::Refused(refusal(&why))
            }
        }
    }

    /// Decides one request body of `POST /graphql` (no credential: a mutation cannot be performed).
    pub async fn handle(&self, body: &[u8]) -> Verdict {
        self.handle_with(body, None, None).await
    }

    /// Decides one request body of `POST /graphql`; `authorization` and `host` are the request's headers, used only to
    /// ask the reference who is calling when a mutation is performed natively.
    pub async fn handle_with(
        &self,
        body: &[u8],
        authorization: Option<&str>,
        host: Option<&str>,
    ) -> Verdict {
        self.handle_from(
            body,
            CallerSource::Reference {
                authorization,
                host,
            },
            None,
        )
        .await
    }

    /// Decides one request body of `POST /graphql` for a caller native identity has authenticated: a mutation
    /// is performed as that member (or key).
    pub async fn handle_authenticated(&self, body: &[u8], caller: &Authenticated) -> Verdict {
        self.handle_from(body, CallerSource::Authenticated(caller), None)
            .await
    }

    /// Decides one request of `POST /graphql` as it came in; `caller` is who native identity has authenticated, where it is on.
    pub async fn handle_request(
        &self,
        body: &[u8],
        caller: Option<&Authenticated>,
        headers: &HeaderMap,
    ) -> Verdict {
        let text = |name| headers.get(name).and_then(|v| v.to_str().ok());
        let source = match caller {
            Some(caller) => CallerSource::Authenticated(caller),
            None => CallerSource::Reference {
                authorization: text(header::AUTHORIZATION),
                host: text(header::HOST),
            },
        };
        self.handle_from(body, source, Some(headers)).await
    }

    async fn handle_from(
        &self,
        body: &[u8],
        source: CallerSource<'_>,
        headers: Option<&HeaderMap>,
    ) -> Verdict {
        let started = Instant::now();
        let Ok(Value::Object(request)) = serde_json::from_slice::<Value>(body) else {
            // Not a single JSON request object (a batch, a malformed body):
            // not something this layer classifies.
            return Verdict::Forward;
        };
        let Some(query) = request.get("query").and_then(Value::as_str) else {
            return Verdict::Forward;
        };
        let operation_name = request.get("operationName").and_then(Value::as_str);
        let variables = match request.get("variables") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(map)) => map.clone(),
            Some(_) => return Verdict::Forward,
        };

        let document = match parse(query) {
            Ok(document) => document,
            Err(reason) => return self.unserved_verdict(describe(&reason)),
        };
        let options = ClassifyOptions {
            max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
            record_derived_static_fields: RECORD_DERIVED_STATIC_FIELDS,
        };
        let request = match classify(&document, operation_name, &self.workspace, &options) {
            Classification::Forward => return Verdict::Forward,
            Classification::Refuse(reason) => {
                // the same group-by root twice: the reference's own sentence (`validate.dup.root`), `data` empty
                if let RefuseReason::DuplicateRootField(name) = &reason {
                    if let Some(body) = self.duplicate_group_by_root(name) {
                        info!(root = %name, "answered natively: a group-by root twice");
                        return Verdict::Answer(body);
                    }
                }
                // with native writes on, a mutation is never forwarded: a write that reached the reference instead
                // of this store would silently split the data
                if self.writes.is_some() && mutates(&document, operation_name) {
                    let why = describe(&reason);
                    info!(%why, "refused: a mutation, never forwarded");
                    return Verdict::Refused(refusal(&why));
                }
                return self.unserved_verdict(describe(&reason));
            }
            Classification::RecordDerived(request) => {
                return self
                    .handle_search(&request, &document, &variables, &source, headers, started)
                    .await;
            }
            Classification::Records(request) => request,
        };
        if request.kind == OperationKind::Mutation {
            return self
                .handle_mutation(
                    &request,
                    &document,
                    &variables,
                    operation_name,
                    &source,
                    started,
                )
                .await;
        }
        for operation in &request.operations {
            if !SERVED_READS.contains(&operation.method) {
                return self.unserved_verdict(format!(
                    "the {:?} operation `{}`",
                    operation.method, operation.field_name
                ));
            }
        }
        let label = request
            .operations
            .iter()
            .map(|operation| operation.field_name.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let permissions_started = Instant::now();
        let computed = match self.computed_of(&source).await {
            Ok(computed) => computed,
            Err(why) => {
                info!(%why, "refused: the caller's permissions are not known");
                return Verdict::Refused(refusal(&why));
            }
        };
        tracing::debug!(
            permissions_us = permissions_started.elapsed().as_micros() as u64,
            "the caller's permissions were computed"
        );
        let gate = match self.gate_of(computed.as_ref()) {
            Ok(gate) => gate,
            Err(why) => {
                info!(%why, "refused: no permission table");
                return Verdict::Refused(refusal(&why));
            }
        };
        match self
            .executor_with(gate.as_ref())
            .execute(&request, &document, &variables)
            .await
        {
            Ok(executed) => {
                info!(
                    operation = operation_name.unwrap_or(""),
                    roots = %label,
                    ms = started.elapsed().as_millis() as u64,
                    "served natively"
                );
                let mut body = Map::new();
                body.insert("data".into(), executed.data);
                if !executed.errors.is_empty() {
                    body.insert("errors".into(), Value::Array(executed.errors));
                }
                Verdict::Answer(Value::Object(body))
            }
            Err(ExecError::Unsupported(why)) => self.unserved_verdict(why),
            Err(ExecError::Store(error)) => store_failed(&error),
        }
    }
}

impl Native {
    /// `search`: answered from the store, with what the stored state says about searching each object.
    async fn handle_search(
        &self,
        request: &StaticRequest,
        document: &Document,
        variables: &Map<String, Value>,
        source: &CallerSource<'_>,
        headers: Option<&HeaderMap>,
        started: Instant,
    ) -> Verdict {
        let Some(state) = &self.state else {
            return self.unserved_verdict(
                "`search` without the stored workspace state, which says what is searched".into(),
            );
        };
        let spoken = match (source, headers) {
            (CallerSource::Authenticated(auth), Some(headers)) => {
                self.locale_of(auth, headers).await
            }
            (CallerSource::Reference { .. }, Some(headers)) => locale::of_unauthenticated(headers),
            (_, None) => Ok(locale::SOURCE),
        };
        let spoken = match spoken {
            Ok(spoken) => spoken,
            Err(why) => return self.unserved_verdict(why),
        };
        let computed = match self.computed_of(source).await {
            Ok(computed) => computed,
            Err(why) => {
                info!(%why, "refused: the caller's permissions are not known");
                return Verdict::Refused(refusal(&why));
            }
        };
        let gate = match self.gate_of(computed.as_ref()) {
            Ok(gate) => gate,
            Err(why) => {
                info!(%why, "refused: no permission table");
                return Verdict::Refused(refusal(&why));
            }
        };
        let definitions = match state.ask_in(SearchDefinitions::QUERY, spoken).await {
            Ok(answer) => SearchDefinitions::from_answer(&answer),
            Err(why) => Err(why),
        };
        let definitions = match definitions {
            Ok(definitions) => definitions,
            Err(why) => return self.unserved_verdict(format!("`search`: {why}")),
        };
        let prepared = started.elapsed();
        match self
            .executor_with(gate.as_ref())
            .execute_search(&definitions, request, document, variables)
            .await
        {
            Ok(executed) => {
                info!(
                    roots = "search",
                    prepared_ms = prepared.as_millis() as u64,
                    ms = started.elapsed().as_millis() as u64,
                    "served natively"
                );
                let mut body = Map::new();
                body.insert("data".into(), executed.data);
                if !executed.errors.is_empty() {
                    body.insert("errors".into(), Value::Array(executed.errors));
                }
                Verdict::Answer(Value::Object(body))
            }
            Err(ExecError::Unsupported(why)) => self.unserved_verdict(why),
            Err(ExecError::Store(error)) => store_failed(&error),
        }
    }

    /// The answer to a document that holds the same group-by root field twice: the reference refuses it before any root runs, with
    /// `data` empty (decision 5; the sentence is in the data file). Recorded for a group-by root only: for any other root the
    /// document stays refused by name.
    fn duplicate_group_by_root(&self, name: &str) -> Option<Value> {
        let OperationLookup::Found(_, ResolverMethod::GroupBy) =
            self.workspace.lookup_operation(name)
        else {
            return None;
        };
        let entry = crm_core::group_by::refusal_entry("duplicate_root", &[("root", name)]).ok()?;
        Some(json!({"data": {}, "errors": [entry]}))
    }

    /// The records of the objects a request deletes from (softly) that navigation menu items point at, and that are there.
    async fn records_in_the_menu(
        &self,
        request: &crm_core::classify::RecordRequest,
    ) -> BTreeSet<(String, String)> {
        let objects: HashSet<String> = request
            .operations
            .iter()
            .filter(|o| {
                matches!(
                    o.method,
                    ResolverMethod::DeleteOne | ResolverMethod::DeleteMany
                )
            })
            .map(|o| o.object_id.to_string())
            .collect();
        match &self.state {
            Some(state) if !objects.is_empty() => {
                let named = state
                    .records_in_the_menu(|object| objects.contains(object))
                    .await;
                self.records_that(true, &named).await
            }
            _ => BTreeSet::new(),
        }
    }

    /// Those of `records` that are there and not deleted, or those that are not; one that cannot be read is in neither.
    async fn records_that(
        &self,
        are_there: bool,
        records: &BTreeSet<(String, String)>,
    ) -> BTreeSet<(String, String)> {
        let mut found = BTreeSet::new();
        for (object, record) in records {
            let Ok(object_id) = object.parse::<Uuid>() else {
                continue;
            };
            let mut bindings = crm_store::Bindings::new();
            bindings.insert("t".into(), crm_store::table_of(object_id).into());
            bindings.insert("id".into(), record.clone().into());
            let Ok(answers) = self
                .store
                .read("SELECT data FROM type::record($t, $id)", bindings)
                .await
            else {
                continue;
            };
            let row = answers
                .first()
                .and_then(Value::as_array)
                .and_then(|a| a.first());
            let there = row.is_some_and(|row| row["data"]["deletedAt"].is_null());
            if there == are_there {
                found.insert((object.clone(), record.clone()));
            }
        }
        found
    }

    /// A mutation of imported objects: performed here, or refused; with native writes on it is never forwarded.
    #[allow(clippy::too_many_arguments)]
    async fn handle_mutation(
        &self,
        request: &crm_core::classify::RecordRequest,
        document: &crm_core::classify::Document,
        variables: &Map<String, Value>,
        operation_name: Option<&str>,
        source: &CallerSource<'_>,
        started: Instant,
    ) -> Verdict {
        let label = request
            .operations
            .iter()
            .map(|operation| operation.field_name.as_str())
            .collect::<Vec<_>>()
            .join(",");
        let Some(writes) = &self.writes else {
            let first = &request.operations[0];
            return self.unserved_verdict(format!(
                "the {:?} operation `{}`",
                first.method, first.field_name
            ));
        };
        let caller = match self.caller_of(writes, source).await {
            Ok(caller) => caller,
            Err(error) => {
                warn!(%error, "refused: the caller could not be resolved");
                return Verdict::Refused(json!({
                    "errors": [{
                        "message": format!("not served natively: {error}"),
                        "extensions": { "code": "eck_caller_unresolved" }
                    }],
                    "data": null
                }));
            }
        };
        let computed = match self.computed_of(source).await {
            Ok(computed) => computed,
            Err(why) => {
                info!(%why, "refused: the caller's permissions are not known");
                return Verdict::Refused(refusal(&why));
            }
        };
        let gate = match self.gate_of(computed.as_ref()) {
            Ok(gate) => gate,
            Err(why) => {
                info!(%why, "refused: no permission table");
                return Verdict::Refused(refusal(&why));
            }
        };
        let in_menu = self.records_in_the_menu(request).await;
        match self
            .executor_with(gate.as_ref())
            .execute_write(&writes.setup, request, document, variables, &caller)
            .await
        {
            Ok(executed) => {
                if let (Some(state), false) = (&self.state, in_menu.is_empty()) {
                    let gone = self.records_that(false, &in_menu).await;
                    let gone = gone.into_iter().map(|(_, record)| record).collect();
                    state.records_deleted(self.workspace.workspace_id().to_string(), gone);
                }
                info!(
                    operation = operation_name.unwrap_or(""),
                    roots = %label,
                    ms = started.elapsed().as_millis() as u64,
                    "written natively"
                );
                let mut body = Map::new();
                body.insert("data".into(), executed.data);
                if !executed.errors.is_empty() {
                    body.insert("errors".into(), Value::Array(executed.errors));
                }
                Verdict::Answer(Value::Object(body))
            }
            Err(ExecError::Unsupported(why)) => {
                info!(%why, "refused: a mutation, not served natively and never forwarded");
                Verdict::Refused(refusal(&why))
            }
            Err(ExecError::Store(error)) => store_failed(&error),
        }
    }
}

impl Native {
    /// Who a mutation is performed as: the member or key native identity authenticated, or - in development
    /// mode without identity - whoever the reference says.
    async fn caller_of(
        &self,
        writes: &Writes,
        source: &CallerSource<'_>,
    ) -> Result<Caller, String> {
        match source {
            CallerSource::Reference {
                authorization,
                host,
            } => match &writes.resolver {
                Some(resolver) => resolver
                    .resolve(*authorization, *host)
                    .await
                    .map_err(|e| e.to_string()),
                None => Err(
                    "native identity is on and the request carries no authenticated caller".into(),
                ),
            },
            CallerSource::Authenticated(Authenticated::ApiKey { key }) => {
                Ok(Caller::api_key(key.id.as_str(), &key.name))
            }
            CallerSource::Authenticated(Authenticated::Session { session, .. }) => {
                let (member_id, row) = self.member_row(session).await?;
                let name = |part: &str| {
                    row.pointer(&format!("/data/name/{part}"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                };
                match (name("firstName"), name("lastName")) {
                    (Some(first), Some(last)) => Ok(Caller::member(&member_id, &first, &last)),
                    _ => Err("the member's record is not in the store".into()),
                }
            }
        }
    }
}

/// The import mark of a store that may be served, or what to do about one that has none or is of an older format.
fn served_mark<'a>(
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

/// Refuses a definitions file that is not what the stored state holds: records and state would be of two models.
fn same_definitions(file: &Value, stored: &Value, config: &NativeConfig) -> anyhow::Result<()> {
    let check = compare_definitions(file, stored).map_err(anyhow::Error::msg)?;
    if check.differences.is_empty() {
        return Ok(());
    }
    bail!(
        "native serving: {} is not what the workspace state of the store at {} holds, and the gateway serves by the state.\n\
         {}Point ECK_CRM_NATIVE_DEFINITIONS at the definitions.json written beside this store. If it is that file, the \
         reference moved between the imports of the records and of the state, or a later `crm-import --verify` wrote the \
         file again: import both into a new directory (`crm-import --state ...`). `crm-import --check-definitions --to \
         <store directory>` makes the same comparison",
        config.definitions.display(),
        config.store.display(),
        check_report(&check)
    )
}

fn store_failed(error: &crm_store::StoreError) -> Verdict {
    warn!(%error, "the store failed");
    Verdict::Refused(json!({
        "errors": [{
            "message": format!("the store failed: {error}"),
            "extensions": { "code": "eck_store_error" }
        }],
        "data": null
    }))
}

/// Whether the operation a request names (or, when it names none, any operation of the document) is a mutation.
fn mutates(document: &crm_core::classify::Document, operation_name: Option<&str>) -> bool {
    use graphql_parser::query::{Definition, OperationDefinition};
    document
        .definitions
        .iter()
        .any(|definition| match definition {
            Definition::Operation(OperationDefinition::Mutation(mutation)) => {
                operation_name.is_none_or(|name| mutation.name.as_deref() == Some(name))
            }
            _ => false,
        })
}

/// Native serving only starts where the gateway cannot be reached from
/// elsewhere: in this mode it does not check who is asking.
pub fn check_loopback(listen: SocketAddr) -> anyhow::Result<()> {
    if listen.ip().is_loopback() {
        Ok(())
    } else {
        bail!(
            "native serving needs a loopback listen address (127.0.0.1 or ::1), not {listen}: \
             in development mode the gateway does not check who is asking"
        )
    }
}

/// The body of a refusal: HTTP 200, a GraphQL error, `extensions.code`
/// `eck_unsupported`, a message that names what was not supported.
pub fn refusal(message: &str) -> Value {
    json!({
        "errors": [{
            "message": format!("not served natively: {message}"),
            "extensions": { "code": UNSUPPORTED_CODE }
        }],
        "data": null
    })
}

fn describe(reason: &RefuseReason) -> String {
    match reason {
        RefuseReason::MixedRootFields(name)
        | RefuseReason::MixedOwnership(name)
        | RefuseReason::UnsupportedOperation(name)
        | RefuseReason::RecordDerivedStaticField(name)
        | RefuseReason::MethodKindMismatch(name)
        | RefuseReason::DuplicateRootField(name)
        | RefuseReason::DuplicateResponseKey(name) => {
            format!("{} `{name}`", reason.label())
        }
        other => other.label().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_serving_refuses_to_start_on_a_non_loopback_address() {
        for ok in ["127.0.0.1:3410", "[::1]:3410", "127.0.0.2:1"] {
            assert!(check_loopback(ok.parse().unwrap()).is_ok(), "{ok}");
        }
        for bad in [
            "0.0.0.0:3410",
            "192.168.1.5:3410",
            "[::]:3410",
            "10.0.0.1:1",
        ] {
            let err = check_loopback(bad.parse().unwrap()).unwrap_err();
            assert!(format!("{err}").contains("loopback"), "{bad}: {err}");
        }
    }

    #[test]
    fn a_refusal_is_http_200_material_with_the_code_and_a_name() {
        let body = refusal("filter operator `startsWith` on `name.firstName`");
        assert_eq!(body["errors"][0]["extensions"]["code"], "eck_unsupported");
        assert!(body["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("startsWith"));
        assert_eq!(body["data"], Value::Null);
    }
}
