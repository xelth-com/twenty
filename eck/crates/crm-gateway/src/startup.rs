//! What the frontend asks of a signed-in caller at start-up, other than records and workspace state (WP-066, parts A-C):
//! `GetCurrentUser`, the other caller operations, the analytics and live-update sinks, and the live-update stream.
//! A `POST /metadata` any of whose root fields is in [`OWNED`] is decided here, **after** the gate of native identity
//! (so there is a caller) and **before** the stored state's reader; it is answered, refused by name, or - for the
//! subscription - turned into the event stream. It is never forwarded.
//!
//! **This answers what the frontend is to be told; it enforces nothing** (WP-067). See `docs/notes/current-user.md`.
//!
//! One rule for every part of an answer that has no source in the store: it says what is true of **this server**; a
//! recorded value that claims a capability this server does not have is never copied.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::bail;
use axum::response::Response;
use crm_auth::StoredSession;
use crm_perm::Intrinsics;
use crm_state::query::{collect_fields, effective_variables, pick_operation, resolve_args, OpKind};
use crm_state::schema::Schema;
use crm_state::validate;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tracing::{info, warn};

use crate::identity::project::project_held;
use crate::identity::Authenticated;
use crate::locale::{Spoken, SOURCE};
use crate::native::{reason_of, refusal, Native, Verdict};
use crate::release::contract_text;
use crate::state::{rights, Current, Wrote};
use crate::stream::{self, Caps, Streams};

/// The root fields this layer decides: a request with one of them is never forwarded and never reaches the state's reader.
pub const OWNED: [&str; 20] = [
    "currentUser",
    "myConnectedAccounts",
    "myMessageChannels",
    "myCalendarChannels",
    "myApplicationPreferences",
    "callRecordingIdForCalendarEvent",
    "agentChatChannels",
    "agentChatChannelSummaries",
    "agentChatChannelThreadIds",
    "inboxAttention",
    "recordPermissions",
    "aiChatUsage",
    "aiChatUserCreditsUsage",
    "frontComponent",
    "currentUserApplicationAuthorizations",
    "onlineWorkspaceMemberIds",
    "updateTabPresence",
    "addQueryToEventStream",
    "removeQueryFromEventStream",
    "onEventSubscription",
];

/// The right to use the assistant: the reference asks for it before it says what the caller has used (`ai-chat-usage.resolver.ts`).
const ASSISTANT: &str = "AI";

/// The empty lists that are the truth of this server, and answered unless `ECK_CRM_EMPTY_ANSWERS` says otherwise.
const EMPTY_BY_DEFAULT: [&str; 4] = [
    // while the store holds no connected account and nothing here can make one; the reference without one says the same
    // (`contract/v2.74.0/fresh/birth-1/calls.json`). WP-092 takes these three out
    "myConnectedAccounts",
    "myMessageChannels",
    "myCalendarChannels",
    // while no installed application has a menu item, a variable, a connection or a health check of the user's own
    // (`contract/v2.74.0/screens/answers.json`). WP-094 takes it out
    "myApplicationPreferences",
];

/// Every operation that can be answered as a list with nothing in it. The last is not true of the reference, which has the channel
/// "General": only where it is named.
pub const EMPTY_ANSWER_CAPABLE: [&str; 5] = [
    EMPTY_BY_DEFAULT[0],
    EMPTY_BY_DEFAULT[1],
    EMPTY_BY_DEFAULT[2],
    EMPTY_BY_DEFAULT[3],
    "agentChatChannels",
];

/// The reason one of [`OWNED`] is refused by name, whoever asks; `empty_answers` are the operations whose empty answer is
/// switched on.
pub fn not_served(name: &str, empty_answers: &BTreeSet<String>) -> Option<String> {
    let why = match name {
        name if EMPTY_ANSWER_CAPABLE.contains(&name) => {
            if empty_answers.contains(name) {
                return None;
            }
            not_built(name)
        }
        "agentChatChannelSummaries" | "agentChatChannelThreadIds" | "inboxAttention" => format!(
            "{name} is not served: it is computed from agent chat threads, which depend on who asks (viewer-scoped, \
             refused by name since WP-052); the reference answers with the caller's own threads, so an empty answer would be a \
             different one"
        ),
        "recordPermissions" => {
            "recordPermissions is not served: it is the caller's permission on each record asked about, which depends on the \
             record (its owner) and not only on the role; enforcement and record-level permission are WP-067"
                .into()
        }
        "frontComponent" => {
            "frontComponent(id) is not served: the stored list of front components does not hold `applicationVariables` (the \
             single form answers it, to a session only; the list has null), so the item of the list would differ in a field the \
             frontend asks"
                .into()
        }
        "onlineWorkspaceMemberIds" | "updateTabPresence" => format!(
            "{name} is not served: this server keeps no presence, and the reference's answer depends on the caller (an Admin is \
             answered, a Guest is told \"Entity performing the request does not have permission\")"
        ),
        _ => return None,
    };
    Some(why)
}

/// What one of [`OWNED`] that is served leaves out.
pub fn served_in_part(name: &str) -> Option<&'static str> {
    match name {
        "currentUser" => Some(
            "to a session only; not with `userWorkspaces`, `workspaces` or the view lists of `currentWorkspace` selected; not for a \
             role whose permissions cannot be computed",
        ),
        "myConnectedAccounts" | "myMessageChannels" | "myCalendarChannels" => Some(
            "an empty list, while nothing here can connect an account (WP-092)",
        ),
        "myApplicationPreferences" => Some(
            "an empty list, while no installed application has a setting of the user's own (WP-094)",
        ),
        "callRecordingIdForCalendarEvent" => Some(
            "to a session that may read recordings, for an event without one; the recording of an event that has one is refused by name (WP-092)",
        ),
        "onEventSubscription" => Some(
            "the stream carries what writes of views and of the navigation menu change; no record event and no queue job is ever sent (WP-079)",
        ),
        _ => None,
    }
}

pub const ENV_EMPTY_ANSWERS: &str = "ECK_CRM_EMPTY_ANSWERS";
pub const ENV_STREAMS_PER_SESSION: &str = "ECK_CRM_STREAMS_PER_SESSION";
pub const ENV_STREAMS_TOTAL: &str = "ECK_CRM_STREAMS_TOTAL";

/// The parts of `currentWorkspace` the state holds, as the data file lists them, with the query of each.
const WORKSPACE_PARTS: [(&str, &str); 13] = [
    (
        "scalars",
        contract_text!("schema/full-selection/currentWorkspace.part-scalars.graphql"),
    ),
    (
        "workspaceUrls",
        contract_text!("schema/full-selection/currentWorkspace.part-workspaceUrls.graphql"),
    ),
    (
        "featureFlags",
        contract_text!("schema/full-selection/currentWorkspace.part-featureFlags.graphql"),
    ),
    (
        "iframeMediaPermissions",
        contract_text!(
            "schema/full-selection/currentWorkspace.part-iframeMediaPermissions.graphql"
        ),
    ),
    (
        "aiChatAssistantProfile",
        contract_text!(
            "schema/full-selection/currentWorkspace.part-aiChatAssistantProfile.graphql"
        ),
    ),
    (
        "aiDataPolicy",
        contract_text!("schema/full-selection/currentWorkspace.part-aiDataPolicy.graphql"),
    ),
    (
        "defaultRole",
        contract_text!("schema/full-selection/currentWorkspace.part-defaultRole.graphql"),
    ),
    (
        "workspaceCustomApplication",
        contract_text!(
            "schema/full-selection/currentWorkspace.part-workspaceCustomApplication.graphql"
        ),
    ),
    (
        "installedApplications",
        contract_text!("schema/full-selection/currentWorkspace.part-installedApplications.graphql"),
    ),
    (
        "billingCustomer",
        contract_text!("schema/full-selection/currentWorkspace.part-billingCustomer.graphql"),
    ),
    (
        "billingSubscriptions",
        contract_text!("schema/full-selection/currentWorkspace.part-billingSubscriptions.graphql"),
    ),
    (
        "currentBillingSubscription",
        contract_text!(
            "schema/full-selection/currentWorkspace.part-currentBillingSubscription.graphql"
        ),
    ),
    (
        "billingEntitlements",
        contract_text!("schema/full-selection/currentWorkspace.part-billingEntitlements.graphql"),
    ),
];

/// What `crm-perm` reads of the roles, the flag catalogue and the objects: asked of the stored state.
pub(crate) const ROLES_QUERY: &str = "{ getRoles { id universalIdentifier canUpdateAllSettings canAccessAllTools canAccessAllAgentChatChannels \
    canReadAllObjectRecords canUpdateAllObjectRecords canSoftDeleteAllObjectRecords canDestroyAllObjectRecords \
    permissionFlags { id roleId flag } \
    objectPermissions { objectMetadataId canReadObjectRecords canUpdateObjectRecords canSoftDeleteObjectRecords \
    canDestroyObjectRecords restrictedFields unreadableFields uneditableFields } \
    fieldPermissions { id objectMetadataId fieldMetadataId roleId canReadFieldValue canUpdateFieldValue } \
    rowLevelPermissionFieldPermissions { id } rowLevelPermissionPredicates { id } \
    rowLevelPermissionPredicateGroups { id } rowLevelPermissionRules { id } } }";
pub(crate) const FLAGS_QUERY: &str = "{ getPermissionFlags { key permissionType } }";
pub(crate) const OBJECTS_QUERY: &str =
    "{ objects(paging: {first: 1000}) { edges { node { id universalIdentifier isSystem \
    isActive isRemote createdAt fieldsList { id universalIdentifier type } } } } }";

/// The member's own fields, as the record path shows them (the user-workspace id is ours, put in by hand).
const MEMBER_FIELDS: &str =
    "id name { firstName lastName } colorScheme uiScale openRecordIn avatarUrl locale \
    userEmail userId timeZone dateFormat timeFormat calendarStartDay numberFormat";
const PARTIAL_MEMBER_FIELDS: &str = "id name { firstName lastName } avatarUrl userEmail userId";
const MEMBERS_PAGE: usize = 200;
/// More members than this is a refusal, not a long answer.
const MEMBERS_MAX: usize = 20_000;

/// Configuration of this layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupConfig {
    pub empty_answers: BTreeSet<String>,
    pub caps: Caps,
    pub keepalive: Duration,
    /// The empty `next` frame besides the comment (the reference sends one every 30 seconds).
    pub next_every: Duration,
}

impl Default for StartupConfig {
    fn default() -> StartupConfig {
        StartupConfig {
            empty_answers: EMPTY_BY_DEFAULT.map(String::from).into(),
            caps: Caps::default(),
            keepalive: stream::KEEPALIVE,
            next_every: stream::NEXT_EVERY,
        }
    }
}

impl StartupConfig {
    /// From the environment: `ECK_CRM_EMPTY_ANSWERS` (a list of operations in place of the default one, or `none`) and the two caps.
    pub fn from_lookup(
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> anyhow::Result<StartupConfig> {
        let mut config = StartupConfig::default();
        if let Some(raw) = lookup(ENV_EMPTY_ANSWERS)
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty())
        {
            config.empty_answers.clear();
            let names = raw.split(',').map(str::trim);
            for name in names.filter(|n| !n.is_empty() && raw != "none") {
                if !EMPTY_ANSWER_CAPABLE.contains(&name) {
                    bail!(
                        "{ENV_EMPTY_ANSWERS}: {name:?} cannot be answered empty; the operations that can are {}",
                        EMPTY_ANSWER_CAPABLE.join(", ")
                    );
                }
                config.empty_answers.insert(name.to_owned());
            }
        }
        for (env, slot) in [
            (ENV_STREAMS_PER_SESSION, &mut config.caps.per_session),
            (ENV_STREAMS_TOTAL, &mut config.caps.total),
        ] {
            if let Some(raw) = lookup(env)
                .map(|r| r.trim().to_owned())
                .filter(|r| !r.is_empty())
            {
                let n: usize = raw.parse().ok().filter(|n| *n >= 1).ok_or_else(|| {
                    anyhow::anyhow!("{env}: must be a whole number of at least 1, not {raw:?}")
                })?;
                *slot = n;
            }
        }
        Ok(config)
    }
}

/// What the layer decided for one `POST /metadata`.
pub enum Handled {
    /// None of the root fields is this layer's: on to the state's reader.
    NotMine,
    /// An answer (or a refusal): the JSON body; `native` is whether it says `x-eck-served: native`.
    Reply { body: Value, native: bool },
    /// The event stream.
    Stream(Response),
}

pub struct Startup {
    schema: Schema,
    config: StartupConfig,
    streams: Arc<Streams>,
    intrinsics: Intrinsics,
    /// The queries of the workspace's parts, pruned as the importer prunes them (what was left out of the import cannot be read).
    parts: Vec<(&'static str, String)>,
}

impl Startup {
    pub fn new(config: StartupConfig) -> anyhow::Result<Startup> {
        let schema =
            Schema::from_introspection(&serde_json::from_str::<Value>(crate::state::SCHEMA)?)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        let intrinsics = Intrinsics::builtin().map_err(|e| anyhow::anyhow!("{e}"))?;
        let streams = Streams::new(config.caps);
        let state_config = crm_state::config::Config::parse(crate::state::CONFIG)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut parts = Vec::new();
        for (name, text) in WORKSPACE_PARTS {
            let pruned = crm_state::prune::prune(&schema, &state_config, text)
                .map_err(|e| anyhow::anyhow!("currentWorkspace part {name}: {e}"))?;
            parts.push((name, pruned.query));
        }
        Ok(Startup {
            schema,
            config,
            streams,
            intrinsics,
            parts,
        })
    }

    pub fn streams(&self) -> &Arc<Streams> {
        &self.streams
    }

    pub fn config(&self) -> &StartupConfig {
        &self.config
    }

    /// Decides one body of `POST /metadata` for the authenticated caller.
    pub async fn handle(
        &self,
        native: &Native,
        auth: &Authenticated,
        spoken: &Spoken,
        body: &[u8],
    ) -> Handled {
        let Ok(Value::Object(request)) = serde_json::from_slice::<Value>(body) else {
            return Handled::NotMine;
        };
        let Some(query) = request.get("query").and_then(Value::as_str) else {
            return Handled::NotMine;
        };
        let operation_name = request.get("operationName").and_then(Value::as_str);
        let variables = request.get("variables").cloned().unwrap_or(Value::Null);
        let Ok(doc) = crm_state::query::parse(query) else {
            return Handled::NotMine;
        };
        let Ok(op) = pick_operation(&doc, operation_name) else {
            return Handled::NotMine;
        };
        let root = match op.kind {
            OpKind::Query => self.schema.query.clone(),
            OpKind::Mutation => self.schema.mutation.clone().unwrap_or_default(),
            OpKind::Subscription => self.schema.subscription.clone().unwrap_or_default(),
        };
        let Ok(fields) = collect_fields(&self.schema, &op.fragments, &[op.selection], &root) else {
            return Handled::NotMine;
        };
        let names: Vec<&str> = fields
            .iter()
            .map(|f| f.name.as_str())
            .filter(|n| *n != "__typename")
            .collect();
        if !names.iter().any(|n| OWNED.contains(n)) {
            return Handled::NotMine;
        }
        if names.iter().any(|n| !OWNED.contains(n)) {
            return reply(refusal(
                "a start-up operation together with root fields that are not its own is not served",
            ), false);
        }
        let Authenticated::Session { session, .. } = auth else {
            return reply(refusal(
                "the caller's operations are answered for a signed-in member, not for an API key (the reference refuses a key too: \
                 \"requires a token bound to a user workspace\")",
            ), false);
        };
        let variables = match effective_variables(&op, &variables) {
            Ok(v) => v,
            Err(r) => return reply(refusal(&r.message), false),
        };
        // the schema's validation of a document is for queries (`validate::check` roots a document at Query); a mutation
        // is checked here argument by argument: only the arguments the field has, every required one, each of its type
        if op.kind == OpKind::Mutation {
            for field in &fields {
                let args = match resolve_args(&field.field.arguments, &variables) {
                    Ok(a) => a,
                    Err(r) => return reply(refusal(&r.message), false),
                };
                if let Err(why) = self.check_arguments(&root, &field.name, &args) {
                    return reply(refusal(&why), false);
                }
            }
        }
        if op.kind == OpKind::Query {
            match validate::check(&self.schema, &doc, &op, &variables) {
                Ok(None) => {}
                Ok(Some(invalid)) => return reply(json!({ "errors": [invalid.to_json()] }), true),
                Err(r) => return reply(refusal(&r.message), false),
            }
        }
        if op.kind == OpKind::Subscription {
            return self
                .subscribe(native, session, spoken, &fields, &variables)
                .await;
        }
        let mut data = Map::new();
        let mut errors = Vec::new();
        for field in &fields {
            if field.name == "__typename" {
                continue;
            }
            if field.field.alias.is_some() || !field.field.directives.is_empty() {
                return reply(
                    refusal("a start-up operation with an alias or a directive is not served"),
                    false,
                );
            }
            let args = match resolve_args(&field.field.arguments, &variables) {
                Ok(a) => a,
                Err(r) => return reply(refusal(&r.message), false),
            };
            let value = match field.name.as_str() {
                "currentUser" => self.current_user(native, auth, session, spoken).await,
                "callRecordingIdForCalendarEvent" => {
                    native.no_recording_of_event(auth, &args).await
                }
                // null for whoever may use the assistant: there is none here, and so no usage and no credits to show
                "aiChatUsage" | "aiChatUserCreditsUsage" => {
                    let held = holds(native, auth, ASSISTANT).await;
                    if let Ok(false) = held {
                        errors.push(rights::refused_root());
                    }
                    held.map(|_| Value::Null)
                }
                name => self
                    .operation(session, name, &args)
                    .map_err(|why| refusal(&why)),
            };
            let value = match value {
                Ok(v) => v,
                Err(refused) => {
                    info!(operation = %field.name, why = %refused["errors"][0]["message"], "refused: a start-up operation not served natively");
                    return reply(refused, false);
                }
            };
            let Some(def) = self.schema.field(&root, &field.name) else {
                return reply(
                    refusal(&format!("{root} has no field {}", field.name)),
                    false,
                );
            };
            match project_held(
                &self.schema,
                &op.fragments,
                &def.ty,
                &field.selections,
                &value,
            ) {
                Ok(v) => {
                    data.insert(field.name.clone(), v);
                }
                Err(r) => return reply(refusal(&r.message), false),
            }
        }
        info!(operations = %names.join(","), refused = errors.len(), "start-up operation served");
        let mut answer = json!({ "data": Value::Object(data) });
        if !errors.is_empty() {
            answer["errors"] = Value::Array(errors);
        }
        reply(answer, true)
    }

    /// The arguments of a root field against the schema: no argument it does not have, none missing that it requires, each
    /// of the type it has.
    fn check_arguments(
        &self,
        root: &str,
        name: &str,
        args: &Map<String, Value>,
    ) -> Result<(), String> {
        let Some(def) = self.schema.field(root, name) else {
            return Err(format!("{root} has no field {name}"));
        };
        for given in args.keys() {
            if !def.args.iter().any(|a| &a.name == given) {
                return Err(format!("{name} has no argument {given}"));
            }
        }
        for arg in &def.args {
            match args.get(&arg.name) {
                Some(v) if validate::value_ok(&self.schema, &arg.ty, v) => {}
                Some(_) => {
                    return Err(format!(
                        "the value of {name}({}:) does not fit its type {}",
                        arg.name,
                        arg.ty.render()
                    ))
                }
                None if arg.is_required() => {
                    return Err(format!("{name} needs the argument {}", arg.name))
                }
                None => {}
            }
        }
        Ok(())
    }

    /// One root field's value, or the reason it is refused.
    fn operation(
        &self,
        session: &StoredSession,
        name: &str,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        if let Some(why) = not_served(name, &self.config.empty_answers) {
            return Err(why);
        }
        match name {
            // switched on (`not_served`): a feature this server does not have
            name if EMPTY_ANSWER_CAPABLE.contains(&name) => Ok(json!([])),
            // nothing here can authorise an application, so a member has authorised none; the reference says the same to its callers
            "currentUserApplicationAuthorizations" => Ok(json!([])),
            "addQueryToEventStream" => {
                let input = event_input(args)?;
                let (stream, query) = (text(input, "eventStreamId")?, text(input, "queryId")?);
                self.streams
                    .add_query(stream, session.id.as_str(), query)
                    .map(Value::Bool)
                    .map_err(|r| r.to_string())
            }
            "removeQueryFromEventStream" => {
                let input = event_input(args)?;
                let (stream, query) = (text(input, "eventStreamId")?, text(input, "queryId")?);
                Ok(Value::Bool(self.streams.remove_query(
                    stream,
                    session.id.as_str(),
                    query,
                )))
            }
            other => Err(format!("the start-up operation {other} is not served")),
        }
    }

    /// `subscription OnEventSubscription`: opens the stream.
    async fn subscribe(
        &self,
        native: &Native,
        session: &StoredSession,
        spoken: &Spoken,
        fields: &[crm_state::query::Collected<'_>],
        variables: &Map<String, Value>,
    ) -> Handled {
        let [field] = fields else {
            return reply(
                refusal("a subscription with more than one root field is not served"),
                false,
            );
        };
        if field.name != "onEventSubscription" {
            return reply(
                refusal(&format!("the subscription {} is not served", field.name)),
                false,
            );
        }
        let args = match resolve_args(&field.field.arguments, variables) {
            Ok(a) => a,
            Err(r) => return reply(refusal(&r.message), false),
        };
        let Some(id) = args.get("eventStreamId").and_then(Value::as_str) else {
            return reply(
                refusal("onEventSubscription needs an eventStreamId as text"),
                false,
            );
        };
        let Some(identity) = native.identity().cloned() else {
            return reply(refusal("the event stream needs native identity"), false);
        };
        // the frames of a view write go to every stream of the session's workspace; the reference's frames follow the
        // subscription's selection, so `__typename` is sent where it was asked
        let typename = stream::selects_typename(&field.selections);
        let locale = match spoken {
            Ok(locale) => *locale,
            Err(why) => return reply(refusal(why), false),
        };
        // its first frame of a view write could not be told, and would close it
        if locale != SOURCE {
            if let Err(why) = native.state().speaks(locale).await {
                return reply(refusal(&format!("the event stream: {why}")), false);
            }
        }
        match self.streams.open_as(
            id,
            session.id.as_str(),
            session.workspace_id.as_str(),
            session.membership_id.as_str(),
            typename,
            locale,
        ) {
            Ok(guard) => {
                info!(
                    streams = self.streams.open_count(),
                    "an event stream is open"
                );
                let session = session.clone();
                let live = (identity.clone(), session.clone());
                let alive: stream::Alive = Arc::new(move || {
                    let (identity, session) = live.clone();
                    Box::pin(async move { identity.session_is_live(&session).await })
                });
                let expires_in = identity.expires_in(&session);
                Handled::Stream(stream::response_until(
                    guard,
                    self.config.keepalive,
                    self.config.next_every,
                    alive,
                    expires_in,
                ))
            }
            Err(why) => {
                warn!(%why, "an event stream is refused");
                reply(refusal(&why.to_string()), false)
            }
        }
    }

    // ---- GetCurrentUser -----------------------------------------------------------------------------------------

    /// `Err`: the body of the refusal.
    async fn current_user(
        &self,
        native: &Native,
        auth: &Authenticated,
        session: &StoredSession,
        spoken: &Spoken,
    ) -> Result<Value, Value> {
        let locale = spoken.as_deref().map_err(|why| refusal(why))?;
        native
            .state()
            .settled(|current| async move {
                let user = self.current_user_of(native, &current, auth, session, locale);
                (user.await, Wrote::Nothing)
            })
            .await
            .map_err(|unsettled| unsettled.refusal())?
            .map_err(|why| refusal(&why))
    }

    /// The whole `currentUser` of the caller, as a value that holds every field this server can say; a selection of
    /// a field it cannot is refused by name (`project_held`).
    async fn current_user_of(
        &self,
        native: &Native,
        current: &Current,
        auth: &Authenticated,
        session: &StoredSession,
        locale: &str,
    ) -> Result<Value, String> {
        let identity = native.identity().ok_or("native identity is not on")?;
        let state = native.state();
        current.fresh()?;
        let store = identity.store();
        let user = store
            .user_by_id(&session.user_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("the session's user is gone")?;
        let membership = store
            .membership_by_id(&session.membership_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("the session's membership is gone")?;
        let role_id = membership
            .role_id
            .as_ref()
            .ok_or("the caller's membership has no role, so what the caller may do is not known")?;

        // the permissions: the role's definition, computed (crm-perm)
        let snapshot = &current.snapshot;
        let roles = snapshot.roles.as_ref().map_err(String::clone)?;
        let role_json = roles.role(role_id.as_str())?;
        let computed = roles.computed(
            &snapshot.permissions.intrinsics,
            role_id.as_str(),
            "GetCurrentUser is refused for this caller",
        )?;

        // the workspace: the stored parts, joined
        let mut workspace = Map::new();
        for (part, query) in &self.parts {
            let data = state
                .ask_of(current, query, locale)
                .await
                .map_err(|e| format!("currentWorkspace.{part}: {e}"))?;
            let Some(Value::Object(fields)) = data.get("currentWorkspace").cloned() else {
                return Err(format!(
                    "currentWorkspace.{part} is not in the stored state"
                ));
            };
            for (k, v) in fields {
                workspace.insert(k, v);
            }
        }
        // what this server does not serve is answered off (WP-067 decision 6): named differences, data of the permission table
        self.intrinsics
            .not_served()
            .apply_to_workspace(&mut workspace);

        // the members
        let own_member = self
            .member(
                native,
                current,
                auth,
                &format!(
                    "filter: {{id: {{eq: {}}}}}, first: 1",
                    json!(membership.member_id)
                ),
                MEMBER_FIELDS,
            )
            .await?;
        let mut own = own_member
            .into_iter()
            .next()
            .ok_or("the caller's workspace member record is not in the store")?;
        set_user_workspace_id(&mut own);
        own["roles"] = json!([{
            "id": role_id.as_str(),
            "universalIdentifier": role_json["universalIdentifier"],
        }]);
        let mut live = Vec::new();
        let mut offset = 0;
        loop {
            let page = self
                .member(
                    native,
                    current,
                    auth,
                    &format!(
                        "first: {MEMBERS_PAGE}, offset: {offset}, orderBy: [{{createdAt: AscNullsFirst}}, {{id: AscNullsFirst}}]"
                    ),
                    PARTIAL_MEMBER_FIELDS,
                )
                .await?;
            let n = page.len();
            live.extend(page);
            if n < MEMBERS_PAGE {
                break;
            }
            offset += MEMBERS_PAGE;
            if live.len() > MEMBERS_MAX {
                return Err("more workspace members than this server shows in one answer".into());
            }
        }
        for m in &mut live {
            set_user_workspace_id(m);
        }
        let deleted: Vec<Value> = self
            .member(
                native,
                current,
                auth,
                "filter: {deletedAt: {is: NOT_NULL}}, first: 200",
                "id name { firstName lastName } avatarUrl userEmail",
            )
            .await?;

        // what is true of this server (decision 1): no impersonation, no invitation, a workspace address that is ours
        let origin = identity.primary_origin();
        let urls = json!({ "subdomainUrl": format!("{origin}/"), "customUrl": null });
        workspace.insert("workspaceUrls".into(), urls.clone());
        workspace.insert("workspaceMembersCount".into(), json!(live.len()));
        workspace.insert("allowImpersonation".into(), json!(false));
        workspace.insert("isPublicInviteLinkEnabled".into(), json!(false));
        workspace.insert("inviteHash".into(), Value::Null);

        let full_name = |m: &Value, part: &str| m["name"][part].as_str().unwrap_or("").to_owned();
        let available = json!({
            "availableWorkspacesForSignIn": [{
                "id": workspace.get("id").cloned().unwrap_or(Value::Null),
                "displayName": workspace.get("displayName").cloned().unwrap_or(Value::Null),
                "loginToken": null,
                "inviteHash": null,
                "personalInviteToken": null,
                "workspaceUrls": urls,
                "logo": workspace.get("logo").cloned().unwrap_or(Value::Null),
                "sso": [],
            }],
            "availableWorkspacesForSignUp": [],
        });
        let permissions: Vec<Value> = computed
            .objects
            .iter()
            .map(|o| permission_json(o, role_id.as_str()))
            .collect();
        Ok(json!({
            "id": user.id.as_str(),
            "firstName": full_name(&own, "firstName"),
            "lastName": full_name(&own, "lastName"),
            "email": user.email,
            "hasPassword": user.password_hash.is_some(),
            // decision 1: this server has no admin panel and no impersonation, whatever the recorded callers show
            "canAccessFullAdminPanel": false,
            "canImpersonate": false,
            "canDeleteUser": false,
            "supportUserHash": null,
            "onboardingStatus": "COMPLETED",
            "previousOnboardingStatus": null,
            // nothing in the store says who made the workspace; this server does not claim anyone did
            "isWorkspaceCreator": false,
            "workspaceMember": own,
            "workspaceMembers": live,
            "deletedWorkspaceMembers": deleted,
            "currentUserWorkspace": {
                "id": membership.membership.id.as_str(),
                "permissionFlags": self.intrinsics.not_served().told(&computed.permission_flags),
                "isImpersonating": false,
                // what every member starts with; `updateInboxNotificationSettings` is not served, so nobody has changed it
                "inboxNotificationLevel": "ALL_FOLLOWED",
                "isInboxNotificationPreviewEnabled": true,
                "inboxAttentionPreferences": { "member": [] },
                "objectRecordsPermissions": permissions,
                "twoFactorAuthenticationMethodSummary": [],
            },
            "currentWorkspace": Value::Object(workspace),
            "availableWorkspaces": available,
            "userVars": {},
        }))
    }

    /// Workspace members through the record path (the same forms the frontend's own record reads have), as plain
    /// nodes. A refusal of the record path is this layer's refusal.
    async fn member(
        &self,
        native: &Native,
        current: &Current,
        auth: &Authenticated,
        arguments: &str,
        fields: &str,
    ) -> Result<Vec<Value>, String> {
        let query =
            format!("{{ workspaceMembers({arguments}) {{ edges {{ node {{ {fields} }} }} }} }}");
        let body = json!({ "query": query }).to_string();
        let verdict = native.handle_by(current, body.as_bytes(), Some(auth)).await;
        match verdict {
            Verdict::Answer(v) => v["data"]["workspaceMembers"]["edges"]
                .as_array()
                .map(|edges| edges.iter().map(|e| e["node"].clone()).collect())
                .ok_or_else(|| "the workspace members could not be read".to_owned()),
            Verdict::Refused(v) => Err(format!(
                "the workspace members are not served by the record path: {}",
                reason_of(&v)
                    .or_else(|| v["errors"][0]["message"].as_str())
                    .unwrap_or("refused")
            )),
            Verdict::Forward => Err("the workspace members were not served natively".into()),
        }
    }
}

fn reply(body: Value, native: bool) -> Handled {
    Handled::Reply { body, native }
}

/// The reason an operation is "not built", with what the reference answers beside it.
fn not_built(name: &str) -> String {
    let (what, reference) = match name {
        "myConnectedAccounts" => (
            "connected mail and calendar accounts",
            "3 to 5 accounts per caller",
        ),
        "myMessageChannels" => ("message channels", "1 to 5 channels per caller"),
        "myCalendarChannels" => ("calendar channels", "1 to 3 channels per caller"),
        "myApplicationPreferences" => (
            "settings of an application that are the user's own",
            "the applications that have some",
        ),
        _ => ("agent chat channels", "one channel (\"General\")"),
    };
    format!(
        "{name} is not built: this server has no {what} (the objects are not among the imported ones and nothing can create \
         them); the reference answers with {reference}. The empty answer is switched off"
    )
}

fn event_input(args: &Map<String, Value>) -> Result<&Map<String, Value>, String> {
    args.get("input")
        .and_then(Value::as_object)
        .ok_or_else(|| "the registration needs an input object".to_owned())
}

fn text<'a>(input: &'a Map<String, Value>, name: &str) -> Result<&'a str, String> {
    input
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("the registration needs {name} as text"))
}

/// The user-workspace id is ours: the membership's id, which is the workspace member's id.
fn set_user_workspace_id(member: &mut Value) {
    if let Some(id) = member.get("id").cloned() {
        if let Some(m) = member.as_object_mut() {
            m.insert("userWorkspaceId".into(), id);
        }
    }
}

/// Does the caller's role hold this right? `Err`: the body of the refusal.
async fn holds(native: &Native, auth: &Authenticated, right: &str) -> Result<bool, Value> {
    native
        .state()
        .settled(|current| async move {
            let held = native.flags_of_caller(&current, auth).await;
            (held.map(|held| held.contains(right)), Wrote::Nothing)
        })
        .await
        .map_err(|unsettled| unsettled.refusal())?
        .map_err(|why| refusal(&why))
}

fn permission_json(o: &crm_perm::ObjectPermissions, role_id: &str) -> Value {
    json!({
        "objectMetadataId": o.object_id,
        "canCreateAllRecords": o.can_create,
        "canReadAllRecords": o.can_read,
        "canUpdateAllRecords": o.can_update,
        "canSoftDeleteAllRecords": o.can_soft_delete,
        "canDestroyAllRecords": o.can_destroy,
        "canReadSomeRecords": o.can_read_some,
        "unreadableFields": o.unreadable_fields,
        "uneditableFields": o.uneditable_fields,
        "rowLevelRecordsPermissions": o.rule.as_ref().map(|r| vec![rule_json(r, &o.object_id, role_id)]),
    })
}

/// The rule over an object's rows in the reference's shape. The stored state shows no rule, so the ids are ours: the same ones every time
/// for a role and an object.
fn rule_json(rule: &crm_perm::RowRule, object_id: &str, role_id: &str) -> Value {
    let id = |part: &str| {
        let digest = Sha256::digest(format!("row rule|{part}|{role_id}|{object_id}"));
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&digest[..16]);
        uuid::Builder::from_random_bytes(bytes)
            .into_uuid()
            .to_string()
    };
    let (rule_id, group_id) = (id("rule"), id("group"));
    let (mut predicates, mut groups) = (Vec::new(), Vec::new());
    if let Some(field) = &rule.empty_field {
        predicates.push(json!({
            "id": id("predicate"),
            "fieldMetadataId": field,
            "relationFieldMetadataId": null,
            "objectMetadataId": object_id,
            "operand": "IS_EMPTY",
            "subFieldName": null,
            "workspaceMemberFieldMetadataId": null,
            "workspaceMemberSubFieldName": null,
            "workspaceMemberRelationFieldMetadataId": null,
            "workspaceMemberRelationFilterFieldMetadataId": null,
            "workspaceMemberRelationFilterValues": null,
            "rowLevelPermissionPredicateGroupId": group_id,
            "positionInRowLevelPermissionPredicateGroup": null,
            "rowLevelPermissionRuleId": rule_id,
            "roleId": role_id,
            "value": null,
        }));
        groups.push(json!({
            "id": group_id,
            "parentRowLevelPermissionPredicateGroupId": null,
            "logicalOperator": "AND",
            "positionInRowLevelPermissionPredicateGroup": null,
            "rowLevelPermissionRuleId": rule_id,
            "canReadRecords": false,
            "canUpdateRecords": false,
            "canSoftDeleteRecords": false,
            "canDestroyRecords": false,
            "roleId": role_id,
            "objectMetadataId": object_id,
        }));
    }
    json!({
        "ruleId": rule_id,
        "canCreateRecords": rule.can_create,
        "canReadRecords": true,
        "canUpdateRecords": rule.can_update,
        "canSoftDeleteRecords": rule.can_soft_delete,
        "canDestroyRecords": rule.can_destroy,
        "predicates": predicates,
        "predicateGroups": groups,
        "unreadableFields": [],
        "uneditableFields": [],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(pairs: &[(&str, &str)]) -> anyhow::Result<StartupConfig> {
        StartupConfig::from_lookup(|name| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn the_empty_answers_that_are_true_here_are_on_and_a_list_or_none_replaces_them() {
        for unset in [&[][..], &[(ENV_EMPTY_ANSWERS, "  ")]] {
            let on = config(unset).unwrap().empty_answers;
            assert_eq!(on, EMPTY_BY_DEFAULT.map(String::from).into());
            assert!(not_served("myConnectedAccounts", &on).is_none());
            assert!(not_served("agentChatChannels", &on).is_some());
        }
        let none = config(&[(ENV_EMPTY_ANSWERS, "none")]).unwrap();
        assert!(none.empty_answers.is_empty());
        let c = config(&[(ENV_EMPTY_ANSWERS, "myConnectedAccounts, agentChatChannels")]).unwrap();
        assert_eq!(
            c.empty_answers
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["agentChatChannels", "myConnectedAccounts"]
        );
        // only the operations that can be answered empty; a count, a permission or the current user cannot
        for bad in [
            "currentUser",
            "agentChatChannelSummaries",
            "recordPermissions",
            "nothing",
        ] {
            assert!(config(&[(ENV_EMPTY_ANSWERS, bad)]).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_caps_are_read_and_must_be_positive_numbers() {
        let c = config(&[(ENV_STREAMS_PER_SESSION, "3"), (ENV_STREAMS_TOTAL, "9")]).unwrap();
        assert_eq!((c.caps.per_session, c.caps.total), (3, 9));
        assert_eq!(config(&[]).unwrap().caps, Caps::default());
        for bad in ["0", "-1", "many", "1.5"] {
            assert!(config(&[(ENV_STREAMS_TOTAL, bad)]).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_refusal_for_a_feature_this_server_lacks_says_what_the_reference_answers_and_names_no_setting(
    ) {
        for name in EMPTY_ANSWER_CAPABLE {
            let why = not_built(name);
            assert!(
                why.contains(name)
                    && why.contains("the reference answers with")
                    && !why.contains("ECK_"),
                "{why}"
            );
        }
    }

    #[test]
    fn an_object_read_in_part_is_told_with_its_rule_and_the_same_ids_every_time() {
        let mut object = crm_perm::ObjectPermissions {
            object_id: "o".into(),
            can_create: false,
            can_read: false,
            can_read_some: true,
            can_update: false,
            can_soft_delete: false,
            can_destroy: false,
            unreadable_fields: vec![],
            uneditable_fields: vec![],
            rule: None,
        };
        let told = permission_json(&object, "r");
        assert_eq!(told["canReadSomeRecords"], true);
        assert_eq!(told["canReadAllRecords"], false);
        assert_eq!(told["rowLevelRecordsPermissions"], Value::Null);
        object.rule = Some(crm_perm::RowRule {
            can_create: true,
            can_update: true,
            can_soft_delete: true,
            can_destroy: false,
            empty_field: Some("f".into()),
        });
        let told = permission_json(&object, "r");
        let rule = &told["rowLevelRecordsPermissions"][0];
        assert_eq!(rule["canDestroyRecords"], false);
        assert_eq!(rule["predicates"][0]["fieldMetadataId"], "f");
        assert_eq!(
            rule["predicates"][0]["rowLevelPermissionPredicateGroupId"],
            rule["predicateGroups"][0]["id"]
        );
        assert_eq!(told, permission_json(&object, "r"));
        assert_ne!(
            rule["ruleId"],
            permission_json(&object, "another")["rowLevelRecordsPermissions"][0]["ruleId"]
        );
    }

    #[test]
    fn the_workspace_parts_are_the_data_files() {
        let config = crm_state::config::Config::parse(crate::state::CONFIG).unwrap();
        let root = config.root("currentWorkspace").unwrap();
        let ours: Vec<&str> = WORKSPACE_PARTS.iter().map(|(n, _)| *n).collect();
        let theirs: Vec<&str> = root.parts.iter().map(String::as_str).collect();
        assert_eq!(
            ours, theirs,
            "the parts the gateway reads are the parts the importer imports"
        );
    }

    #[test]
    fn what_is_owned_is_what_the_schema_has() {
        let schema = Schema::from_introspection(
            &serde_json::from_str::<Value>(crate::state::SCHEMA).unwrap(),
        )
        .unwrap();
        for name in OWNED {
            let root = if [
                "updateTabPresence",
                "addQueryToEventStream",
                "removeQueryFromEventStream",
            ]
            .contains(&name)
            {
                schema.mutation.clone().unwrap()
            } else if name == "onEventSubscription" {
                schema.subscription.clone().unwrap()
            } else {
                schema.query.clone()
            };
            assert!(schema.field(&root, name).is_some(), "{name}");
        }
    }
}
