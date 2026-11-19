//! Entry point of the `eck-crm` gateway binary.

#![forbid(unsafe_code)]

use std::net::SocketAddr;

use anyhow::Context;
use crm_gateway::config::{Config, RecordConfig};
use crm_gateway::{app, record::Recorder};
use tracing::info;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let config = Config::from_env()?;

    info!(
        name = env!("CARGO_BIN_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        listen = %config.listen,
        upstream = %config.upstream,
        "starting"
    );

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

    let router = app::router_with_recorder(&config, recorder)?;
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
