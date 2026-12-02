//! The release this gateway serves, taken from `eck/REFERENCE_VERSION` when it is built (`build.rs`).

pub const RELEASE: &str = env!("ECK_REFERENCE_VERSION");

/// The text of a file of the release's `contract/<release>/` directory, compiled in.
macro_rules! contract_text {
    ($path:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contract/",
            env!("ECK_REFERENCE_VERSION"),
            "/",
            $path
        ))
    };
}
pub(crate) use contract_text;
