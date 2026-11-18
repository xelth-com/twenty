//! Entry point of the `crm-difftest` differential tester binary.

#![forbid(unsafe_code)]

use tracing::info;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    info!(
        name = env!("CARGO_BIN_NAME"),
        version = env!("CARGO_PKG_VERSION"),
        "starting"
    );
}
