//! The release this gateway serves, taken from `eck/REFERENCE_VERSION` when it is built (`build.rs`).

pub const RELEASE: &str = env!("ECK_REFERENCE_VERSION");

// Cargo does not rerun the build script when another checkout built this crate into the same target directory last, so its
// release could be another checkout's; then this fails to compile instead.
const _: () = assert!(
    same_text(env!("ECK_BUILD_MANIFEST_DIR"), env!("CARGO_MANIFEST_DIR")),
    "the build script's output comes from another checkout sharing this target directory: run `cargo clean -p crm-gateway`"
);

const fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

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
