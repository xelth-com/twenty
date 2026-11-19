//! Index definitions: the check that decides what may be written into an
//! index statement, the index's name, and the comment from which the paths of
//! an index are read back.
//!
//! The columns of `DEFINE INDEX ... FIELDS` are the one thing a statement of
//! this crate holds that is not a binding: a field name cannot be bound. They
//! come from definitions that users write, so [`validate`] is the boundary:
//! only segments that match `^[A-Za-z_][A-Za-z0-9_]{0,62}$` are ever written,
//! and nothing is sent to the database for a spec that has any other.

use crate::{IndexSpec, StoreError};

/// At most this many paths in one index.
pub const MAX_PATHS: usize = 8;

/// The longest path segment.
const MAX_SEGMENT: usize = 63;

/// Prefix of the comment of every index this crate defines.
const COMMENT_PREFIX: &str = "crm-store paths: ";

/// `^[A-Za-z_][A-Za-z0-9_]{0,62}$`, written out: ASCII only, no regular
/// expression engine (whose `$` could match before a trailing newline).
fn valid_segment(segment: &str) -> bool {
    let b = segment.as_bytes();
    !b.is_empty()
        && b.len() <= MAX_SEGMENT
        && (b[0].is_ascii_alphabetic() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// Refuses a spec with no paths, more than [`MAX_PATHS`], an empty path, or
/// a segment that is not an identifier.
pub(crate) fn validate(spec: &IndexSpec) -> Result<(), StoreError> {
    if spec.paths.is_empty() {
        return Err(StoreError::Invalid(
            "an index needs at least one path".into(),
        ));
    }
    if spec.paths.len() > MAX_PATHS {
        return Err(StoreError::Invalid(format!(
            "an index has at most {MAX_PATHS} paths, got {}",
            spec.paths.len()
        )));
    }
    for (i, path) in spec.paths.iter().enumerate() {
        if path.is_empty() {
            return Err(StoreError::Invalid(format!("path {i} is empty")));
        }
        for segment in path {
            if !valid_segment(segment) {
                return Err(StoreError::Invalid(format!(
                    "path {i}: segment {segment:?} is not an identifier \
                     ([A-Za-z_][A-Za-z0-9_]{{0,62}})"
                )));
            }
        }
    }
    Ok(())
}

/// `data.a.b, data.c`: the text after `FIELDS`. Only for a validated spec.
pub(crate) fn columns(spec: &IndexSpec) -> String {
    spec.paths
        .iter()
        .map(|path| format!("data.{}", path.join(".")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `a.b;c`: the paths in one string. Segments hold no `.` and no `;`.
fn canonical(spec: &IndexSpec) -> String {
    spec.paths
        .iter()
        .map(|path| path.join("."))
        .collect::<Vec<_>>()
        .join(";")
}

/// `ix_` and 32 hex digits: two FNV-1a 64-bit digests (different offsets) of
/// the canonical text of the paths. Stable across versions, which a `Hasher`
/// of the standard library is not promised to be.
pub(crate) fn name_of(spec: &IndexSpec) -> String {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let text = canonical(spec);
    let mut a: u64 = 0xcbf2_9ce4_8422_2325;
    let mut b: u64 = 0x8422_2325_cbf2_9ce4;
    for byte in text.bytes() {
        a = (a ^ u64::from(byte)).wrapping_mul(PRIME);
        b = (b ^ u64::from(byte)).wrapping_mul(PRIME);
    }
    format!("ix_{a:016x}{b:016x}")
}

/// The comment stored with the index: its paths, so that the name can be
/// resolved back to them.
pub(crate) fn comment_of(spec: &IndexSpec) -> String {
    format!("{COMMENT_PREFIX}{}", canonical(spec))
}

/// The spec of an index of the database, if it is one this crate made: the
/// comment decodes to paths that pass [`validate`], the name is the one those
/// paths give, and the columns are exactly those paths under `data`. Anything
/// else - an index somebody else defined, or one whose definition was changed
/// - is `None`.
pub(crate) fn recognise(name: &str, comment: Option<&str>, cols: &[String]) -> Option<IndexSpec> {
    let text = comment?.strip_prefix(COMMENT_PREFIX)?;
    let spec = IndexSpec {
        paths: text
            .split(';')
            .map(|path| path.split('.').map(str::to_string).collect())
            .collect(),
    };
    validate(&spec).ok()?;
    let wanted: Vec<String> = columns(&spec).split(", ").map(str::to_string).collect();
    (name_of(&spec) == name && wanted == cols).then_some(spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(paths: &[&[&str]]) -> IndexSpec {
        IndexSpec {
            paths: paths
                .iter()
                .map(|p| p.iter().map(|s| s.to_string()).collect())
                .collect(),
        }
    }

    #[test]
    fn accepts_identifiers() {
        let long = "a".repeat(63);
        for ok in [
            spec(&[&["createdAt"]]),
            spec(&[&["name", "lastName"], &["_x9"]]),
            spec(&[&[long.as_str()]]),
            spec(&[&["a"][..]; 8]),
        ] {
            assert_eq!(validate(&ok), Ok(()), "{ok:?}");
        }
    }

    #[test]
    fn refuses_everything_else() {
        let long = "a".repeat(64);
        let mut bad = vec![
            spec(&[]),
            spec(&[&[]]),
            spec(&[&["a"], &[]]),
            spec(&[&["a"][..]; 9]),
            spec(&[&[long.as_str()]]),
        ];
        for segment in [
            "a; REMOVE TABLE crm_meta",
            "a`",
            "a.b",
            "a b",
            "",
            "1a",
            "é",
            "a\n",
            "a-b",
            "a'b",
            "a\u{0}",
            "$x",
            "a,b",
        ] {
            bad.push(spec(&[&["ok"], &["fine", segment]]));
        }
        for s in bad {
            assert!(matches!(validate(&s), Err(StoreError::Invalid(_))), "{s:?}");
        }
    }

    #[test]
    fn columns_comment_and_name() {
        let s = spec(&[&["createdAt"], &["name", "lastName"]]);
        assert_eq!(columns(&s), "data.createdAt, data.name.lastName");
        assert_eq!(comment_of(&s), "crm-store paths: createdAt;name.lastName");
        // The name is stored in databases: it must never change. Order of
        // paths matters.
        assert_eq!(name_of(&s), "ix_2d760fff4d7cacd1566635163a1e32d6");
        let reversed = spec(&[&["name", "lastName"], &["createdAt"]]);
        assert_ne!(name_of(&s), name_of(&reversed));
    }

    #[test]
    fn recognises_only_its_own() {
        let s = spec(&[&["createdAt"], &["name", "lastName"]]);
        let cols = vec![
            "data.createdAt".to_string(),
            "data.name.lastName".to_string(),
        ];
        let name = name_of(&s);
        let comment = comment_of(&s);
        assert_eq!(recognise(&name, Some(&comment), &cols), Some(s));
        assert_eq!(recognise(&name, None, &cols), None);
        assert_eq!(recognise("ix_other", Some(&comment), &cols), None);
        assert_eq!(recognise(&name, Some("hi"), &cols), None);
        assert_eq!(recognise(&name, Some(&comment), &cols[..1]), None);
        let evil = "crm-store paths: a;b`c";
        assert_eq!(recognise(&name, Some(evil), &cols), None);
    }
}
