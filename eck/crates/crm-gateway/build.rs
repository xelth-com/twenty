// The release this gateway serves (WP-071): the one line of `eck/REFERENCE_VERSION`, handed to the code as
// `ECK_REFERENCE_VERSION`. Every contract file the gateway compiles in is read from `contract/<release>/`,
// so another release's data needs that file changed and nothing else.
use std::path::Path;
use std::process::exit;

fn main() {
    let eck = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let file = eck.join("REFERENCE_VERSION");
    println!("cargo:rerun-if-changed={}", file.display());
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) => fail(&format!("cannot read {}: {error}", file.display())),
    };
    let release = text.trim();
    let is_name = !release.is_empty()
        && release.len() <= 32
        && !release.contains("..")
        && release
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !is_name {
        fail(&format!("{} does not hold a release name", file.display()));
    }
    let schema = eck
        .join("contract")
        .join(release)
        .join("schema/metadata.json");
    if !schema.exists() {
        fail(&format!(
            "eck/REFERENCE_VERSION names {release}, but {} does not exist",
            schema.display()
        ));
    }
    println!("cargo:rustc-env=ECK_REFERENCE_VERSION={release}");
}

fn fail(message: &str) -> ! {
    eprintln!("error: {message}");
    exit(1)
}
