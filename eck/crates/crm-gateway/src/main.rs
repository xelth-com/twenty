//! Entry point of the `eck-crm` gateway binary.

#![forbid(unsafe_code)]

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;
use crm_gateway::config::{self, Config, NativeConfig, RecordConfig};
use crm_gateway::native::Native;
use crm_gateway::{app, record::Recorder};
use tracing::info;

/// The embedded store needs worker threads with at least 10 MiB of stack
/// (eck/crates/crm-store/src/lib.rs).
const WORKER_STACK_BYTES: usize = 10 * 1024 * 1024;

fn main() -> anyhow::Result<()> {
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
            let mut native = Native::open(native_config, config.listen).await?;
            if config::native_state_from_env()? {
                native.enable_state().await?;
            }
            if native_config.writes {
                native
                    .enable_writes(native_config, &config.upstream)
                    .await?;
            }
            Some(Arc::new(native))
        }
        None => {
            if config::native_state_from_env()? {
                anyhow::bail!(
                    "{}=on needs a store: set ECK_CRM_NATIVE_STORE and ECK_CRM_NATIVE_DEFINITIONS",
                    config::ENV_NATIVE_STATE
                );
            }
            None
        }
    };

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

    let router = app::router_with(&config, recorder, native)?;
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
