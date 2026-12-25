//! Native serving (WP-036): answers the record requests the gateway can serve
//! from its own store, refuses by name the ones it cannot, and leaves the rest
//! to the proxy.
//!
//! In this development mode the gateway does not check who is asking, so it
//! starts native serving only on a loopback address.

use std::collections::{BTreeSet, HashSet};
use std::net::SocketAddr;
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
use crm_core::metadata::{OperationLookup, ResolverMethod, WorkspaceMetadata};
use crm_core::order::TextOrder;
use crm_exec::{ExecError, Executor};
use crm_store::{read_workspace, Options as StoreOptions, StandaloneStore, Store};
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
use crate::permissions::Table;
use crate::snapshot::{served_mark, ModelConfig, Models, WorkspaceSnapshot};
use crate::state::{Current, StateServing};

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

/// Native writes (WP-037): the development-mode caller resolution (none when native identity is on: the caller is then the one the
/// gateway authenticated).
struct Writes {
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
    unserved: Unserved,
    /// `None` unless `ECK_CRM_NATIVE_WRITES=on`.
    writes: Option<Writes>,
    /// The stored workspace state and the model made from it, which every request is answered by.
    state: Arc<StateServing>,
    /// Whether `/metadata` reads of workspace state are answered from it (`ECK_CRM_NATIVE_STATE=on`, WP-062).
    serves_state: bool,
    /// The store as the interface of identity; set by [`Native::open`].
    auth_handle: Option<Arc<dyn AuthStore>>,
    /// Native identity (WP-065b); `None` unless `ECK_CRM_NATIVE_IDENTITY=on`. With it on, a record request is served only under the
    /// caller's permissions (WP-067): without them it is refused, never served unchecked.
    identity: Option<Arc<Identity>>,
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
        let models = Models::OfState(ModelConfig::new(
            config.objects.clone(),
            config.text_order,
            &config.store,
        ));
        let state = StateServing::of(store.clone(), config.unserved, models, stored)
            .with_context(|| format!("the store at {}", config.store.display()))?;
        let current = state.current().await?;
        same_definitions(&file, &current.state.definitions_document()?, config)?;
        let auth_handle: Arc<dyn AuthStore> = store.clone();
        let mut native = Native::from_state(store, state, config.unserved);
        native.auth_handle = Some(auth_handle);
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
            objects = current.snapshot.options.served.len(),
            "native serving is on"
        );
        Ok(native)
    }

    /// Native serving over a store that holds a workspace state.
    pub async fn over(
        store: Arc<dyn Store>,
        models: Models,
        unserved: Unserved,
    ) -> anyhow::Result<Native> {
        let state = StateServing::open(store.clone(), unserved, models).await?;
        Ok(Native::from_state(store, state, unserved))
    }

    /// The same by a model from parts ([`WorkspaceSnapshot::from_parts`]), **with no import mark check** - for tests. The store
    /// holds a workspace state all the same.
    pub async fn new(
        store: Arc<dyn Store>,
        workspace: WorkspaceMetadata,
        objects: &[String],
        unserved: Unserved,
        text_order: TextOrder,
    ) -> anyhow::Result<Native> {
        let model = WorkspaceSnapshot::from_parts(workspace, objects, text_order)?;
        Native::over(store, Models::Given(Arc::new(model)), unserved).await
    }

    fn from_state(store: Arc<dyn Store>, state: StateServing, unserved: Unserved) -> Native {
        Native {
            store,
            unserved,
            writes: None,
            state: Arc::new(state),
            serves_state: false,
            auth_handle: None,
            identity: None,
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
        let current = self.state.current().await?;
        let workspace = current.snapshot.workspace.workspace_id().to_string();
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

    /// The computed permissions of an authenticated caller, or why they are not known.
    pub(crate) async fn computed_of_caller(
        &self,
        current: &Current,
        caller: &Authenticated,
        table: Table,
    ) -> Result<Arc<Computed>, String> {
        self.computed_by(current, table, caller)
            .await
            .map(|(computed, _)| computed)
    }

    /// What a request is asked of: the caller's computed permissions; `None` when no caller was
    /// authenticated (development mode without native identity, which does not check who asks and serves loopback only). An
    /// authenticated caller whose role is not found, is refused by `compute`, or whose permissions cannot be computed gets the
    /// reason, and every record request is refused with it.
    async fn computed_of(
        &self,
        current: &Current,
        source: &CallerSource<'_>,
    ) -> Result<Option<(Arc<Computed>, CallerKind)>, String> {
        match source {
            CallerSource::Reference { .. } => Ok(None),
            CallerSource::Authenticated(auth) => self
                .computed_by(current, Table::Served, auth)
                .await
                .map(Some),
        }
    }

    async fn computed_by(
        &self,
        current: &Current,
        table: Table,
        auth: &Authenticated,
    ) -> Result<(Arc<Computed>, CallerKind), String> {
        let kind = match auth {
            Authenticated::ApiKey { .. } => CallerKind::Key,
            Authenticated::Session { .. } => CallerKind::Session,
        };
        #[cfg(feature = "test-hooks")]
        if let Some(fixed) = current.snapshot.fixed() {
            return Ok((fixed, kind));
        }
        current.fresh()?;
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
        Ok((current.snapshot.computed(table, &role_id)?, kind))
    }

    /// Whether native writes are on (`ECK_CRM_NATIVE_WRITES=on`): a view write is served only then, and only with native
    /// identity (it needs to know who asks).
    pub fn writes_enabled(&self) -> bool {
        self.writes.is_some() && self.identity.is_some()
    }

    /// Who asks, as a view write needs to know it (WP-064): the caller's permission flags and the objects it may read, from
    /// its role as `crm-perm` computes them from the stored state `current`; the user workspace of a session (here the
    /// membership's id, which is the workspace member's id) or none for a key. A caller whose permissions cannot be
    /// computed gets the reason, and the write is refused by name with it.
    pub async fn view_caller(
        &self,
        current: &Current,
        auth: &Authenticated,
    ) -> Result<crate::state::ViewCaller, String> {
        let computed = self
            .computed_of_caller(current, auth, Table::Served)
            .await?;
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
        if let Authenticated::ApiKey { .. } = auth {
            return Ok(locale::of_header(headers));
        }
        match self.state.current().await {
            Ok(current) => self.locale_by(&current, auth, headers).await,
            Err(e) => locale::unless_asked(locale::of_header(headers), &e.to_string()),
        }
    }

    async fn locale_by(
        &self,
        current: &Current,
        auth: &Authenticated,
        headers: &HeaderMap,
    ) -> Spoken {
        let asked = locale::of_header(headers);
        let Authenticated::Session { session, .. } = auth else {
            return Ok(asked);
        };
        let row = match self.member_row(current, session).await {
            Ok((_, row)) => row,
            Err(why) => return locale::unless_asked(asked, &why),
        };
        match row.pointer("/data/locale").and_then(Value::as_str) {
            Some(own) => Ok(locale::of_text(Some(own))),
            None => locale::unless_asked(asked, "the member's record is not in the store"),
        }
    }

    /// The id and the row of the member a session is of; the row is null when the store does not hold it.
    async fn member_row(
        &self,
        current: &Current,
        session: &StoredSession,
    ) -> Result<(String, Value), String> {
        let identity = self.identity.as_ref().ok_or("native identity is not on")?;
        let membership = identity
            .store()
            .membership_by_id(&session.membership_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("the session's membership is gone")?;
        let object = current
            .snapshot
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

    /// Turns the answering of `/metadata` reads from the workspace state on (`ECK_CRM_NATIVE_STATE=on`).
    pub fn enable_state(&mut self) {
        self.serves_state = true;
    }

    /// Whether `/metadata` reads of workspace state are answered here.
    pub fn serves_state(&self) -> bool {
        self.serves_state
    }

    /// The stored workspace state.
    pub fn state(&self) -> &Arc<StateServing> {
        &self.state
    }

    /// Turns native writes on (`ECK_CRM_NATIVE_WRITES=on`): the reference - which tells who is calling, in development mode -
    /// has to be reachable.
    pub async fn enable_writes(&mut self, upstream: &str) -> anyhow::Result<()> {
        let current = self.state.current().await?;
        let setup = current.snapshot.setup.as_ref().map_err(|e| {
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
        self.writes = Some(Writes { resolver });
        if let Some((timeline, index)) = setup.effects.as_ref().ok().and_then(|r| r.index()) {
            self.store
                .ensure_index(timeline, &index)
                .await
                .context("native writes: the index of the timeline")?;
        }
        Ok(())
    }

    /// Defines the table of every object at start-up.
    pub async fn ensure_objects(&self) -> anyhow::Result<()> {
        let current = self.state.current().await?;
        current
            .snapshot
            .ensure_objects(self.store.as_ref())
            .await
            .context("defining the object tables")
    }

    fn executor_with<'a>(
        &'a self,
        current: &'a Current,
        gate: Option<&'a Gate<'a>>,
    ) -> Executor<'a> {
        Executor {
            store: self.store.as_ref(),
            workspace: &current.snapshot.workspace,
            options: &current.snapshot.options,
            gate,
        }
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

    /// Decides one body of `POST /graphql` that this gateway asks itself for an answer made from `current`: as `caller`, or as nobody
    /// in particular.
    pub(crate) async fn handle_by(
        &self,
        current: &Current,
        body: &[u8],
        caller: Option<&Authenticated>,
    ) -> Verdict {
        let source = match caller {
            Some(caller) => CallerSource::Authenticated(caller),
            None => CallerSource::Reference {
                authorization: None,
                host: None,
            },
        };
        self.handle_in(current, body, source, None).await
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
        match self.state.current().await {
            Ok(current) => self.handle_in(&current, body, source, headers).await,
            // never forwarded: it may be a mutation
            Err(error) => {
                warn!(%error, "refused: the workspace state cannot be read");
                Verdict::Refused(refusal(&format!(
                    "the stored workspace state cannot be read: {error}"
                )))
            }
        }
    }

    /// The function under every entry: `current` is the state and the model the whole request is answered by.
    async fn handle_in(
        &self,
        current: &Current,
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
        let request = match classify(
            &document,
            operation_name,
            &current.snapshot.workspace,
            &options,
        ) {
            Classification::Forward => return Verdict::Forward,
            Classification::Refuse(reason) => {
                // the same group-by root twice: the reference's own sentence (`validate.dup.root`), `data` empty
                if let RefuseReason::DuplicateRootField(name) = &reason {
                    if let Some(body) = duplicate_group_by_root(&current.snapshot.workspace, name) {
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
                    .handle_search(
                        current, &request, &document, &variables, &source, headers, started,
                    )
                    .await;
            }
            Classification::Records(request) => request,
        };
        if request.kind == OperationKind::Mutation {
            return self
                .handle_mutation(
                    current,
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
        let computed = match self.computed_of(current, &source).await {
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
        let gate = gate_of(current, computed.as_ref());
        match self
            .executor_with(current, gate.as_ref())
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
    #[allow(clippy::too_many_arguments)]
    async fn handle_search(
        &self,
        current: &Current,
        request: &StaticRequest,
        document: &Document,
        variables: &Map<String, Value>,
        source: &CallerSource<'_>,
        headers: Option<&HeaderMap>,
        started: Instant,
    ) -> Verdict {
        let spoken = match (source, headers) {
            (CallerSource::Authenticated(auth), Some(headers)) => {
                self.locale_by(current, auth, headers).await
            }
            (CallerSource::Reference { .. }, Some(headers)) => locale::of_unauthenticated(headers),
            (_, None) => Ok(locale::SOURCE),
        };
        let spoken = match spoken {
            Ok(spoken) => spoken,
            Err(why) => return self.unserved_verdict(why),
        };
        let computed = match self.computed_of(current, source).await {
            Ok(computed) => computed,
            Err(why) => {
                info!(%why, "refused: the caller's permissions are not known");
                return Verdict::Refused(refusal(&why));
            }
        };
        let gate = gate_of(current, computed.as_ref());
        let definitions = match self.state.searched(current, spoken).await {
            Ok(definitions) => definitions,
            Err(why) => return self.unserved_verdict(format!("`search`: {why}")),
        };
        let prepared = started.elapsed();
        match self
            .executor_with(current, gate.as_ref())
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

    /// The records of the objects a request deletes from (softly) that navigation menu items point at, and that are there.
    async fn records_in_the_menu(
        &self,
        current: &Current,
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
        if objects.is_empty() {
            return BTreeSet::new();
        }
        let named = current.records_in_the_menu(|object| objects.contains(object));
        self.records_that(true, &named).await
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
        current: &Current,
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
        let setup = match &current.snapshot.setup {
            Ok(setup) => setup,
            Err(why) => {
                let why = format!("a record write: the definitions do not serve writes: {why}");
                info!(%why, "refused: a mutation, not served natively and never forwarded");
                return Verdict::Refused(refusal(&why));
            }
        };
        let caller = match self.caller_of(current, writes, source).await {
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
        let computed = match self.computed_of(current, source).await {
            Ok(computed) => computed,
            Err(why) => {
                info!(%why, "refused: the caller's permissions are not known");
                return Verdict::Refused(refusal(&why));
            }
        };
        let gate = gate_of(current, computed.as_ref());
        let in_menu = self.records_in_the_menu(current, request).await;
        match self
            .executor_with(current, gate.as_ref())
            .execute_write(setup, request, document, variables, &caller)
            .await
        {
            Ok(executed) => {
                if !in_menu.is_empty() {
                    let gone = self.records_that(false, &in_menu).await;
                    let gone = gone.into_iter().map(|(_, record)| record).collect();
                    let workspace = current.snapshot.workspace.workspace_id().to_string();
                    self.state.records_deleted(workspace, gone);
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
        current: &Current,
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
                let (member_id, row) = self.member_row(current, session).await?;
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

/// The gate of one request: the caller's computed permissions with the enforcement table.
fn gate_of<'a>(
    current: &'a Current,
    computed: Option<&'a (Arc<Computed>, CallerKind)>,
) -> Option<Gate<'a>> {
    let (computed, caller) = computed?;
    let permissions = &current.snapshot.permissions;
    Some(Gate {
        computed,
        enforcement: permissions.intrinsics.enforcement(),
        universal: &permissions.universal,
        caller: *caller,
        audit: None,
    })
}

/// The answer to a document that holds the same group-by root field twice: the reference refuses it before any root runs, with
/// `data` empty (decision 5; the sentence is in the data file). Recorded for a group-by root only: for any other root the
/// document stays refused by name.
fn duplicate_group_by_root(workspace: &WorkspaceMetadata, name: &str) -> Option<Value> {
    let OperationLookup::Found(_, ResolverMethod::GroupBy) = workspace.lookup_operation(name)
    else {
        return None;
    };
    let entry = crm_core::group_by::refusal_entry("duplicate_root", &[("root", name)]).ok()?;
    Some(json!({"data": {}, "errors": [entry]}))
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
