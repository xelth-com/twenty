//! Entry point of the `eck-crm` gateway binary.

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;
use crm_gateway::clientconfig::ClientConfig;
use crm_gateway::commands;
use crm_gateway::config::{self, Config, NativeConfig, RecordConfig};
use crm_gateway::files::Files;
use crm_gateway::identity::IdentityConfig;
use crm_gateway::native::Native;
use crm_gateway::startup::{Startup, StartupConfig};
use crm_gateway::{app, record::Recorder};
use tracing::info;

/// The embedded store needs worker threads with at least 10 MiB of stack
/// (eck/crates/crm-store/src/lib.rs).
const WORKER_STACK_BYTES: usize = 10 * 1024 * 1024;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if commands::is_command(&args) {
        // a local command (`user set-password`, `key issue`, ...): works on a store directory, no server
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .thread_stack_size(WORKER_STACK_BYTES)
            .enable_all()
            .build()
            .context("cannot start the runtime")?;
        return runtime.block_on(async move {
            tokio::spawn(async move { commands::run(&args).await })
                .await
                .context("the command panicked")?
        });
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(WORKER_STACK_BYTES)
        .enable_all()
        .build()
        .context("cannot start the runtime")?;
    // `block_on` would run the future on the main thread, whose stack is small:
    // the work must run on the runtime's own worker threads.
    runtime.block_on(async { tokio::spawn(run()).await.context("the gateway panicked")? })
}

async fn run() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let config = Config::from_env()?;
    let native_config = NativeConfig::from_env()?;
    let identity_config = IdentityConfig::from_lookup(|name| std::env::var(name).ok())?;
    let wp066 = config::Wp066Config::from_lookup(|name| std::env::var(name).ok())?;
    // the public origin the frontend is told (the first configured one); None unless native identity is on
    let primary_origin = identity_config
        .as_ref()
        .and_then(|c| c.public_origins.first().cloned());

    info!(
        name = env!("CARGO_BIN_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        listen = %config.listen,
        upstream = %config.upstream,
        native = native_config.is_some(),
        "starting"
    );

    let native = match &native_config {
        Some(native_config) => {
            if std::env::var_os(config::ENV_NATIVE_DEFINITIONS).is_some() {
                tracing::warn!(
                    "{} is ignored: the definitions are those of the stored workspace state",
                    config::ENV_NATIVE_DEFINITIONS
                );
            }
            let mut native = Native::open(native_config, config.listen).await?;
            if identity_config.is_none() {
                tracing::warn!(
                    "DEVELOPMENT MODE: records are served with native identity off - who asks is NOT checked and permissions are NOT enforced (loopback only). Set ECK_CRM_NATIVE_IDENTITY=on for a gateway that enforces them."
                );
            }
            if config::native_state_from_env()? {
                native.enable_state();
            } else {
                tracing::warn!(
                    "{} is off: reads of workspace state on /metadata are not answered here, they go to the reference (development only). The state is loaded all the same: the definitions, the permissions and what a write leaves behind come from it.",
                    config::ENV_NATIVE_STATE
                );
            }
            if let Some(identity_config) = identity_config {
                native
                    .enable_identity(identity_config, config.listen)
                    .await?;
            }
            if native_config.writes {
                native.enable_writes(&config.upstream).await?;
            }
            Some(Arc::new(native))
        }
        None => {
            if identity_config.is_some() {
                anyhow::bail!(
                    "{}=on needs a store: set ECK_CRM_NATIVE_STORE",
                    crm_gateway::identity::ENV_NATIVE_IDENTITY
                );
            }
            if config::native_state_from_env()? {
                anyhow::bail!(
                    "{}=on needs a store: set ECK_CRM_NATIVE_STORE",
                    config::ENV_NATIVE_STATE
                );
            }
            None
        }
    };

    // the layers of WP-066: each needs what it stands on, and says what is missing
    let mut extras = app::Extras::default();
    if wp066.startup || wp066.front_dir.is_some() {
        let Some(origin) = primary_origin.as_deref() else {
            anyhow::bail!(
                "{} and {} need native identity ({}=on and {}): the address the frontend is told is the configured public origin",
                config::ENV_STARTUP,
                config::ENV_FRONT_DIR,
                crm_gateway::identity::ENV_NATIVE_IDENTITY,
                crm_gateway::identity::ENV_PUBLIC_ORIGINS
            );
        };
        let client_config = ClientConfig::new(origin, wp066.sign_in_prefilled)
            .context("the public origin is not an origin")?;
        if let Some(dir) = &wp066.front_dir {
            extras.files = Some(Arc::new(Files::open(dir, &client_config.json()).await?));
            info!(dir = %dir.display(), "serving the frontend's files");
        }
        extras.client_config = Some(Arc::new(client_config));
    }
    if wp066.startup {
        let native_ref = native
            .as_ref()
            .filter(|n| n.identity().is_some() && n.serves_state())
            .context(format!(
                "{}=on needs native identity and native state ({}=on)",
                config::ENV_STARTUP,
                config::ENV_NATIVE_STATE
            ))?;
        let startup = Arc::new(Startup::new(StartupConfig::from_lookup(|name| {
            std::env::var(name).ok()
        })?)?);
        // the frames of a view write go to the streams this layer opens
        native_ref.state().attach_streams(startup.streams().clone());
        // a session that is signed out gets nothing more: its streams are closed at once (WP-064 stage 3, part G)
        if let Some(identity) = native_ref.identity() {
            let streams = startup.streams().clone();
            identity.on_session_end(Arc::new(move |session: &str| {
                streams.close_session(session);
            }));
        }
        extras.startup = Some(startup);
        // no reference is configured unless ECK_CRM_UPSTREAM was set: nothing is forwarded to the default address
        extras.no_upstream = std::env::var_os(config::ENV_UPSTREAM).is_none();
        info!(
            no_upstream = extras.no_upstream,
            "the caller's start-up is on"
        );
    }

    let (recorder, writer) = match RecordConfig::from_env()? {
        Some(record) => {
            let (recorder, writer) = Recorder::start(&record).await?;
            info!(
                file = %writer.path().display(),
                principal = %record.principal,
                "recording requests"
            );
            (Some(recorder), Some(writer))
        }
        None => (None, None),
    };

    let router = app::router_full(&config, recorder, native, extras)?;
    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("cannot listen on {}", config.listen))?;
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
    .context("server error")?;
    // The router, and with it every sender to the writer, is gone: the
    // writer drains its queue and flushes.
    if let Some(writer) = writer {
        writer.finish().await;
    }
    Ok(())
}
