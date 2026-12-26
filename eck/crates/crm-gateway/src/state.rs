//! Native serving of workspace state (WP-062): a `POST /metadata` whose every root field is a
//! served state read - definitions with their labels and icons, views, page layouts, navigation and
//! command-menu items, applications and their components - is answered from the stored copy
//! (`crm-state`), equal to the reference, with `x-eck-served: native`. Everything else goes the way
//! it goes without this layer. Off by default (`ECK_CRM_NATIVE_STATE=on`), and, like native records,
//! only on a loopback address. The state is loaded either way: records are served by what it says.
//!
//! **Never a stale answer.** Until view editing is native (WP-064) a mutation on `/metadata` still
//! goes to the reference, and then the reference has moved and the copy has not. So a mutation that
//! is forwarded **marks the stored state stale**, in the store, first - unless every root field of it
//! is on the data file's list of operations that change no workspace state (page-view analytics, the
//! live-update registrations, the sign-in exchange, the application token pair; each with its
//! evidence). While the mark is set every state read is forwarded (or refused, per
//! `ECK_CRM_UNSERVED`) and the log says why. `crm-import --state` imports again and clears it. A
//! request that cannot be told apart from a mutation (not one JSON object with a query, a file
//! upload) marks the state stale too; one that the reference would reject at once (a document that
//! does not parse) does not.
//!
//! **No reference, no mark** (WP-064 stage 3, part A). With no upstream configured nothing is ever
//! marked stale: what would be forwarded is refused by name before any write. A document whose root
//! fields, resolved through fragments, include a view mutation goes to the native route (never
//! forwarded, never a mark); a JSON array (a batch) holding a view mutation in any element is
//! refused whole by name.
//!
//! **The caller's language** (WP-083). The state is stored in English; what the reference shows differently in another locale is stored
//! beside it and put in as the answer is made. A locale the store does not hold is not served.

mod change;
mod deleted_records;
mod identifiers;
pub mod model;
pub(crate) mod rights;
mod settled;
mod write;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use anyhow::{bail, Context};
use crm_exec::SearchDefinitions;
use crm_state::config::Config as StateConfig;
use crm_state::locale::{Language, LocaleTexts};
use crm_state::navigation::{self, Viewer};
use crm_state::norm::State;
use crm_state::query::{
    collect_fields, effective_variables, parse, pick_operation, resolve_args, OpKind, Operation,
};
use crm_state::reader::{Outcome, Reader};
use crm_state::schema::Schema;
use crm_state::viewstate::STATE_FORMAT;
use crm_state::Refusal;
use crm_store::{
    read_state_locale, read_state_mark, read_workspace, ModelStamp, StateMark, StateStale, Store,
    StoredWorkspace,
};
use serde_json::{json, Map, Value};
use tokio::sync::{Mutex, RwLock};
use tracing::{info, warn};

use crate::config::Unserved;
use crate::locale::{self, Spoken, SOURCE};
use crate::native::refusal;
use crate::release::contract_text;
use crate::snapshot::{Beside, Models, WorkspaceSnapshot};
use crate::stream::{Owned, Streams};
use crate::surface::Decisions;

pub(crate) use settled::{Unsettled, Wrote};
pub(crate) use write::view_mutation;
pub use write::{Callers, ViewCaller, MAX_ATTEMPTS, VIEW_WRITE_CONDITION};

/// The schema snapshot and the data file the gateway is built with: fixed by the reference it
/// serves (the release of `eck/REFERENCE_VERSION`), so they are in the binary.
pub(crate) const SCHEMA: &str = contract_text!("schema/metadata.json");
pub(crate) const CONFIG: &str = include_str!("../../../compat/workspace-state.json");

/// What the gateway does with one `POST /metadata`.
#[derive(Debug, Clone, PartialEq)]
pub enum StateVerdict {
    /// Answered from the stored state: the JSON body of the response.
    Answer(Value),
    /// A state read that is not served: the JSON body of the refusal.
    Refused(Value),
    /// Not ours (or not served and `ECK_CRM_UNSERVED=forward`): the proxy.
    Forward,
    /// A view write that the rule answered (WP-064): the HTTP status and the whole body in the reference's words (the
    /// four forms of doc 14, or the answer of the mutation). Served natively.
    Reply { status: u16, body: Value },
}

const NO_STATE: &str = "the store holds no workspace state";

/// What is loaded: the state in memory, the model made from it, and the mark they were read with. A write by another process moves
/// the revision, an import the generation (and restarts the revision): the state is read again when the mark is ahead.
#[derive(Clone)]
struct Loaded {
    generation: String,
    revision: u64,
    model_revision: u64,
    state: Arc<State>,
    snapshot: Arc<WorkspaceSnapshot>,
    beside: Arc<Beside>,
}

impl Loaded {
    /// This, when it is what a store with this mark holds. A mark of an earlier revision was read before the write that swapped
    /// this in.
    fn as_marked(&self, mark: &StateMark) -> Option<Current> {
        (self.generation == mark.generation && self.revision >= mark.revision).then(|| Current {
            state: self.state.clone(),
            snapshot: self.snapshot.clone(),
            beside: self.beside.clone(),
            generation: self.generation.clone(),
            revision: self.revision,
            model_revision: self.model_revision,
            stale: mark.stale.clone(),
        })
    }
}

/// How often a state read overtaken by a view write is made again; the next one is made with the view writes held back.
const MAX_REREADS: usize = 3;

/// How long the frames of a view write trail its commit. The page of v2.74.0 puts an answer over what frames gave it, and
/// was written against frames that leave 0.1 to 0.3 s after the commit (`docs/notes/v2.74.0-browser.md`): an answer made
/// just before a commit has to be out before its frames.
pub const FRAME_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// The metadata events of a write, one list per frame.
pub(crate) enum Frames {
    Views(Vec<Vec<crm_views::Event>>),
    Model(Vec<Vec<Owned>>),
}

/// The frames of a write on their way to the streams.
struct DueFrames {
    due: tokio::time::Instant,
    /// `StateServing::cuts` at the commit: after a cut the clients read the state again, and frames of before are not sent.
    cut: u64,
    workspace: String,
    frames: Frames,
    /// The state before and after the write: what the frames say in another language than English.
    before: Current,
    after: Current,
}

/// Tests only (`test-hooks`): where a state read stands when it awaits the hook.
#[cfg(feature = "test-hooks")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadStage {
    /// A request has taken the state it is answered from.
    Taken,
    /// An answer is made; the look for a newer state follows.
    Made,
    /// The look found nothing newer; the answer is given next.
    Looked,
    /// The last answer is made, the view writes still held back.
    HeldBack,
    /// The state was read anew and is held next.
    Loaded,
}

#[cfg(feature = "test-hooks")]
pub type ReadHook = Arc<
    dyn Fn(ReadStage) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>
        + Send
        + Sync,
>;

/// The stored state of one moment and the model made from it. A request takes it once and is answered from it to the end.
#[derive(Clone)]
pub struct Current {
    pub(crate) state: Arc<State>,
    pub(crate) snapshot: Arc<WorkspaceSnapshot>,
    pub(crate) beside: Arc<Beside>,
    pub(crate) generation: String,
    pub(crate) revision: u64,
    pub(crate) model_revision: u64,
    pub(crate) stale: Option<StateStale>,
}

impl Current {
    pub fn state(&self) -> &State {
        &self.state
    }

    pub(crate) fn model(&self) -> ModelStamp {
        ModelStamp {
            generation: self.generation.clone(),
            model_revision: self.model_revision,
            stale: self.stale.is_some(),
        }
    }

    /// `Err`: why the state may not be read as the workspace's.
    pub(crate) fn fresh(&self) -> Result<(), String> {
        match &self.stale {
            Some(s) => Err(format!(
                "the stored workspace state is stale since {}: {}",
                s.at, s.reason
            )),
            None => Ok(()),
        }
    }
}

/// The texts of the locales asked for since the model of this generation and revision was made: a change of labels changes them.
type HeldTexts = ((String, u64), HashMap<String, Arc<LocaleTexts>>);

pub struct StateServing {
    store: Arc<dyn Store>,
    schema: Schema,
    config: StateConfig,
    unserved: Unserved,
    models: Models,
    loaded: RwLock<Option<Loaded>>,
    /// Held by the one who loads the state anew.
    loading: Mutex<()>,
    texts: RwLock<HeldTexts>,
    /// The writes of this workspace, one at a time in this process (decision 7): held from the computation of the caller
    /// and the read of the state the rule is applied to until the swap of the new one, its frames queued (owned, so that
    /// the commit's own task holds it to its end).
    writing: Arc<Mutex<()>>,
    /// The event streams of the signed-in sessions, once the start-up layer has made them (`attach_streams`): the frames
    /// of a committed write go to every stream of the workspace.
    streams: OnceLock<Arc<Streams>>,
    /// To the one task that hands the frames of the view writes to the streams, in the order of the writes.
    frames: OnceLock<tokio::sync::mpsc::UnboundedSender<DueFrames>>,
    /// How often the streams were closed in place of frames (a write of unknown outcome).
    cuts: Arc<std::sync::atomic::AtomicU64>,
    #[cfg(feature = "test-hooks")]
    read_hook: std::sync::Mutex<Option<ReadHook>>,
    #[cfg(feature = "test-hooks")]
    built: std::sync::atomic::AtomicUsize,
}

impl StateServing {
    /// Opens the serving state from a store: the store must hold an import of the workspace state
    /// of the reference the data file is for.
    pub async fn open(
        store: Arc<dyn Store>,
        unserved: Unserved,
        models: Models,
    ) -> anyhow::Result<StateServing> {
        let stored = read_workspace(store.as_ref())
            .await
            .context("reading the stored state")?;
        StateServing::of(store, unserved, models, stored)
    }

    /// The same from what was read of the store.
    pub(crate) fn of(
        store: Arc<dyn Store>,
        unserved: Unserved,
        models: Models,
        stored: StoredWorkspace,
    ) -> anyhow::Result<StateServing> {
        let schema = Schema::from_introspection(
            &serde_json::from_str::<Value>(SCHEMA).context("the schema snapshot is not JSON")?,
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let config = StateConfig::parse(CONFIG).map_err(|e| anyhow::anyhow!("{e}"))?;
        let Some((mark, rows)) = stored.state else {
            bail!(
                "native state: the store holds no imported workspace state, from which the gateway takes the definitions, the \
                 permissions and what a write leaves behind. Run `crm-import --state-only --from <the reference> \
                 --key-file <file> --to <store directory>` first"
            );
        };
        if mark.reference != config.reference {
            bail!(
                "native state: the stored state is of {}, this gateway serves {}",
                mark.reference,
                config.reference
            );
        }
        // No converter and no second reader: a state of another format is not opened, and the one who starts the
        // gateway is told how to get one it can read.
        if mark.format != STATE_FORMAT {
            bail!("native state: {}", wrong_format(mark.format));
        }
        let state = Arc::new(State::from_stored(rows).context("loading the stored state")?);
        info!(
            entities = state.entities.len(),
            view_rows = state.views.rows.len(),
            revision = state.revision,
            roots = state.roots.len(),
            at = %mark.at,
            stale = mark.stale.is_some(),
            locales = mark.locales.len() + 1,
            "the workspace state is loaded"
        );
        if let Some(s) = &mark.stale {
            warn!(at = %s.at, reason = %s.reason, "the stored workspace state is marked stale: state reads are not served until it is imported again");
        }
        let beside = Arc::new(Beside {
            import: stored.import,
            row: stored.model,
        });
        let snapshot = snapshot_of(&models, &schema, &config, &state, &beside)?;
        Ok(StateServing {
            store,
            schema,
            config,
            unserved,
            models,
            loaded: RwLock::new(Some(Loaded {
                generation: mark.generation,
                revision: mark.revision,
                model_revision: mark.model_revision,
                state,
                snapshot,
                beside,
            })),
            loading: Mutex::default(),
            texts: RwLock::default(),
            writing: Arc::new(Mutex::new(())),
            streams: OnceLock::new(),
            frames: OnceLock::new(),
            cuts: Arc::default(),
            #[cfg(feature = "test-hooks")]
            read_hook: std::sync::Mutex::new(None),
            #[cfg(feature = "test-hooks")]
            built: Default::default(),
        })
    }

    /// The answer of a read of the stored state that this gateway makes for itself (to compose an answer from
    /// several state reads, WP-066): the `data` of `query` in the caller's language, or the reason it could not be
    /// answered - the state is stale, a field was not imported, the query is invalid.
    pub(crate) async fn ask_of(
        &self,
        current: &Current,
        query: &str,
        locale: &str,
    ) -> Result<Value, String> {
        current.fresh()?;
        let texts = self
            .texts_of(current, locale)
            .await
            .map_err(|r| r.to_string())?;
        answer_of(
            &self.schema,
            &self.config,
            &current.state,
            texts.as_deref(),
            query,
        )
    }

    /// What `search` reads of each object, with its labels in the caller's language.
    pub(crate) async fn searched(
        &self,
        current: &Current,
        locale: &str,
    ) -> Result<Arc<SearchDefinitions>, String> {
        current.fresh()?;
        if let Some(found) = current.snapshot.searched_in(locale) {
            return Ok(found);
        }
        let answer = self
            .ask_of(current, SearchDefinitions::QUERY, locale)
            .await?;
        let found = Arc::new(SearchDefinitions::from_answer(&answer)?);
        current.snapshot.keep_searched(locale, found.clone());
        Ok(found)
    }

    /// Whether anything can be told in this language: the stored state holds its texts.
    pub async fn speaks(&self, locale: &str) -> Result<(), String> {
        let current = self.current().await.map_err(|e| e.to_string())?;
        self.texts_of(&current, locale)
            .await
            .map(|_| ())
            .map_err(|r| r.to_string())
    }

    /// The texts of a locale that belong to the state read: none for the language it is stored in, a refusal for a locale the store does
    /// not hold (or holds of another model).
    async fn texts_of(
        &self,
        current: &Current,
        locale: &str,
    ) -> Result<Option<Arc<LocaleTexts>>, Refusal> {
        if locale == self.config.locale {
            return Ok(None);
        }
        let of = (current.generation.clone(), current.model_revision);
        {
            let held = self.texts.read().await;
            if held.0 == of {
                if let Some(texts) = held.1.get(locale) {
                    return Ok(Some(texts.clone()));
                }
            }
        }
        let refused = |why: String| Refusal::new("locale", why);
        let (mark, text) = read_state_locale(self.store.as_ref(), locale)
            .await
            .map_err(|e| refused(format!("the texts of {locale} cannot be read: {e}")))?
            .ok_or_else(|| {
                refused(format!(
                    "the caller's language is {locale}, and the stored workspace state was not imported in it (`crm-import --state-only --locales`, which replaces that state, native view changes included)"
                ))
            })?;
        if (mark.generation, mark.model_revision) != of {
            return Err(refused(format!(
                "the workspace state was imported again, or its model changed, while its texts in {locale} were read"
            )));
        }
        let texts =
            Arc::new(LocaleTexts::from_text(locale, &text).map_err(|e| refused(e.to_string()))?);
        let mut held = self.texts.write().await;
        if held.0 != of {
            *held = (of, HashMap::new());
        }
        held.1.insert(locale.to_owned(), texts.clone());
        Ok(Some(texts))
    }

    /// The event streams the frames of a committed write are published to (set once; a second call changes nothing).
    pub fn attach_streams(&self, streams: Arc<Streams>) {
        let _ = self.streams.set(streams);
    }

    /// Tests only: see [`ReadStage`].
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn set_read_hook(&self, hook: Option<ReadHook>) {
        *self.read_hook.lock().unwrap() = hook;
    }

    /// Tests only: how often a model was built after the start.
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn models_built(&self) -> usize {
        self.built.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[cfg(feature = "test-hooks")]
    async fn at(&self, stage: ReadStage) {
        let hook = self.read_hook.lock().unwrap().clone();
        if let Some(hook) = hook {
            hook(stage).await;
        }
    }

    /// What a new read would answer from, when that is no longer what `read` holds: a view write swapped the state in
    /// memory, a write of unknown outcome dropped it, or the store was replaced. Taken as a new read takes it. A read that went to
    /// the store (`live`) asks the mark there: memory is behind between a commit and its swap, and does not know of a stale mark.
    async fn newer_than(&self, read: &Current, live: bool) -> anyhow::Result<Option<Current>> {
        let moved = if live {
            let mark = read_state_mark(self.store.as_ref()).await?;
            mark.is_none_or(|m| {
                m.generation != read.generation || m.revision != read.revision || m.stale.is_some()
            })
        } else {
            let loaded = self.loaded.read().await;
            let held = loaded.as_ref();
            held.is_none_or(|l| l.generation != read.generation || l.revision != read.revision)
        };
        if !moved {
            return Ok(None);
        }
        let newest = self.current().await?;
        let same = newest.generation == read.generation && newest.revision == read.revision;
        Ok((!same || newest.stale.is_some()).then_some(newest))
    }

    fn unreadable(&self, e: anyhow::Error) -> StateVerdict {
        self.unserved_verdict(format!("the stored workspace state cannot be read: {e}"))
    }

    /// What the store holds now: what is loaded, or loaded again when an import or a write of another process replaced it. The
    /// marks and the rows are read together (one read): a state is never built from a mark of one moment and rows of another. The
    /// model is made again only where the mark names another one: a view write changes no definition.
    pub(crate) async fn current(&self) -> anyhow::Result<Current> {
        if let Some(current) = self.as_marked().await? {
            return Ok(current);
        }
        // Loaded once for all who wait, and beside `loaded`: who is answered by the state held there is not kept waiting.
        let _one_at_a_time = self.loading.lock().await;
        loop {
            if let Some(current) = self.as_marked().await? {
                return Ok(current);
            }
            let held = self.loaded.read().await.clone();
            let stored = read_workspace(self.store.as_ref()).await?;
            let (mark, rows) = stored.state.context(NO_STATE)?;
            if mark.format != STATE_FORMAT {
                bail!("{}", wrong_format(mark.format));
            }
            let state = Arc::new(State::from_stored(rows)?);
            let same_model = held.as_ref().filter(|l| {
                l.generation == mark.generation && l.model_revision == mark.model_revision
            });
            let (snapshot, beside) = match same_model {
                Some(l) => (l.snapshot.clone(), l.beside.clone()),
                None => {
                    let beside = Arc::new(Beside {
                        import: stored.import,
                        row: stored.model,
                    });
                    let snapshot =
                        snapshot_of(&self.models, &self.schema, &self.config, &state, &beside)?;
                    #[cfg(feature = "test-hooks")]
                    self.built.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    // an import can bring an object this process has not seen
                    snapshot.ensure_objects(self.store.as_ref()).await?;
                    (snapshot, beside)
                }
            };
            #[cfg(feature = "test-hooks")]
            self.at(ReadStage::Loaded).await;
            let mut loaded = self.loaded.write().await;
            let of = |l: &Option<Loaded>| l.as_ref().map(|l| (l.generation.clone(), l.revision));
            // a write swapped its state in, or dropped the one held: what was just read may be the older one
            if of(&loaded) != of(&held) {
                continue;
            }
            *loaded = Some(Loaded {
                generation: mark.generation.clone(),
                revision: mark.revision,
                model_revision: mark.model_revision,
                state: state.clone(),
                snapshot: snapshot.clone(),
                beside: beside.clone(),
            });
            return Ok(Current {
                state,
                snapshot,
                beside,
                generation: mark.generation,
                revision: mark.revision,
                model_revision: mark.model_revision,
                stale: mark.stale,
            });
        }
    }

    /// What is loaded, where the mark in the store names it.
    async fn as_marked(&self) -> anyhow::Result<Option<Current>> {
        let mark = read_state_mark(self.store.as_ref())
            .await?
            .context(NO_STATE)?;
        let loaded = self.loaded.read().await;
        Ok(loaded.as_ref().and_then(|l| l.as_marked(&mark)))
    }

    fn unserved_verdict(&self, why: String) -> StateVerdict {
        match self.unserved {
            Unserved::Forward => {
                info!(%why, "forwarded: state read not served natively");
                StateVerdict::Forward
            }
            Unserved::Refuse => {
                info!(%why, "refused: state read not served natively");
                StateVerdict::Refused(refusal(&why))
            }
        }
    }

    /// The stored state may no longer be the reference's: say so, in the store, before the request
    /// goes on. When the mark cannot be written the request must not go on: `Err` is the refusal.
    async fn stale(&self, reason: String) -> Result<(), StateVerdict> {
        match self.store.mark_state_stale(&timestamp(), &reason).await {
            Ok(()) => {
                warn!(%reason, "the stored workspace state is marked stale");
                Ok(())
            }
            Err(error) => {
                warn!(%error, %reason, "the stale mark could not be written");
                Err(StateVerdict::Refused(json!({
                    "errors": [{
                        "message": format!("the stored workspace state could not be marked stale, so the request is not forwarded: {error}"),
                        "extensions": { "code": "eck_store_error" }
                    }],
                    "data": null
                })))
            }
        }
    }

    /// A `POST /metadata` that is not a JSON document the layer can read (a file upload, a batch):
    /// it may change state, so the state is marked stale; the request is forwarded. With no reference
    /// configured it is refused by name instead, and nothing is marked (WP-064 stage 3, part A).
    pub async fn note_unreadable(&self, what: &str, upstream: Upstream) -> StateVerdict {
        self.forward_marked(
            format!("a /metadata request that is {what} may change workspace state"),
            "",
            upstream,
        )
        .await
    }

    /// A request that may change workspace state goes to the reference: the state is marked stale first, then it is
    /// forwarded. With **no reference configured** it is refused by name before any write: a reference that does not exist
    /// cannot have changed, and the stored state is the truth. `decided` is what the refusal adds (`surface`).
    async fn forward_marked(
        &self,
        reason: String,
        decided: &str,
        upstream: Upstream,
    ) -> StateVerdict {
        match upstream {
            Upstream::None => {
                let why = format!(
                    "{reason}; it would be forwarded, and no reference server is configured to forward it to: nothing is marked{decided}"
                );
                info!(%why, "refused: ECK_CRM_UPSTREAM is not set");
                StateVerdict::Refused(refusal(&why))
            }
            Upstream::Configured => match self.stale(reason).await {
                Ok(()) => StateVerdict::Forward,
                Err(refused) => refused,
            },
        }
    }

    /// Decides one JSON body of `POST /metadata`.
    ///
    /// `locale` is the request's `x-locale`, taken as the caller's language (what it is for an API key).
    ///
    /// `callers` is who asks, made only for a view write (WP-064): with none (native identity or native writes off) a view
    /// write is refused by name.
    pub async fn handle(
        self: &Arc<Self>,
        body: &[u8],
        locale: Option<&str>,
        callers: Option<&dyn Callers>,
    ) -> StateVerdict {
        self.route(
            body,
            &Ok(locale::of_text(locale)),
            callers,
            Upstream::Configured,
        )
        .await
    }

    /// `handle` for the caller's language ([`crate::locale`]), told whether a reference server is configured behind the gateway (`upstream`): with none, nothing is ever
    /// marked stale - what would be forwarded is refused by name before any write (WP-064 stage 3, part A).
    pub async fn route(
        self: &Arc<Self>,
        body: &[u8],
        spoken: &Spoken,
        callers: Option<&dyn Callers>,
        upstream: Upstream,
    ) -> StateVerdict {
        let locale = spoken.as_ref().copied().unwrap_or(SOURCE);
        match self.decide(body, spoken, callers, upstream).await {
            StateVerdict::Answer(body) => StateVerdict::Answer(locale::localise(body, locale)),
            StateVerdict::Refused(body) => StateVerdict::Refused(locale::localise(body, locale)),
            StateVerdict::Reply { status, body } => StateVerdict::Reply {
                status,
                body: locale::localise(body, locale),
            },
            other => other,
        }
    }

    async fn decide(
        self: &Arc<Self>,
        body: &[u8],
        spoken: &Spoken,
        callers: Option<&dyn Callers>,
        upstream: Upstream,
    ) -> StateVerdict {
        let request = match serde_json::from_slice::<Value>(body) {
            Ok(Value::Object(request)) => request,
            // a batch: if any element is a view mutation the whole body is refused by name; one that holds none keeps the
            // old rule (mark, forward) when there is a reference to forward it to
            Ok(Value::Array(items)) => {
                if let Some(names) = items.iter().find_map(view_mutations_of) {
                    info!(mutations = %names.join(","), "refused: a batch that holds a view mutation");
                    return StateVerdict::Refused(refusal(&format!(
                        "a batch (a JSON array of {} operations) that holds a view mutation ({}) is not served: one view mutation per request, as observed",
                        items.len(),
                        names.join(", ")
                    )));
                }
                return self
                    .note_unreadable("a batch (a JSON array)", upstream)
                    .await;
            }
            _ => return self.note_unreadable("not one JSON object", upstream).await,
        };
        let Some(query) = request.get("query").and_then(Value::as_str) else {
            return self
                .note_unreadable("not a GraphQL document", upstream)
                .await;
        };
        let operation_name = request.get("operationName").and_then(Value::as_str);
        let variables = request.get("variables").cloned().unwrap_or(Value::Null);
        // A document the reference rejects before running anything changes nothing - but one that NAMES a view mutation is
        // never forwarded (WP-064 stage 4, part A): what this parser cannot read, the reference might
        let Ok(doc) = parse(query) else {
            return match named_view_mutations(query) {
                Some(names) => unreadable_view_write(&names, "does not parse"),
                None => StateVerdict::Forward,
            };
        };
        let Ok(op) = pick_operation(&doc, operation_name) else {
            return match named_view_mutations(query) {
                Some(names) => unreadable_view_write(
                    &names,
                    "does not parse into one operation that can be chosen",
                ),
                None => StateVerdict::Forward,
            };
        };
        match op.kind {
            OpKind::Subscription => StateVerdict::Forward,
            OpKind::Mutation => {
                // a document whose root fields, resolved through fragments (named and inline), include one of the seventeen
                // view mutations is a view write (or refused by name), never forwarded and never a reason for the mark: the
                // reference is not to learn of it, and the copy is the truth
                let top = root_field_names(&op);
                if top.iter().any(|n| write::is_view_mutation(n)) {
                    // a fragment at the root is a shape the recordings never show: refused by name on the native route
                    let in_fragment = op
                        .selection
                        .items
                        .iter()
                        .any(|i| !matches!(i, graphql_parser::query::Selection::Field(_)));
                    let spoken = match spoken {
                        Ok(locale) => *locale,
                        Err(why) => return StateVerdict::Refused(refusal(why)),
                    };
                    return self
                        .view_write(
                            query,
                            operation_name,
                            &variables,
                            &top,
                            in_fragment,
                            callers,
                            spoken,
                        )
                        .await;
                }
                let roots = self
                    .schema
                    .mutation
                    .as_deref()
                    .and_then(|m| {
                        collect_fields(&self.schema, &op.fragments, &[op.selection], m).ok()
                    })
                    .map(|c| c.into_iter().map(|c| c.name).collect::<Vec<_>>());
                match roots {
                    Some(names)
                        if !names.is_empty()
                            && names.iter().all(|n| {
                                self.config.no_state_operations.iter().any(|(o, _)| o == n)
                            }) =>
                    {
                        info!(operations = %names.join(","), "forwarded: a mutation that changes no workspace state");
                        StateVerdict::Forward
                    }
                    Some(names) => {
                        self.forward_marked(
                            format!("a forwarded /metadata mutation: {}", names.join(",")),
                            &Decisions::embedded().explain("/metadata", OpKind::Mutation, &names),
                            upstream,
                        )
                        .await
                    }
                    None => {
                        self.forward_marked(
                            "a forwarded /metadata mutation whose root fields could not be told"
                                .into(),
                            "",
                            upstream,
                        )
                        .await
                    }
                }
            }
            OpKind::Query => {
                let roots = collect_fields(
                    &self.schema,
                    &op.fragments,
                    &[op.selection],
                    &self.schema.query,
                )
                .unwrap_or_default();
                let ours =
                    !roots.is_empty() && roots.iter().all(|c| self.config.is_served(&c.name));
                if !ours {
                    return StateVerdict::Forward;
                }
                let locale = match spoken {
                    Ok(locale) => *locale,
                    Err(why) => return self.unserved_verdict(why.clone()),
                };
                let menu = Menu {
                    listed: roots.iter().any(|c| c.name == navigation::LIST),
                    items: roots
                        .iter()
                        .filter(|c| c.name == navigation::ONE)
                        .filter_map(|c| {
                            let variables = effective_variables(&op, &variables).ok()?;
                            let args = resolve_args(&c.field.arguments, &variables).ok()?;
                            Some(args.get("id")?.as_str()?.to_owned())
                        })
                        .collect(),
                    identified: query.contains(navigation::IDENTIFIER),
                };
                let started = std::time::Instant::now();
                let mut current = match self.current().await {
                    Ok(c) => c,
                    Err(e) => return self.unreadable(e),
                };
                // who asks, what is kept from them and the answer are of one state. `Err`: why it is not served
                let read = |current: Current| {
                    let (variables, menu, roots) = (&variables, &menu, &roots);
                    async move {
                        let withheld = rights::withheld(&current, query, roots, callers).await?;
                        let (viewer, identifiers) = menu.shown(&current, callers).await?;
                        let texts = self.texts_of(&current, locale).await;
                        let texts = texts.map_err(|r| r.to_string())?;
                        Reader::new(&self.schema, &self.config, &current.state)
                            .in_language(language(texts.as_deref()))
                            .shown_to(viewer, identifiers)
                            .withholding(withheld)
                            .read(query, operation_name, variables)
                            .map_err(|r| r.to_string())
                    }
                };
                // the identifiers are read from the records, and a refusal may come from a store ahead of this state
                let live = |outcome: &Result<Outcome, String>| menu.identified || outcome.is_err();
                // An answer older than a view write committed meanwhile would undo that write's frames in the page
                // (`FRAME_DELAY`): it is made again, the last time with the view writes held back.
                let mut rereads = 0;
                let outcome = loop {
                    if let Err(why) = current.fresh() {
                        return self.unserved_verdict(why);
                    }
                    #[cfg(feature = "test-hooks")]
                    self.at(ReadStage::Taken).await;
                    let outcome = read(current.clone()).await;
                    #[cfg(feature = "test-hooks")]
                    self.at(ReadStage::Made).await;
                    match self.newer_than(&current, live(&outcome)).await {
                        Ok(Some(newer)) => current = newer,
                        Ok(None) => {
                            #[cfg(feature = "test-hooks")]
                            self.at(ReadStage::Looked).await;
                            break outcome;
                        }
                        Err(e) => return self.unreadable(e),
                    }
                    if rereads == MAX_REREADS {
                        let _no_view_write = self.writing.lock().await;
                        match self.newer_than(&current, true).await {
                            Ok(Some(newest)) => current = newest,
                            Ok(None) => {}
                            Err(e) => return self.unreadable(e),
                        }
                        if let Err(why) = current.fresh() {
                            return self.unserved_verdict(why);
                        }
                        let outcome = read(current.clone()).await;
                        #[cfg(feature = "test-hooks")]
                        self.at(ReadStage::HeldBack).await;
                        // another process, and a stale mark, are not held back
                        match self.newer_than(&current, live(&outcome)).await {
                            Ok(None) => break outcome,
                            Ok(Some(newest)) => {
                                return match newest.fresh() {
                                    Ok(()) => StateVerdict::Refused(Unsettled::Moved.refusal()),
                                    Err(why) => self.unserved_verdict(why),
                                }
                            }
                            Err(e) => return self.unreadable(e),
                        }
                    }
                    rereads += 1;
                };
                match outcome {
                    Ok(Outcome::Answered(data)) => {
                        info!(
                            operation = operation_name.unwrap_or(""),
                            ms = started.elapsed().as_millis() as u64,
                            "state read served natively"
                        );
                        // moved, not copied: nothing slow stands between the look and the answer
                        StateVerdict::Answer(Value::Object(Map::from_iter([(
                            "data".to_owned(),
                            data,
                        )])))
                    }
                    Ok(Outcome::AnsweredWithErrors { errors, data }) => {
                        info!(
                            operation = operation_name.unwrap_or(""),
                            "state read of a row that is not there: answered NOT_FOUND as the reference does"
                        );
                        // the reference's order: `errors` before `data`
                        StateVerdict::Answer(json!({ "errors": errors, "data": data }))
                    }
                    Ok(Outcome::Invalid(e)) => {
                        info!(
                            operation = operation_name.unwrap_or(""),
                            "state read is invalid: answered with the reference's validation error"
                        );
                        StateVerdict::Answer(json!({ "errors": [e.to_json()] }))
                    }
                    Err(why) => self.unserved_verdict(why),
                }
            }
        }
    }
}

/// The model beside a state just loaded.
fn snapshot_of(
    models: &Models,
    schema: &Schema,
    config: &StateConfig,
    state: &State,
    beside: &Beside,
) -> anyhow::Result<Arc<WorkspaceSnapshot>> {
    match models {
        Models::Given(snapshot) => Ok(snapshot.clone()),
        Models::OfState(of) => {
            let ask = |query: &str| answer_of(schema, config, state, None, query);
            WorkspaceSnapshot::of_state(of, beside, state, &ask).map(Arc::new)
        }
    }
}

/// The `data` of a read the gateway makes for itself, whatever the state's age.
fn answer_of(
    schema: &Schema,
    config: &StateConfig,
    state: &State,
    texts: Option<&LocaleTexts>,
    query: &str,
) -> Result<Value, String> {
    let reader = Reader::new(schema, config, state).in_language(language(texts));
    match reader.read(query, None, &Value::Null) {
        Ok(Outcome::Answered(data)) => Ok(data),
        Ok(Outcome::AnsweredWithErrors { errors, .. }) => Err(format!(
            "an internal state read was answered with errors: {}",
            Value::Array(errors)
        )),
        Ok(Outcome::Invalid(e)) => Err(format!(
            "an internal state read is invalid: {}",
            e.to_json()
        )),
        Err(refusal) => Err(refusal.to_string()),
    }
}

/// The language of an answer: a locale's texts with the reference's catalog.
fn language(texts: Option<&LocaleTexts>) -> Language<'_> {
    Language {
        catalog: locale::catalog(),
        texts,
    }
}

/// What of a read of the menu is not served.
pub(crate) const MENU_READ_CONDITION: &str = "not when `targetRecordIdentifier` is asked of an item that points at a calendar event, an inbox thread or a record with a stored picture";

/// What a state read asks of the navigation menu.
struct Menu {
    listed: bool,
    /// The items asked for by id.
    items: Vec<String>,
    /// Whether the identifiers of the target records are asked for.
    identified: bool,
}

/// Who asks, and per item what its target record is shown as.
type MenuShown = (Viewer, BTreeMap<String, Value>);

impl Menu {
    /// The part of the answer that depends on who asks. `Err`: it cannot be told, and the read is not served.
    async fn shown(
        &self,
        current: &Current,
        callers: Option<&dyn Callers>,
    ) -> Result<MenuShown, String> {
        let (Some(callers), true) = (callers, self.listed || !self.items.is_empty()) else {
            return Ok(Default::default());
        };
        let state = &current.state;
        let viewer = callers.viewer(current).await?;
        let mut items: Vec<_> = self
            .items
            .iter()
            .filter_map(|id| state.navigation_item(id))
            .collect();
        if self.listed {
            items.extend(state.navigation_shown(&viewer).map_err(|r| r.to_string())?);
        }
        let targets: BTreeMap<&str, identifiers::Target> = items
            .into_iter()
            .filter_map(|item| {
                let (object, record) = navigation::target(item)?;
                Some((item.id.as_str(), (object.to_owned(), record.to_owned())))
            })
            .collect();
        if !self.identified || targets.is_empty() {
            return Ok((viewer, BTreeMap::new()));
        }
        let found = identifiers::read(
            current,
            state,
            targets.values().cloned().collect::<BTreeSet<_>>(),
            callers,
            true,
        )
        .await?;
        let shown = targets
            .into_iter()
            .filter_map(|(id, target)| Some((id.to_owned(), found.get(&target)?.clone())))
            .collect();
        Ok((viewer, shown))
    }
}

/// Whether a reference server is configured behind the gateway (`ECK_CRM_UPSTREAM`): with none, whatever would be forwarded is
/// refused by name, and nothing is ever marked stale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upstream {
    Configured,
    None,
}

/// The root fields of an operation, **resolved through fragments**: a named fragment spread is entered (once; an unknown
/// fragment is the reference's validation error and contributes nothing), an inline fragment too, whatever its type
/// condition or directives - a view mutation hidden under either is still a view mutation. No schema is needed, and the walk
/// is iterative (no depth to exhaust).
pub(crate) fn root_field_names(op: &Operation<'_>) -> Vec<String> {
    resolved_roots(op.selection, &op.fragments)
}

fn resolved_roots<'d>(
    selection: &'d crm_state::query::Sel,
    fragments: &HashMap<&'d str, &'d crm_state::query::FragDef>,
) -> Vec<String> {
    use graphql_parser::query::Selection;
    let mut out = Vec::new();
    let mut entered: HashSet<&str> = HashSet::new();
    // the items still to see, in reverse, so that the names come out in the document's order
    let mut todo: Vec<&Selection<'static, String>> = selection.items.iter().rev().collect();
    while let Some(item) = todo.pop() {
        match item {
            Selection::Field(f) => out.push(f.name.clone()),
            Selection::FragmentSpread(s) => {
                if let Some(f) = fragments.get(s.fragment_name.as_str()) {
                    if entered.insert(f.name.as_str()) {
                        todo.extend(f.selection_set.items.iter().rev());
                    }
                }
            }
            Selection::InlineFragment(i) => todo.extend(i.selection_set.items.iter().rev()),
        }
    }
    out
}

/// The view mutations of one element of a batch: every mutation operation of its document, its root fields resolved through
/// fragments. `None` when it holds none (or is no document that could run one).
fn view_mutations_of(item: &Value) -> Option<Vec<String>> {
    use graphql_parser::query::{Definition, OperationDefinition};
    let text = item.get("query")?.as_str()?;
    let Ok(doc) = parse(text) else {
        // a document this parser cannot read is a view mutation when it names one (WP-064 stage 4, part A)
        return named_view_mutations(text);
    };
    let fragments: HashMap<&str, &crm_state::query::FragDef> = doc
        .definitions
        .iter()
        .filter_map(|d| match d {
            Definition::Fragment(f) => Some((f.name.as_str(), f)),
            _ => None,
        })
        .collect();
    let found: Vec<String> = doc
        .definitions
        .iter()
        .filter_map(|d| match d {
            Definition::Operation(OperationDefinition::Mutation(m)) => Some(&m.selection_set),
            _ => None,
        })
        .flat_map(|s| resolved_roots(s, &fragments))
        .filter(|n| write::is_view_mutation(n))
        .collect();
    (!found.is_empty()).then_some(found)
}

/// The view mutations (the seventeen and the sixteen) a document's text names: every GraphQL name
/// (`[A-Za-z_][A-Za-z0-9_]*`) of the text **outside string literals, block strings and comments** (WP-064 stage 5, part C: a
/// name inside a string or a comment is no field of the document). Fail closed otherwise: a name anywhere else counts. `None`
/// when it names none. Read as bytes: every delimiter is ASCII, so a multi-byte character is never taken for one.
fn named_view_mutations(text: &str) -> Option<Vec<String>> {
    let b = text.as_bytes();
    let triple: &[u8] = b"\"\"\"";
    let mut found: Vec<String> = Vec::new();
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        match c {
            // a comment, to the end of its line
            b'#' => {
                while !matches!(b.get(i), None | Some(b'\n') | Some(b'\r')) {
                    i += 1;
                }
            }
            // a block string, to the next unescaped `"""`
            b'"' if b.get(i..i + 3) == Some(triple) => {
                i += 3;
                loop {
                    match b.get(i) {
                        None => break,
                        Some(b'\\') if b.get(i + 1..i + 4) == Some(triple) => i += 4,
                        Some(b'"') if b.get(i..i + 3) == Some(triple) => {
                            i += 3;
                            break;
                        }
                        Some(_) => i += 1,
                    }
                }
            }
            // a string, to the next unescaped `"` (a string does not span lines)
            b'"' => {
                i += 1;
                loop {
                    match b.get(i) {
                        None | Some(b'\n') | Some(b'\r') => break,
                        // an escape never hides a line end: LF, CR and CRLF end an ordinary string whatever stands before
                        // them (WP-064 stage 6, part A)
                        Some(b'\\') if matches!(b.get(i + 1), Some(b'\n') | Some(b'\r')) => break,
                        Some(b'\\') => i += 2,
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(_) => i += 1,
                    }
                }
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while matches!(b.get(i), Some(d) if d.is_ascii_alphanumeric() || *d == b'_') {
                    i += 1;
                }
                let name = text.get(start..i).unwrap_or_default();
                if write::is_view_mutation(name) && !found.iter().any(|f| f == name) {
                    found.push(name.to_string());
                }
            }
            // a number (its letters, as in `1e5`, are no name)
            c if c.is_ascii_digit() => {
                while matches!(b.get(i), Some(d) if d.is_ascii_alphanumeric() || *d == b'.' || *d == b'_')
                {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    (!found.is_empty()).then_some(found)
}

/// The refusal of a document that names a view mutation and cannot be read: never forwarded, never a reason for the mark.
fn unreadable_view_write(names: &[String], what: &str) -> StateVerdict {
    let why = format!(
        "a document that names a view mutation ({}) {what}: it is not served, and not forwarded",
        names.join(", ")
    );
    info!(%why, "refused: an unreadable view write");
    StateVerdict::Refused(refusal(&why))
}

/// What to say about a stored state that is not of the format this gateway reads.
fn wrong_format(found: u32) -> String {
    format!(
        "the stored workspace state is of format {found}, this gateway reads format {STATE_FORMAT}; import the state again from a {} reference (`crm-import --state-only --from <the reference> --key-file <file> --to <store directory>`), or, if it is of format 4 or 5, fill it (`crm-import --fill-definitions --to <store directory>`)",
        crate::release::RELEASE
    )
}

/// An instant as the store takes it: `2026-11-18T09:30:00.000000Z`.
fn timestamp() -> String {
    let since = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = since.as_secs() as i64;
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let in_day = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:06}Z",
        in_day / 3_600,
        in_day % 3_600 / 60,
        in_day % 60,
        since.subsec_micros()
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timestamp_has_the_stores_form() {
        let t = timestamp();
        assert_eq!(t.len(), "2026-11-18T09:30:00.000000Z".len());
        assert!(t.ends_with('Z') && &t[10..11] == "T");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_453), (2025, 12, 31));
    }

    #[test]
    fn the_importer_and_the_messages_name_the_same_locales() {
        let config = StateConfig::parse(CONFIG).unwrap();
        assert_eq!(config.locales, locale::catalog().locales());
        assert_eq!(config.locale, SOURCE);
    }
}
