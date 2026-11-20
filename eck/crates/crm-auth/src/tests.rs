//! The tests of `crm-auth`. Each decision of `docs/wp/WP-065-identity.md` has its tests here (the
//! table is in `docs/notes/identity.md`); every row of the request table names the recorded case of
//! `contract/v2.59.3/sign-in/` it comes from.

use std::cell::{Cell, RefCell};

use crate::error::{
    ApiKeyRefusal, ExchangeError, PasswordError, RandomError, RenewError, RequestRefusal,
    SecretError, SignInError,
};
use crate::*;

// ---- fixtures ------------------------------------------------------------------------------------------------------

/// SplitMix64: deterministic and never all zero over 8 bytes in practice.
struct TestRng(u64);

impl TestRng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl SecureRandom for TestRng {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        for chunk in buf.chunks_mut(8) {
            let bytes = self.next().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        Ok(())
    }
}

/// Hands out the bytes it was given, once.
struct FixedRng(Vec<u8>);

impl SecureRandom for FixedRng {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        if self.0.len() < buf.len() {
            return Err(RandomError);
        }
        let rest = self.0.split_off(buf.len());
        buf.copy_from_slice(&self.0);
        self.0 = rest;
        Ok(())
    }
}

struct FailingRng;

impl SecureRandom for FailingRng {
    fn fill(&mut self, _buf: &mut [u8]) -> Result<(), RandomError> {
        Err(RandomError)
    }
}

struct ZeroRng;

impl SecureRandom for ZeroRng {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        buf.fill(0);
        Ok(())
    }
}

/// Counts the calls that reach the hasher (decision 2's test) and remembers what was verified.
struct CountingHasher {
    inner: Argon2Hasher,
    verifies: Cell<u32>,
    hashes: Cell<u32>,
    verified_hashes: RefCell<Vec<String>>,
}

impl CountingHasher {
    fn cheap() -> Self {
        CountingHasher {
            inner: Argon2Hasher::cheap_for_tests(),
            verifies: Cell::new(0),
            hashes: Cell::new(0),
            verified_hashes: RefCell::new(Vec::new()),
        }
    }
}

impl PasswordHasher for CountingHasher {
    fn hash(
        &self,
        password: &Password,
        salt: &[u8; 16],
    ) -> Result<PasswordHash, crate::error::HashError> {
        self.hashes.set(self.hashes.get() + 1);
        self.inner.hash(password, salt)
    }
    fn verify(&self, password: &Password, hash: &PasswordHash) -> Verification {
        self.verifies.set(self.verifies.get() + 1);
        self.verified_hashes
            .borrow_mut()
            .push(hash.as_phc_str().to_owned());
        self.inner.verify(password, hash)
    }
}

const ORIGIN: &str = "http://localhost:3410";
const PW: &str = "correct horse battery staple";
const NOW: Timestamp = Timestamp(1_800_000_000_000);
const MIN: i64 = 60_000;
const DAY: i64 = 24 * 60 * MIN;

fn id<T: TryFrom<String, Error = crate::error::IdError>>(s: &str) -> T {
    T::try_from(s.to_owned()).expect("a valid test id")
}

fn pw(text: &str) -> Password {
    Password::new(text).expect("a valid test password")
}

fn user_with(hash: Option<PasswordHash>) -> StoredUser {
    StoredUser {
        id: id("user-1"),
        email: "tim@apple.dev".into(),
        password_hash: hash,
        deleted_at: None,
    }
}

fn membership() -> StoredMembership {
    StoredMembership {
        id: id("member-1"),
        user_id: id("user-1"),
        workspace_id: id("ws-1"),
        deleted_at: None,
    }
}

fn cheap_hash(password: &str) -> PasswordHash {
    Argon2Hasher::cheap_for_tests()
        .hash(&pw(password), &[7u8; 16])
        .expect("hash")
}

fn ws() -> WorkspaceId {
    id("ws-1")
}

struct Session {
    stored: StoredSession,
    cookie: String,
    access: String,
    refresh: String,
}

/// Signs in and exchanges, with the cheap hasher; returns the stored session and the shown secrets as text.
fn open_session(rng: &mut TestRng, now: Timestamp) -> Session {
    let hasher = CountingHasher::cheap();
    let user = user_with(Some(cheap_hash(PW)));
    let issued = sign_in(
        &hasher,
        rng,
        Some(&user),
        Some(&membership()),
        &pw(PW),
        ORIGIN,
        now,
        &Policy::OBSERVED,
    )
    .expect("sign in");
    let ex = exchange_login_token(
        rng,
        issued.shown.expose(),
        ORIGIN,
        &ws(),
        Some(&issued.stored),
        Some(&membership()),
        ClientInfo::default(),
        now,
        &Policy::OBSERVED,
    )
    .expect("exchange");
    Session {
        stored: ex.session,
        cookie: ex.issued.session_secret.expose().to_owned(),
        access: ex.issued.access.secret.expose().to_owned(),
        refresh: ex.issued.refresh.secret.expose().to_owned(),
    }
}

// ---- decision 3: secrets -------------------------------------------------------------------------------------------

#[test]
fn a_secret_is_32_random_bytes_behind_a_kind_prefix_in_url_safe_base64_without_padding() {
    let mut rng = TestRng(1);
    for (kind, prefix) in [
        (SecretKind::Session, "sess_"),
        (SecretKind::LoginToken, "lgn_"),
        (SecretKind::AccessToken, "acc_"),
        (SecretKind::RefreshToken, "ref_"),
        (SecretKind::ApiKey, "key_"),
    ] {
        let (shown, _) = issue_secret(kind, &mut rng).unwrap();
        let text = shown.expose();
        assert_eq!(shown.kind(), kind);
        assert!(text.starts_with(prefix));
        let body = &text[prefix.len()..];
        assert_eq!(body.len(), 43, "32 bytes without padding");
        assert!(body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        assert!(!text.contains('='));
    }
}

#[test]
fn secret_hash_known_answers() {
    // bytes 0..31 as the generator; the expected text and SHA-256 were computed with Python's base64 and hashlib.
    let cases = [
        (
            SecretKind::Session,
            "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
            "ad9f662bda951503444982cb8383ba7c971fd3e791c21014630011a8d7d9a7ce",
        ),
        (
            SecretKind::LoginToken,
            "lgn_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
            "a3d3349951cb1bf2dc3bcc59da90d46a0bffd9374065cbda3e56ba86c6749313",
        ),
        (
            SecretKind::AccessToken,
            "acc_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
            "41f624d3f9f50d24c47fc4164dbc550cd23f8f3a5d93d948a0e127bbcd9b4c25",
        ),
        (
            SecretKind::RefreshToken,
            "ref_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
            "0464fd633ac31a06c48a4d77c604b960f2d4b9c138d5ea497dcd6b60d7826250",
        ),
        (
            SecretKind::ApiKey,
            "key_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
            "17750e05c7919d8ecedcf9565eb345a5d910bec4f4dd0a415bc43180633a528b",
        ),
    ];
    for (kind, text, hex) in cases {
        let mut rng = FixedRng((0u8..32).collect());
        let (shown, hash) = issue_secret(kind, &mut rng).unwrap();
        assert_eq!(shown.expose(), text);
        assert_eq!(hash.to_hex(), hex);
        assert_eq!(SecretHash::from_presented(kind, text).unwrap(), hash);
    }
}

#[test]
fn a_secret_of_one_kind_presented_as_another_is_refused() {
    let mut rng = TestRng(2);
    let kinds = [
        SecretKind::Session,
        SecretKind::LoginToken,
        SecretKind::AccessToken,
        SecretKind::RefreshToken,
        SecretKind::ApiKey,
    ];
    for issued in kinds {
        let (shown, hash) = issue_secret(issued, &mut rng).unwrap();
        for presented_as in kinds {
            let r = SecretHash::from_presented(presented_as, shown.expose());
            if presented_as == issued {
                assert_eq!(r.unwrap(), hash);
            } else {
                assert_eq!(
                    r.unwrap_err(),
                    SecretError::WrongKind,
                    "{issued:?} as {presented_as:?}"
                );
            }
        }
    }
}

#[test]
fn a_presented_secret_that_is_malformed_is_refused_without_a_lookup_key() {
    let ok = "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    assert!(SecretHash::from_presented(SecretKind::Session, ok).is_ok());
    for bad in [
        "",
        "sess_",
        "sess_short",
        "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
        "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=",
        "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8A",
        "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdH+8",
        "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdH 8",
        "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh\u{e9}",
        "eyJhbGciOiJub25lIn0.eyJzdWIiOiJ4In0.",
    ] {
        assert!(
            SecretHash::from_presented(SecretKind::Session, bad).is_err(),
            "{bad:?}"
        );
    }
    let long = format!("sess_{}", "A".repeat(10_000));
    assert_eq!(
        SecretHash::from_presented(SecretKind::Session, &long).unwrap_err(),
        SecretError::Malformed
    );
}

#[test]
fn hashes_compare_in_constant_time_and_serialise_as_hex() {
    let mut rng = TestRng(3);
    let (_, a) = issue_secret(SecretKind::Session, &mut rng).unwrap();
    let (_, b) = issue_secret(SecretKind::Session, &mut rng).unwrap();
    assert!(a.matches(&a.clone()));
    assert!(!a.matches(&b));
    assert_eq!(a, a.clone());
    assert_ne!(a, b);
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(json, format!("\"{}\"", a.to_hex()));
    let back: SecretHash = serde_json::from_str(&json).unwrap();
    assert_eq!(back, a);
    for bad in [
        "\"zz\"",
        "\"\"",
        &format!("\"{}\"", "G".repeat(64)),
        &format!("\"{}\"", "a".repeat(63)),
    ] {
        assert!(serde_json::from_str::<SecretHash>(bad).is_err());
    }
    assert_eq!(format!("{a:?}"), "SecretHash(..)");
}

#[test]
fn a_broken_generator_issues_nothing() {
    assert!(issue_secret(SecretKind::Session, &mut ZeroRng).is_err());
    assert!(issue_secret(SecretKind::Session, &mut FailingRng).is_err());
    assert!(SessionId::generate(&mut ZeroRng).is_err());
}

#[test]
fn two_secrets_are_never_equal() {
    let mut rng = TestRng(4);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        let (shown, hash) = issue_secret(SecretKind::Session, &mut rng).unwrap();
        assert!(seen.insert((shown.expose().to_owned(), hash.to_hex())));
    }
}

// ---- decision 1: passwords -----------------------------------------------------------------------------------------

/// Vectors produced by Node's `crypto.argon2Sync` (OpenSSL), not by the crate under test.
const ARGON2_KAT_STAPLE: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAECAwQFBgcICQoLDA0ODw$gYJZtjEAJqjg26xdLmknq8/bB7MiWPrE9hsYuA+SkIU";
const ARGON2_KAT_NFC: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAECAwQFBgcICQoLDA0ODw$eCrffB233dgiuXE1iutaiZP35cfD78wj+xWofmbux/s";
const ARGON2_KAT_NFD: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAECAwQFBgcICQoLDA0ODw$bsEJfH3C7JH9WMQJUbnHMf7G/gi8naut/XgyNevKGqA";
const ARGON2_KAT_CHEAP: &str =
    "$argon2id$v=19$m=8,t=1,p=1$AAECAwQFBgcICQoLDA0ODw$0X6mNBypPaYHnqL2TcSqMd0ar5yqZ/tCrEr9BxRwbyY";
const ARGON2_KAT_OTHER: &str = "$argon2id$v=19$m=65536,t=3,p=1$AAECAwQFBgcICQoLDA0ODw$DRo8ZSPI8G5OCvnFFapbVEjP69aDjy1Sw9i2743cPC4";
/// Vectors produced by upstream's own library (`bcrypt` 5.0.0 of the upstream checkout).
const BCRYPT_STAPLE_COST4: &str = "$2b$04$Ei9ZMfavYCO0DPh1Nc1Tpu5tb2S8V7m75pHtlkx1V8xmLiCeMAGUS";
const BCRYPT_UMLAUT_COST4: &str = "$2b$04$dMKNrkXufsmSuxxH6XgZTe28doCabW7Av2t6eDi0S4HioaxR7bVuW";
const BCRYPT_STAPLE_COST10: &str = "$2b$10$ao214JQZMpOshyuPTm0lvO8NcQLGAmo4NCa3UaYaE6W5HMmK81Biu";

fn phc(text: &str) -> PasswordHash {
    PasswordHash::new(text).expect("a stored hash")
}

#[test]
fn argon2id_round_trip_with_the_production_parameters() {
    let hasher = Argon2Hasher::new();
    let hash = hasher.hash(&pw(PW), &[9u8; 16]).unwrap();
    let text = hash.as_phc_str();
    assert!(
        text.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"),
        "{text}"
    );
    assert_eq!(
        text.split('$').nth(4).unwrap().len(),
        22,
        "a 16-byte salt in unpadded base64"
    );
    assert_eq!(
        hasher.verify(&pw(PW), &hash),
        Verification::Verified {
            rehash_wanted: false
        }
    );
    assert_eq!(hasher.verify(&pw("another"), &hash), Verification::Rejected);
    // another salt, another hash of the same password
    let other = hasher.hash(&pw(PW), &[10u8; 16]).unwrap();
    assert_ne!(other, hash);
    assert_eq!(
        hasher.verify(&pw(PW), &other),
        Verification::Verified {
            rehash_wanted: false
        }
    );
}

#[test]
fn argon2id_known_answer_vectors() {
    let hasher = Argon2Hasher::new();
    // the crate produces exactly the text another implementation produced
    for (password, vector) in [
        (PW, ARGON2_KAT_STAPLE),
        ("p\u{e4}ssw\u{f6}rd", ARGON2_KAT_NFC),
        ("pa\u{308}sswo\u{308}rd", ARGON2_KAT_NFD),
    ] {
        let salt: [u8; 16] = std::array::from_fn(|i| u8::try_from(i).unwrap());
        assert_eq!(
            hasher.hash(&pw(password), &salt).unwrap().as_phc_str(),
            vector
        );
        assert_eq!(
            hasher.verify(&pw(password), &phc(vector)),
            Verification::Verified {
                rehash_wanted: false
            }
        );
    }
    // no normalisation: the composed and the decomposed spelling are two different passwords
    assert_eq!(
        hasher.verify(&pw("pa\u{308}sswo\u{308}rd"), &phc(ARGON2_KAT_NFC)),
        Verification::Rejected
    );
    assert_eq!(
        hasher.verify(&pw("p\u{e4}ssw\u{f6}rd"), &phc(ARGON2_KAT_NFD)),
        Verification::Rejected
    );
    // other parameters of the same variant verify and ask for a rehash
    assert_eq!(
        hasher.verify(&pw(PW), &phc(ARGON2_KAT_CHEAP)),
        Verification::Verified {
            rehash_wanted: true
        }
    );
    assert_eq!(
        hasher.verify(&pw(PW), &phc(ARGON2_KAT_OTHER)),
        Verification::Verified {
            rehash_wanted: true
        }
    );
    assert_eq!(
        hasher.verify(&pw("nope"), &phc(ARGON2_KAT_OTHER)),
        Verification::Rejected
    );
}

#[test]
fn a_bcrypt_hash_verifies_and_asks_for_a_rehash() {
    let hasher = Argon2Hasher::cheap_for_tests();
    assert_eq!(
        hasher.verify(&pw(PW), &phc(BCRYPT_STAPLE_COST4)),
        Verification::Verified {
            rehash_wanted: true
        }
    );
    assert_eq!(
        hasher.verify(&pw("p\u{e4}ssw\u{f6}rd"), &phc(BCRYPT_UMLAUT_COST4)),
        Verification::Verified {
            rehash_wanted: true
        }
    );
    assert_eq!(
        hasher.verify(&pw(PW), &phc(BCRYPT_STAPLE_COST10)),
        Verification::Verified {
            rehash_wanted: true
        }
    );
    assert_eq!(
        hasher.verify(&pw("wrong"), &phc(BCRYPT_STAPLE_COST4)),
        Verification::Rejected
    );
    // $2a$ and $2y$ spell the same algorithm for these passwords
    for prefix in ["$2a$", "$2y$"] {
        let spelled = BCRYPT_STAPLE_COST4.replacen("$2b$", prefix, 1);
        assert_eq!(
            hasher.verify(&pw(PW), &phc(&spelled)),
            Verification::Verified {
                rehash_wanted: true
            },
            "{prefix}"
        );
    }
    // $2x$ is not accepted
    let x = BCRYPT_STAPLE_COST4.replacen("$2b$", "$2x$", 1);
    assert_eq!(hasher.verify(&pw(PW), &phc(&x)), Verification::Rejected);
}

#[test]
fn a_hostile_or_broken_stored_hash_is_a_mismatch_and_costs_nothing() {
    let hasher = Argon2Hasher::new();
    let salt = "AAECAwQFBgcICQoLDA0ODw";
    let tag = "gYJZtjEAJqjg26xdLmknq8/bB7MiWPrE9hsYuA+SkIU";
    for bad in [
        format!("$argon2id$v=19$m=4194304,t=2,p=1${salt}${tag}"),
        format!("$argon2id$v=19$m=19456,t=1000,p=1${salt}${tag}"),
        format!("$argon2id$v=19$m=19456,t=2,p=200${salt}${tag}"),
        format!("$argon2i$v=19$m=19456,t=2,p=1${salt}${tag}"),
        format!("$argon2d$v=19$m=19456,t=2,p=1${salt}${tag}"),
        "$argon2id$".to_owned(),
        "$argon2id$v=19$m=19456,t=2,p=1$$".to_owned(),
        "$2b$31$Ei9ZMfavYCO0DPh1Nc1Tpu5tb2S8V7m75pHtlkx1V8xmLiCeMAGUS".to_owned(),
        "$2b$03$Ei9ZMfavYCO0DPh1Nc1Tpu5tb2S8V7m75pHtlkx1V8xmLiCeMAGUS".to_owned(),
        "$2b$04$short".to_owned(),
        "$2b$ab$Ei9ZMfavYCO0DPh1Nc1Tpu5tb2S8V7m75pHtlkx1V8xmLiCeMAGUS".to_owned(),
        "plain-text-password".to_owned(),
        "$1$md5$crypt".to_owned(),
    ] {
        assert_eq!(
            hasher.verify(&pw(PW), &phc(&bad)),
            Verification::Rejected,
            "{bad}"
        );
    }
    assert!(PasswordHash::new("").is_err());
    assert!(PasswordHash::new("a".repeat(513)).is_err());
    assert!(PasswordHash::new("$argon2id$\n").is_err());
}

#[test]
fn a_password_is_one_to_1024_utf8_bytes_unnormalised() {
    assert_eq!(Password::new("").err(), Some(PasswordError::Empty));
    assert!(Password::new("x").is_ok());
    assert!(Password::new(&"x".repeat(1024)).is_ok());
    assert_eq!(
        Password::new(&"x".repeat(1025)).err(),
        Some(PasswordError::TooLong)
    );
    // counted in bytes, not characters: 512 two-byte characters fit, 513 do not
    assert!(Password::new(&"\u{e4}".repeat(512)).is_ok());
    assert_eq!(
        Password::new(&"\u{e4}".repeat(513)).err(),
        Some(PasswordError::TooLong)
    );
    // the composed and decomposed spellings are different byte strings
    assert_ne!(pw("p\u{e4}").as_bytes(), pw("pa\u{308}").as_bytes());
}

#[test]
fn no_hash_and_no_password_in_a_debug_output_or_an_error() {
    let hash = phc(ARGON2_KAT_STAPLE);
    let user = user_with(Some(hash.clone()));
    let debug = format!("{user:?} {hash:?}");
    assert!(!debug.contains("gYJZ"), "{debug}");
    assert!(!debug.contains("argon2id"), "{debug}");
    assert!(debug.contains("redacted"));
    for e in [
        SignInError::UserNotFound,
        SignInError::WrongPassword,
        SignInError::NoMembership,
        SignInError::InvalidOrigin,
    ] {
        let text = format!("{e} {e:?}");
        assert!(!text.contains(PW) && !text.contains("argon2"), "{text}");
    }
}

#[test]
fn set_password_hashes_with_a_fresh_salt() {
    let hasher = CountingHasher::cheap();
    let mut rng = TestRng(5);
    let user = user_with(None);
    let a = set_password(&hasher, &mut rng, &user, &pw("one"), NOW).unwrap();
    let b = set_password(&hasher, &mut rng, &user, &pw("one"), NOW).unwrap();
    assert_ne!(a.new_hash, b.new_hash, "a salt per password");
    assert_eq!(a.user_id, user.id);
    assert_eq!(a.changed_at, NOW);
    assert_eq!(
        hasher.inner.verify(&pw("one"), &a.new_hash),
        Verification::Verified {
            rehash_wanted: false
        }
    );
    assert_eq!(
        hasher.inner.verify(&pw("two"), &a.new_hash),
        Verification::Rejected
    );
    assert!(set_password(&hasher, &mut FailingRng, &user, &pw("one"), NOW).is_err());
}

// ---- decision 2: sign-in costs the same for every user ---------------------------------------------------------------

fn try_sign_in(
    hasher: &CountingHasher,
    user: Option<&StoredUser>,
    member: Option<&StoredMembership>,
    password: &str,
) -> Result<IssuedLoginToken, SignInError> {
    sign_in(
        hasher,
        &mut TestRng(6),
        user,
        member,
        &pw(password),
        ORIGIN,
        NOW,
        &Policy::OBSERVED,
    )
}

#[test]
fn the_sign_in_failures_each_run_one_verification() {
    let known = user_with(Some(cheap_hash(PW)));
    let no_password = user_with(None);
    let mut deleted = user_with(Some(cheap_hash(PW)));
    deleted.deleted_at = Some(NOW);
    let bad_hash = user_with(Some(phc("not-a-hash")));
    let m = membership();

    struct Case<'a> {
        name: &'a str,
        user: Option<&'a StoredUser>,
        password: &'a str,
        expect: Result<(), SignInError>,
    }
    let cases = [
        Case {
            name: "unknown user",
            user: None,
            password: PW,
            expect: Err(SignInError::UserNotFound),
        },
        Case {
            name: "deleted user",
            user: Some(&deleted),
            password: PW,
            expect: Err(SignInError::UserNotFound),
        },
        Case {
            name: "no password set",
            user: Some(&no_password),
            password: PW,
            expect: Err(SignInError::WrongPassword),
        },
        Case {
            name: "unusable hash",
            user: Some(&bad_hash),
            password: PW,
            expect: Err(SignInError::WrongPassword),
        },
        Case {
            name: "wrong password",
            user: Some(&known),
            password: "wrong",
            expect: Err(SignInError::WrongPassword),
        },
        Case {
            name: "right password",
            user: Some(&known),
            password: PW,
            expect: Ok(()),
        },
    ];
    for c in cases {
        let hasher = CountingHasher::cheap();
        let r = try_sign_in(&hasher, c.user, Some(&m), c.password);
        assert_eq!(r.map(|_| ()), c.expect, "{}", c.name);
        assert_eq!(
            hasher.verifies.get(),
            1,
            "{}: exactly one verification",
            c.name
        );
    }
    // unknown user and no-password user are told apart, as the reference does (cases 25 and 26), and nothing else is
    assert_ne!(SignInError::UserNotFound, SignInError::WrongPassword);
}

#[test]
fn without_a_user_the_verification_is_against_the_fixed_dummy_hash() {
    let hasher = CountingHasher::cheap();
    let _ = try_sign_in(&hasher, None, None, PW);
    assert_eq!(
        hasher.verified_hashes.borrow().as_slice(),
        [DUMMY_ARGON2_HASH.to_owned()]
    );
    let hasher = CountingHasher::cheap();
    let _ = try_sign_in(&hasher, Some(&user_with(None)), Some(&membership()), PW);
    assert_eq!(
        hasher.verified_hashes.borrow().as_slice(),
        [DUMMY_ARGON2_HASH.to_owned()]
    );
}

#[test]
fn the_dummy_hash_costs_what_a_real_hash_costs_and_matches_nothing() {
    let parsed =
        argon2::password_hash::PasswordHash::new(DUMMY_ARGON2_HASH).expect("the dummy parses");
    assert_eq!(parsed.algorithm.as_str(), "argon2id");
    let params = argon2::Params::try_from(&parsed).unwrap();
    assert_eq!(
        (params.m_cost(), params.t_cost(), params.p_cost()),
        (19 * 1024, 2, 1),
        "the production parameters"
    );
    assert_eq!(
        parsed.salt.map(|s| s.as_str().len()),
        Some(22),
        "a 16-byte salt"
    );
    // it is a hash like a real one, and the real hasher finds no password for it
    let hasher = Argon2Hasher::new();
    for guess in [PW, "password", "dummy", "", "tim@apple.dev"]
        .into_iter()
        .filter(|g| !g.is_empty())
    {
        assert_eq!(
            hasher.verify(&pw(guess), &phc(DUMMY_ARGON2_HASH)),
            Verification::Rejected
        );
    }
    // a hash made now under the production parameters has the same parameter text
    let real = hasher.hash(&pw(PW), &[3u8; 16]).unwrap();
    let head = |s: &str| s.splitn(5, '$').take(4).collect::<Vec<_>>().join("$");
    assert_eq!(head(real.as_phc_str()), head(DUMMY_ARGON2_HASH));
}

#[test]
fn sign_in_checks_membership_after_the_password_and_the_origin_before_it() {
    let known = user_with(Some(cheap_hash(PW)));
    let hasher = CountingHasher::cheap();
    assert_eq!(
        try_sign_in(&hasher, Some(&known), None, PW).err(),
        Some(SignInError::NoMembership)
    );
    assert_eq!(hasher.verifies.get(), 1);
    let mut other = membership();
    other.user_id = id("user-2");
    assert_eq!(
        try_sign_in(&hasher, Some(&known), Some(&other), PW).err(),
        Some(SignInError::NoMembership)
    );
    let mut removed = membership();
    removed.deleted_at = Some(NOW);
    assert_eq!(
        try_sign_in(&hasher, Some(&known), Some(&removed), PW).err(),
        Some(SignInError::NoMembership)
    );
    // a wrong password never reveals the membership state
    assert_eq!(
        try_sign_in(&hasher, Some(&known), None, "wrong").err(),
        Some(SignInError::WrongPassword)
    );

    for bad_origin in ["", "a\nb", &"x".repeat(257)] {
        let hasher = CountingHasher::cheap();
        let r = sign_in(
            &hasher,
            &mut TestRng(6),
            Some(&known),
            Some(&membership()),
            &pw(PW),
            bad_origin,
            NOW,
            &Policy::OBSERVED,
        );
        assert_eq!(r.err(), Some(SignInError::InvalidOrigin));
        assert_eq!(hasher.verifies.get(), 0, "refused before any hashing");
    }
}

#[test]
fn a_legacy_hash_verifies_and_the_sign_in_hands_back_an_argon2id_hash() {
    let hasher = CountingHasher::cheap();
    let user = user_with(Some(phc(BCRYPT_STAPLE_COST4)));
    let issued =
        try_sign_in(&hasher, Some(&user), Some(&membership()), PW).expect("bcrypt verifies");
    let rehash = issued.rehash.expect("rehash wanted");
    assert_eq!(rehash.user_id, user.id);
    assert!(rehash.new_hash.as_phc_str().starts_with("$argon2id$"));
    assert_eq!(
        hasher.inner.verify(&pw(PW), &rehash.new_hash),
        Verification::Verified {
            rehash_wanted: false
        }
    );
    assert_eq!(hasher.verifies.get(), 1);
    // a current hash asks for nothing
    let hasher = CountingHasher::cheap();
    let current = user_with(Some(cheap_hash(PW)));
    assert!(
        try_sign_in(&hasher, Some(&current), Some(&membership()), PW)
            .unwrap()
            .rehash
            .is_none()
    );
}

// ---- decision 4: the login token -----------------------------------------------------------------------------------------

fn fresh_login_token(rng: &mut TestRng) -> IssuedLoginToken {
    let hasher = CountingHasher::cheap();
    let user = user_with(Some(cheap_hash(PW)));
    sign_in(
        &hasher,
        rng,
        Some(&user),
        Some(&membership()),
        &pw(PW),
        ORIGIN,
        NOW,
        &Policy::OBSERVED,
    )
    .unwrap()
}

fn exchange(
    rng: &mut TestRng,
    presented: &str,
    origin: &str,
    workspace: &WorkspaceId,
    stored: Option<&StoredLoginToken>,
    now: Timestamp,
) -> Result<Exchange, ExchangeError> {
    exchange_login_token(
        rng,
        presented,
        origin,
        workspace,
        stored,
        Some(&membership()),
        ClientInfo::default(),
        now,
        &Policy::OBSERVED,
    )
}

#[test]
fn a_login_token_is_bound_and_lives_as_long_as_the_reference_says() {
    let mut rng = TestRng(7);
    let t = fresh_login_token(&mut rng);
    assert_eq!(t.stored.user_id, id("user-1"));
    assert_eq!(t.stored.workspace_id, ws());
    assert_eq!(t.stored.origin, ORIGIN);
    assert_eq!(t.stored.issued_at, NOW);
    assert_eq!(
        t.stored.expires_at,
        NOW.plus_ms(15 * MIN),
        "900 s (cases 04 and 73)"
    );
    assert!(t.stored.consumed_at.is_none());
    assert!(t.shown.expose().starts_with("lgn_"));
}

#[test]
fn a_login_token_is_consumed_once_and_the_second_exchange_is_refused() {
    let mut rng = TestRng(8);
    let t = fresh_login_token(&mut rng);
    let mut stored = t.stored.clone();
    let ex = exchange(
        &mut rng,
        t.shown.expose(),
        ORIGIN,
        &ws(),
        Some(&stored),
        NOW.plus_ms(1000),
    )
    .expect("first exchange");
    // the exchange returns the consumption and the session together, for one transaction
    assert_eq!(ex.consumption.token_hash, stored.token_hash);
    assert_eq!(ex.consumption.consumed_at, NOW.plus_ms(1000));
    assert!(ex.consumption.apply_to(&mut stored));
    assert!(
        !ex.consumption.apply_to(&mut stored),
        "a compare-and-set: the second application changes nothing"
    );
    let again = exchange(
        &mut rng,
        t.shown.expose(),
        ORIGIN,
        &ws(),
        Some(&stored),
        NOW.plus_ms(2000),
    );
    assert_eq!(again.err(), Some(ExchangeError::AlreadyUsed), "case 24");
    // a consumption for another token does not apply
    let other = fresh_login_token(&mut TestRng(80));
    let mut other_stored = other.stored;
    assert!(!ex.consumption.apply_to(&mut other_stored));
    assert!(other_stored.consumed_at.is_none());
}

#[test]
fn a_login_token_for_another_workspace_or_origin_is_refused() {
    let mut rng = TestRng(9);
    let t = fresh_login_token(&mut rng);
    let s = &t.stored;
    let shown = t.shown.expose();
    let now = NOW.plus_ms(1000);
    assert_eq!(
        exchange(&mut rng, shown, ORIGIN, &id("ws-2"), Some(s), now).err(),
        Some(ExchangeError::WorkspaceMismatch)
    );
    assert_eq!(
        exchange(
            &mut rng,
            shown,
            "http://other.localhost:3410",
            &ws(),
            Some(s),
            now
        )
        .err(),
        Some(ExchangeError::OriginMismatch)
    );
    assert_eq!(
        exchange(
            &mut rng,
            shown,
            "https://localhost:3410",
            &ws(),
            Some(s),
            now
        )
        .err(),
        Some(ExchangeError::OriginMismatch)
    );
    assert_eq!(
        exchange(
            &mut rng,
            shown,
            "http://localhost:3411",
            &ws(),
            Some(s),
            now
        )
        .err(),
        Some(ExchangeError::OriginMismatch)
    );
    // the membership found must be the token's own
    let mut other = membership();
    other.workspace_id = id("ws-2");
    let r = exchange_login_token(
        &mut rng,
        shown,
        ORIGIN,
        &ws(),
        Some(s),
        Some(&other),
        ClientInfo::default(),
        now,
        &Policy::OBSERVED,
    );
    assert_eq!(r.err(), Some(ExchangeError::NoMembership));
    let r = exchange_login_token(
        &mut rng,
        shown,
        ORIGIN,
        &ws(),
        Some(s),
        None,
        ClientInfo::default(),
        now,
        &Policy::OBSERVED,
    );
    assert_eq!(r.err(), Some(ExchangeError::NoMembership));
    let mut removed = membership();
    removed.deleted_at = Some(NOW);
    let r = exchange_login_token(
        &mut rng,
        shown,
        ORIGIN,
        &ws(),
        Some(s),
        Some(&removed),
        ClientInfo::default(),
        now,
        &Policy::OBSERVED,
    );
    assert_eq!(r.err(), Some(ExchangeError::NoMembership));
    // and the same origin spelled another way is the same origin
    for same in [
        "HTTP://LOCALHOST:3410",
        "http://localhost:3410/",
        "http://Localhost:3410",
    ] {
        assert!(
            exchange(&mut rng, shown, same, &ws(), Some(s), now).is_ok(),
            "{same}"
        );
    }
    // a token for the default port matches the origin without it
    let mut bound = s.clone();
    bound.origin = "http://example.test:80".into();
    assert!(exchange(
        &mut rng,
        shown,
        "http://example.test",
        &ws(),
        Some(&bound),
        now
    )
    .is_ok());
}

#[test]
fn an_expired_unknown_or_foreign_login_token_is_refused() {
    let mut rng = TestRng(10);
    let t = fresh_login_token(&mut rng);
    let s = &t.stored;
    let shown = t.shown.expose();
    let last_moment = s.expires_at.plus_ms(-1);
    assert!(exchange(&mut rng, shown, ORIGIN, &ws(), Some(s), last_moment).is_ok());
    assert_eq!(
        exchange(&mut rng, shown, ORIGIN, &ws(), Some(s), s.expires_at).err(),
        Some(ExchangeError::Expired),
        "case 77"
    );
    assert_eq!(
        exchange(&mut rng, shown, ORIGIN, &ws(), None, NOW).err(),
        Some(ExchangeError::Unknown)
    );
    let other = fresh_login_token(&mut TestRng(11));
    assert_eq!(
        exchange(&mut rng, shown, ORIGIN, &ws(), Some(&other.stored), NOW).err(),
        Some(ExchangeError::Unknown),
        "a store that hands back another token's row"
    );
    for not_a_login_token in ["", "garbage", "not-a-login-token-wp065a", "lgn_short"] {
        assert_eq!(
            exchange(&mut rng, not_a_login_token, ORIGIN, &ws(), Some(s), NOW).err(),
            Some(ExchangeError::Unknown),
            "case 82"
        );
    }
    // other kinds of secret are no login token (case 83 offers an access token)
    let session = open_session(&mut TestRng(12), NOW);
    for wrong in [&session.cookie, &session.access, &session.refresh] {
        assert_eq!(
            exchange(&mut rng, wrong, ORIGIN, &ws(), Some(s), NOW).err(),
            Some(ExchangeError::Unknown)
        );
    }
    assert_eq!(
        exchange(&mut rng, shown, "", &ws(), Some(s), NOW).err(),
        Some(ExchangeError::InvalidOrigin)
    );
}

#[test]
fn the_exchange_makes_the_session_with_the_observed_lifetimes() {
    let mut rng = TestRng(13);
    let t = fresh_login_token(&mut rng);
    let client = ClientInfo {
        user_agent: Some("ua".into()),
        ip_address: Some("203.0.113.9".into()),
        country: None,
        region: None,
        city: Some("x".repeat(600)),
    };
    let now = NOW.plus_ms(5000);
    let ex = exchange_login_token(
        &mut rng,
        t.shown.expose(),
        ORIGIN,
        &ws(),
        Some(&t.stored),
        Some(&membership()),
        client,
        now,
        &Policy::OBSERVED,
    )
    .unwrap();
    let s = &ex.session;
    assert_eq!(s.user_id, id("user-1"));
    assert_eq!(s.workspace_id, ws());
    assert_eq!(s.membership_id, id("member-1"));
    assert_eq!(s.auth_provider, "password");
    assert!(!s.is_impersonating);
    assert_eq!(s.created_at, now);
    assert_eq!(s.last_active_at, now);
    assert_eq!(
        s.expires_at,
        now.plus_ms(180 * DAY),
        "180 days, cases 05 and 07"
    );
    assert_eq!(
        s.access_expires_at,
        now.plus_ms(30 * MIN),
        "1800 s, case 05"
    );
    assert_eq!(
        s.refresh_expires_at,
        now.plus_ms(60 * DAY),
        "5,184,000 s, case 05"
    );
    assert!(s.revoked_at.is_none());
    assert_eq!(s.client.user_agent.as_deref(), Some("ua"));
    assert_eq!(s.client.city.as_ref().map(String::len), Some(512));
    assert_eq!(ex.issued.access.expires_at, s.access_expires_at);
    assert_eq!(ex.issued.refresh.expires_at, s.refresh_expires_at);
    // the three secrets of the session are three different secrets, hashes of what was shown
    let (c, a, r) = (
        ex.issued.session_secret.expose(),
        ex.issued.access.secret.expose(),
        ex.issued.refresh.secret.expose(),
    );
    assert_eq!(
        SecretHash::from_presented(SecretKind::Session, c).unwrap(),
        s.token_hash
    );
    assert_eq!(
        SecretHash::from_presented(SecretKind::AccessToken, a).unwrap(),
        s.access_hash
    );
    assert_eq!(
        SecretHash::from_presented(SecretKind::RefreshToken, r).unwrap(),
        s.refresh_hash
    );
    assert!(c != a && a != r && c != r);
    // a session id is a v4 UUID like the reference's
    let sid = s.id.as_str();
    assert_eq!(sid.len(), 36);
    assert_eq!(sid.as_bytes()[14], b'4');
    assert!(matches!(sid.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
}

#[test]
fn a_short_session_caps_the_tokens_inside_it() {
    let policy = Policy {
        session_absolute_ttl_ms: 10 * MIN,
        ..Policy::OBSERVED
    };
    let mut rng = TestRng(14);
    let t = fresh_login_token(&mut rng);
    let ex = exchange_login_token(
        &mut rng,
        t.shown.expose(),
        ORIGIN,
        &ws(),
        Some(&t.stored),
        Some(&membership()),
        ClientInfo::default(),
        NOW,
        &policy,
    )
    .unwrap();
    assert_eq!(ex.session.access_expires_at, NOW.plus_ms(10 * MIN));
    assert_eq!(ex.session.refresh_expires_at, NOW.plus_ms(10 * MIN));
}

// ---- decisions 5 and 7: the request check, one row per recorded case of stage 1a ------------------------------------------

const OWN: &str = "http://localhost:3410";

fn lookup_by(session: &StoredSession) -> impl FnOnce(&Presented) -> Option<StoredSession> + '_ {
    move |p: &Presented| {
        let found = match p.kind {
            SecretKind::AccessToken => session.access_hash.matches(&p.hash),
            _ => session.token_hash.matches(&p.hash),
        };
        found.then(|| session.clone())
    }
}

fn parts<'a>(
    method: &'a str,
    origin: Option<&'a str>,
    marker: Option<&'a str>,
    cookie: Option<&'a str>,
    bearer: Option<&'a str>,
) -> RequestParts<'a> {
    RequestParts {
        method,
        origin_header: origin,
        request_origin: OWN,
        marker_header: marker,
        sec_fetch_mode: None,
        cookie_value: cookie,
        bearer_value: bearer,
    }
}

#[test]
fn the_request_check_table() {
    let s = open_session(&mut TestRng(20), NOW);
    let now = NOW.plus_ms(60_000);
    let unknown_session = "sess_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    let jwt_like = "eyJhbGciOiJFUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ4In0.c2lnbmF0dXJl";
    let alg_none = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJ4In0.";
    let (cookie, access) = (s.cookie.as_str(), s.access.as_str());

    struct Row<'a> {
        case: &'a str,
        parts: RequestParts<'a>,
        expect: Result<CredentialVia, RequestRefusal>,
    }
    let mut navigate = parts("POST", None, None, Some(cookie), None);
    navigate.sec_fetch_mode = Some("navigate");
    let mut navigate_upper = parts("POST", Some(OWN), None, Some(cookie), None);
    navigate_upper.sec_fetch_mode = Some("Navigate");
    let mut cors = parts("POST", None, None, Some(cookie), None);
    cors.sec_fetch_mode = Some("cors");
    let rows = [
        Row {
            case: "06 cookie, marker, own origin",
            parts: parts("POST", Some(OWN), Some("1"), Some(cookie), None),
            expect: Ok(CredentialVia::Cookie),
        },
        Row {
            case: "08 bearer only",
            parts: parts("POST", Some(OWN), None, None, Some(access)),
            expect: Ok(CredentialVia::Bearer),
        },
        Row {
            case: "09 bearer and cookie: the cookie is not read",
            parts: parts(
                "POST",
                Some(OWN),
                Some("1"),
                Some("sess_garbage"),
                Some(access),
            ),
            expect: Ok(CredentialVia::Bearer),
        },
        Row {
            case: "10 cookie without marker",
            parts: parts("POST", Some(OWN), None, Some(cookie), None),
            expect: Err(RequestRefusal::NoCredential),
        },
        Row {
            case: "11 cookie without marker, Sec-Fetch-Mode navigate",
            parts: navigate,
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "11 same, with the right origin",
            parts: navigate_upper,
            expect: Ok(CredentialVia::Cookie),
        },
        Row {
            case: "11 Sec-Fetch-Mode cors is no opt-in",
            parts: cors,
            expect: Err(RequestRefusal::NoCredential),
        },
        Row {
            case: "12 POST, foreign origin",
            parts: parts(
                "POST",
                Some("http://evil.example"),
                Some("1"),
                Some(cookie),
                None,
            ),
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "13 POST, no origin",
            parts: parts("POST", None, Some("1"), Some(cookie), None),
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "13 POST, empty origin",
            parts: parts("POST", Some(""), Some("1"), Some(cookie), None),
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "14 POST, own origin in capitals",
            parts: parts(
                "POST",
                Some("HTTP://LOCALHOST:3410"),
                Some("1"),
                Some(cookie),
                None,
            ),
            expect: Ok(CredentialVia::Cookie),
        },
        Row {
            case: "15 POST, Origin null",
            parts: parts("POST", Some("null"), Some("1"), Some(cookie), None),
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "15 POST, origin with a path",
            parts: parts(
                "POST",
                Some("http://localhost:3410/x"),
                Some("1"),
                Some(cookie),
                None,
            ),
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "15 POST, origin with credentials",
            parts: parts(
                "POST",
                Some("http://evil@localhost:3410"),
                Some("1"),
                Some(cookie),
                None,
            ),
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "16 POST, foreign origin, bearer",
            parts: parts(
                "POST",
                Some("http://evil.example"),
                None,
                None,
                Some(access),
            ),
            expect: Ok(CredentialVia::Bearer),
        },
        Row {
            case: "17 GET, foreign origin",
            parts: parts(
                "GET",
                Some("http://evil.example"),
                Some("1"),
                Some(cookie),
                None,
            ),
            expect: Ok(CredentialVia::Cookie),
        },
        Row {
            case: "17 GET, no origin",
            parts: parts("get", None, Some("1"), Some(cookie), None),
            expect: Ok(CredentialVia::Cookie),
        },
        Row {
            case: "17 HEAD and OPTIONS are safe",
            parts: parts("HEAD", None, Some("1"), Some(cookie), None),
            expect: Ok(CredentialVia::Cookie),
        },
        Row {
            case: "17 PUT, DELETE, PATCH are not",
            parts: parts("DELETE", None, Some("1"), Some(cookie), None),
            expect: Err(RequestRefusal::CsrfOriginMismatch),
        },
        Row {
            case: "18 session token as bearer",
            parts: parts("POST", Some(OWN), None, None, Some(cookie)),
            expect: Err(RequestRefusal::SessionTokenAsBearer),
        },
        Row {
            case: "20 cookie that is not a session token",
            parts: parts(
                "POST",
                Some(OWN),
                Some("1"),
                Some("not-a-session-token-wp065a"),
                None,
            ),
            expect: Err(RequestRefusal::NoCredential),
        },
        Row {
            case: "20 empty cookie",
            parts: parts("POST", Some(OWN), Some("1"), Some(""), None),
            expect: Err(RequestRefusal::NoCredential),
        },
        Row {
            case: "21 unknown session",
            parts: parts("POST", Some(OWN), Some("1"), Some(unknown_session), None),
            expect: Err(RequestRefusal::InvalidSession),
        },
        Row {
            case: "21 session-prefixed junk",
            parts: parts("POST", Some(OWN), Some("1"), Some("sess_junk"), None),
            expect: Err(RequestRefusal::InvalidSession),
        },
        Row {
            case: "22 no credential at all",
            parts: parts("POST", Some(OWN), Some("1"), None, None),
            expect: Err(RequestRefusal::NoCredential),
        },
        Row {
            case: "22 empty bearer is no bearer",
            parts: parts("POST", Some(OWN), Some("1"), None, Some("")),
            expect: Err(RequestRefusal::NoCredential),
        },
        Row {
            case: "60 garbage bearer",
            parts: parts("POST", Some(OWN), None, None, Some("not-a-token-wp065a")),
            expect: Err(RequestRefusal::UnknownCredential),
        },
        Row {
            case: "61 a JWT (the reference's tokens are JWTs)",
            parts: parts("POST", Some(OWN), None, None, Some(jwt_like)),
            expect: Err(RequestRefusal::UnknownCredential),
        },
        Row {
            case: "61 a JWT with alg none",
            parts: parts("POST", Some(OWN), None, None, Some(alg_none)),
            expect: Err(RequestRefusal::UnknownCredential),
        },
        Row {
            case: "unknown access token",
            parts: parts(
                "POST",
                Some(OWN),
                None,
                None,
                Some("acc_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"),
            ),
            expect: Err(RequestRefusal::InvalidSession),
        },
        Row {
            case: "malformed access token",
            parts: parts("POST", Some(OWN), None, None, Some("acc_short")),
            expect: Err(RequestRefusal::UnknownCredential),
        },
        Row {
            case: "refresh token as bearer",
            parts: parts("POST", Some(OWN), None, None, Some(s.refresh.as_str())),
            expect: Err(RequestRefusal::WrongCredentialKind),
        },
        Row {
            case: "login token as bearer",
            parts: parts(
                "POST",
                Some(OWN),
                None,
                None,
                Some("lgn_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"),
            ),
            expect: Err(RequestRefusal::WrongCredentialKind),
        },
        Row {
            case: "API key as bearer (check_api_key's)",
            parts: parts(
                "POST",
                Some(OWN),
                None,
                None,
                Some("key_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"),
            ),
            expect: Err(RequestRefusal::WrongCredentialKind),
        },
    ];
    for row in rows {
        let r = check_request(&row.parts, now, &Policy::OBSERVED, lookup_by(&s.stored));
        assert_eq!(
            r.as_ref().map(|c| c.via),
            row.expect.as_ref().map(|v| *v),
            "case {}",
            row.case
        );
        if let Ok(caller) = r {
            assert_eq!(caller.session_id, s.stored.id);
            assert_eq!(caller.user_id, s.stored.user_id);
            assert_eq!(caller.workspace_id, s.stored.workspace_id);
            assert_eq!(caller.membership_id, s.stored.membership_id);
            assert_eq!(caller.auth_provider, "password");
        }
    }
}

#[test]
fn rules_that_need_no_store_do_not_ask_the_store() {
    let s = open_session(&mut TestRng(21), NOW);
    let asked = Cell::new(0u32);
    let counting = |_: &Presented| {
        asked.set(asked.get() + 1);
        None
    };
    let r = check_request(
        &parts("POST", None, Some("1"), Some(&s.cookie), None),
        NOW,
        &Policy::OBSERVED,
        counting,
    );
    assert_eq!(r.err(), Some(RequestRefusal::CsrfOriginMismatch));
    assert_eq!(asked.get(), 0, "the origin rule comes before the lookup");
    let r = check_request(
        &parts("POST", Some(OWN), None, Some(&s.cookie), None),
        NOW,
        &Policy::OBSERVED,
        |_: &Presented| {
            asked.set(asked.get() + 1);
            None
        },
    );
    assert_eq!(r.err(), Some(RequestRefusal::NoCredential));
    assert_eq!(asked.get(), 0);
}

#[test]
fn an_expired_a_revoked_an_idle_and_an_unknown_session_are_the_same_refusal() {
    let s = open_session(&mut TestRng(22), NOW);
    let policy = Policy::OBSERVED;
    let cookie_parts = parts("POST", Some(OWN), Some("1"), Some(&s.cookie), None);
    let bearer_parts = parts("POST", Some(OWN), None, None, Some(&s.access));
    let ask = |p: &RequestParts<'_>, session: Option<&StoredSession>, now: Timestamp| {
        check_request(p, now, &policy, |_: &Presented| session.cloned())
    };
    let alive = NOW.plus_ms(MIN);
    assert!(ask(&cookie_parts, Some(&s.stored), alive).is_ok());

    let mut revoked = s.stored.clone();
    revoked.revoked_at = Some(NOW.plus_ms(1));
    let mut expired = s.stored.clone();
    expired.expires_at = NOW.plus_ms(10);
    let idle_at = NOW.plus_ms(policy.session_idle_timeout_ms);

    for p in [&cookie_parts, &bearer_parts] {
        let unknown = ask(p, None, alive).unwrap_err();
        let revoked_err = ask(p, Some(&revoked), alive).unwrap_err();
        let expired_err = ask(p, Some(&expired), alive).unwrap_err();
        let idle_err = ask(p, Some(&s.stored), idle_at).unwrap_err();
        let absolute_err = ask(p, Some(&s.stored), s.stored.expires_at).unwrap_err();
        for e in [revoked_err, expired_err, idle_err, absolute_err] {
            assert_eq!(e, unknown);
        }
        assert_eq!(unknown, RequestRefusal::InvalidSession);
    }
    // a store that hands back the wrong row authenticates nobody
    let other = open_session(&mut TestRng(23), NOW);
    assert_eq!(
        ask(&cookie_parts, Some(&other.stored), alive).unwrap_err(),
        RequestRefusal::InvalidSession
    );
    assert_eq!(
        ask(&bearer_parts, Some(&other.stored), alive).unwrap_err(),
        RequestRefusal::InvalidSession
    );
    // a session token's hash is not accepted in the access slot, nor the reverse
    let mut swapped = s.stored.clone();
    std::mem::swap(&mut swapped.token_hash, &mut swapped.access_hash);
    assert_eq!(
        ask(&cookie_parts, Some(&swapped), alive).unwrap_err(),
        RequestRefusal::InvalidSession
    );
    assert_eq!(
        ask(&bearer_parts, Some(&swapped), alive).unwrap_err(),
        RequestRefusal::InvalidSession
    );
}

#[test]
fn an_expired_access_token_is_its_own_refusal_and_the_cookie_session_lives_on() {
    let s = open_session(&mut TestRng(24), NOW);
    let after_access = s.stored.access_expires_at.plus_ms(30_000);
    let bearer = parts("POST", Some(OWN), None, None, Some(&s.access));
    let cookie = parts("POST", Some(OWN), Some("1"), Some(&s.cookie), None);
    let b = check_request(
        &bearer,
        after_access,
        &Policy::OBSERVED,
        lookup_by(&s.stored),
    );
    assert_eq!(b.err(), Some(RequestRefusal::AccessTokenExpired), "case 78");
    let c = check_request(
        &cookie,
        after_access,
        &Policy::OBSERVED,
        lookup_by(&s.stored),
    );
    assert!(c.is_ok(), "case 79");
    // while the session is dead the token's expiry is not what is reported
    let mut revoked = s.stored.clone();
    revoked.revoked_at = Some(NOW);
    let b = check_request(
        &bearer,
        after_access,
        &Policy::OBSERVED,
        lookup_by(&revoked),
    );
    assert_eq!(b.err(), Some(RequestRefusal::InvalidSession));
}

#[test]
fn last_active_moves_only_after_the_touch_interval() {
    // case 74: unmoved after 2 minutes; case 75: moved after 5 minutes 15 seconds; expiresAt never moves
    let s = open_session(&mut TestRng(25), NOW);
    let cookie = parts("POST", Some(OWN), Some("1"), Some(&s.cookie), None);
    let at = |ms: i64| {
        check_request(
            &cookie,
            NOW.plus_ms(ms),
            &Policy::OBSERVED,
            lookup_by(&s.stored),
        )
        .unwrap()
    };
    assert!(at(0).touch.is_none());
    assert!(at(2 * MIN).touch.is_none());
    assert!(at(5 * MIN - 1).touch.is_none());
    let t = at(5 * MIN + 15_000).touch.expect("due");
    assert_eq!(t.session_id, s.stored.id);
    assert_eq!(t.last_active_at, NOW.plus_ms(5 * MIN + 15_000));
    // the interval is capped at half the idle timeout
    let short = Policy {
        session_idle_timeout_ms: 4 * MIN,
        ..Policy::OBSERVED
    };
    assert_eq!(short.touch_due_after_ms(), 2 * MIN);
    let c = check_request(&cookie, NOW.plus_ms(2 * MIN), &short, lookup_by(&s.stored)).unwrap();
    assert!(c.touch.is_some());
    // a touched session stays alive past the idle timeout measured from creation
    let mut touched = s.stored.clone();
    touched.last_active_at = NOW.plus_ms(29 * DAY);
    let r = check_request(
        &cookie,
        NOW.plus_ms(31 * DAY),
        &Policy::OBSERVED,
        lookup_by(&touched),
    );
    assert!(r.is_ok());
}

// ---- sign-out and renewal ----------------------------------------------------------------------------------------

#[test]
fn sign_out_revokes_the_session_and_every_credential_of_it_is_refused_afterwards() {
    let mut s = open_session(&mut TestRng(30), NOW);
    let now = NOW.plus_ms(MIN);
    let cookie = parts("POST", Some(OWN), Some("1"), Some(&s.cookie), None);
    let bearer = parts("POST", Some(OWN), None, None, Some(&s.access));
    assert!(check_request(&cookie, now, &Policy::OBSERVED, lookup_by(&s.stored)).is_ok());

    let revocation = sign_out(&s.stored, now);
    assert_eq!(revocation.session_id, s.stored.id);
    assert_eq!(revocation.revoked_at, now);
    assert!(revocation.apply_to(&mut s.stored));
    assert!(!revocation.apply_to(&mut s.stored), "once");
    // idempotent: signing out a revoked session gives its earlier time
    assert_eq!(sign_out(&s.stored, now.plus_ms(1000)).revoked_at, now);

    let later = now.plus_ms(1000);
    assert_eq!(
        check_request(&cookie, later, &Policy::OBSERVED, lookup_by(&s.stored)).err(),
        Some(RequestRefusal::InvalidSession),
        "case 43"
    );
    assert_eq!(
        check_request(&bearer, later, &Policy::OBSERVED, lookup_by(&s.stored)).err(),
        Some(RequestRefusal::InvalidSession),
        "cases 44 and 49, where the reference still answers"
    );
    let renewed = renew(
        &mut TestRng(31),
        &s.refresh,
        Some(&s.stored),
        later,
        &Policy::OBSERVED,
    );
    assert_eq!(
        renewed.err(),
        Some(RenewError::InvalidRefreshToken),
        "case 45, where the reference opens a new session"
    );
}

#[test]
fn sign_out_is_per_session() {
    let a = open_session(&mut TestRng(32), NOW);
    let mut b = open_session(&mut TestRng(33), NOW);
    let mut a_stored = a.stored.clone();
    assert!(sign_out(&a_stored, NOW).apply_to(&mut a_stored));
    let cookie_b = parts("POST", Some(OWN), Some("1"), Some(&b.cookie), None);
    assert!(
        check_request(
            &cookie_b,
            NOW.plus_ms(1000),
            &Policy::OBSERVED,
            lookup_by(&b.stored)
        )
        .is_ok(),
        "case 47"
    );
    // and the revocation of A does not apply to B
    assert!(!sign_out(&a_stored, NOW).apply_to(&mut b.stored));
}

#[test]
fn a_refresh_token_renews_its_session_once() {
    let mut s = open_session(&mut TestRng(34), NOW);
    let now = NOW.plus_ms(20 * MIN);
    let r = renew(
        &mut TestRng(35),
        &s.refresh,
        Some(&s.stored),
        now,
        &Policy::OBSERVED,
    )
    .expect("renewal");
    assert_eq!(r.rotation.session_id, s.stored.id);
    assert_eq!(r.rotation.expect_refresh_hash, s.stored.refresh_hash);
    assert_eq!(r.access.expires_at, now.plus_ms(30 * MIN));
    assert_eq!(r.refresh.expires_at, now.plus_ms(60 * DAY));
    assert_eq!(r.rotation.last_active_at, now);
    let (new_access, new_refresh) = (
        r.access.secret.expose().to_owned(),
        r.refresh.secret.expose().to_owned(),
    );
    assert!(new_access.starts_with("acc_") && new_refresh.starts_with("ref_"));
    assert!(r.rotation.apply_to(&mut s.stored));
    assert!(
        !r.rotation.apply_to(&mut s.stored),
        "a compare-and-set on the old refresh hash: a race renews once"
    );
    // the old refresh and the old access token are dead, the new ones live, the cookie is unchanged
    let later = now.plus_ms(1000);
    assert_eq!(
        renew(
            &mut TestRng(36),
            &s.refresh,
            Some(&s.stored),
            later,
            &Policy::OBSERVED
        )
        .err(),
        Some(RenewError::InvalidRefreshToken)
    );
    let old_bearer = parts("POST", Some(OWN), None, None, Some(&s.access));
    assert_eq!(
        check_request(&old_bearer, later, &Policy::OBSERVED, lookup_by(&s.stored)).err(),
        Some(RequestRefusal::InvalidSession)
    );
    let new_bearer = parts("POST", Some(OWN), None, None, Some(&new_access));
    assert!(check_request(&new_bearer, later, &Policy::OBSERVED, lookup_by(&s.stored)).is_ok());
    let cookie = parts("POST", Some(OWN), Some("1"), Some(&s.cookie), None);
    assert!(check_request(&cookie, later, &Policy::OBSERVED, lookup_by(&s.stored)).is_ok());
    assert!(renew(
        &mut TestRng(37),
        &new_refresh,
        Some(&s.stored),
        later,
        &Policy::OBSERVED
    )
    .is_ok());
}

#[test]
fn renewal_refuses_everything_that_is_not_a_live_refresh_token_with_one_error() {
    let s = open_session(&mut TestRng(38), NOW);
    let now = NOW.plus_ms(MIN);
    let go = |presented: &str, session: Option<&StoredSession>, at: Timestamp| {
        renew(&mut TestRng(39), presented, session, at, &Policy::OBSERVED).err()
    };
    let refused = Some(RenewError::InvalidRefreshToken);
    assert_eq!(go("", Some(&s.stored), now), refused);
    assert_eq!(go("garbage", Some(&s.stored), now), refused);
    assert_eq!(
        go(&s.access, Some(&s.stored), now),
        refused,
        "case 35: an access token is no refresh token"
    );
    assert_eq!(go(&s.cookie, Some(&s.stored), now), refused);
    assert_eq!(go(&s.refresh, None, now), refused);
    assert_eq!(
        go(
            &s.refresh,
            Some(&open_session(&mut TestRng(40), NOW).stored),
            now
        ),
        refused
    );
    let mut revoked = s.stored.clone();
    revoked.revoked_at = Some(NOW);
    assert_eq!(go(&s.refresh, Some(&revoked), now), refused);
    assert_eq!(
        go(&s.refresh, Some(&s.stored), s.stored.refresh_expires_at),
        refused
    );
    assert_eq!(
        go(&s.refresh, Some(&s.stored), s.stored.expires_at),
        refused
    );
    assert_eq!(
        go(
            &s.refresh,
            Some(&s.stored),
            NOW.plus_ms(Policy::OBSERVED.session_idle_timeout_ms)
        ),
        refused
    );
    assert!(renew(
        &mut FailingRng,
        &s.refresh,
        Some(&s.stored),
        now,
        &Policy::OBSERVED
    )
    .is_err());
}

// ---- decision 8: API keys -------------------------------------------------------------------------------------------

fn issue_key(rng: &mut TestRng, expires_at: Option<Timestamp>) -> IssuedApiKey {
    issue_api_key(rng, ws(), id("role-1"), "ci", expires_at, NOW).unwrap()
}

#[test]
fn an_api_key_belongs_to_a_workspace_has_a_role_and_is_held_only_as_a_hash() {
    let mut rng = TestRng(50);
    let k = issue_key(&mut rng, None);
    assert!(k.shown.expose().starts_with("key_"));
    assert_eq!(
        SecretHash::from_presented(SecretKind::ApiKey, k.shown.expose()).unwrap(),
        k.stored.secret_hash
    );
    assert_eq!(k.stored.workspace_id, ws());
    assert_eq!(k.stored.role_id, id("role-1"));
    assert_eq!(k.stored.created_at, NOW);
    let caller = check_api_key(k.shown.expose(), Some(&k.stored), NOW.plus_ms(DAY)).unwrap();
    assert_eq!(caller.key_id, k.stored.id);
    assert_eq!(caller.workspace_id, ws());
    assert_eq!(caller.role_id, id("role-1"));
}

#[test]
fn an_api_key_can_be_revoked_and_can_expire() {
    let mut rng = TestRng(51);
    let mut k = issue_key(&mut rng, Some(NOW.plus_ms(DAY)));
    let shown = k.shown.expose().to_owned();
    assert!(check_api_key(&shown, Some(&k.stored), NOW.plus_ms(DAY - 1)).is_ok());
    assert_eq!(
        check_api_key(&shown, Some(&k.stored), NOW.plus_ms(DAY)).err(),
        Some(ApiKeyRefusal::Expired)
    );
    let rev = revoke_api_key(&k.stored, NOW.plus_ms(1000));
    assert!(rev.apply_to(&mut k.stored));
    assert!(!rev.apply_to(&mut k.stored));
    assert_eq!(
        check_api_key(&shown, Some(&k.stored), NOW.plus_ms(2000)).err(),
        Some(ApiKeyRefusal::Revoked)
    );
    assert_eq!(
        check_api_key(&shown, Some(&k.stored), NOW.plus_ms(2 * DAY)).err(),
        Some(ApiKeyRefusal::Revoked),
        "revoked before expired"
    );
    assert_eq!(
        revoke_api_key(&k.stored, NOW.plus_ms(9999)).revoked_at,
        NOW.plus_ms(1000)
    );
}

#[test]
fn the_references_own_keys_and_every_wrong_key_are_refused_as_unknown() {
    let mut rng = TestRng(52);
    let k = issue_key(&mut rng, None);
    let now = NOW.plus_ms(1000);
    let reference_like =
        "eyJhbGciOiJFUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ4IiwidHlwZSI6IkFQSV9LRVkifQ.c2lnbmF0dXJl";
    let alg_none = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJ4In0.";
    let session = open_session(&mut TestRng(53), NOW);
    let other = issue_key(&mut TestRng(54), None);
    for bad in [
        reference_like,
        alg_none,
        "",
        "garbage",
        "key_short",
        session.cookie.as_str(),
        session.access.as_str(),
        session.refresh.as_str(),
    ] {
        assert_eq!(
            check_api_key(bad, Some(&k.stored), now).err(),
            Some(ApiKeyRefusal::Unknown),
            "{bad:?}"
        );
    }
    assert_eq!(
        check_api_key(k.shown.expose(), None, now).err(),
        Some(ApiKeyRefusal::Unknown)
    );
    assert_eq!(
        check_api_key(k.shown.expose(), Some(&other.stored), now).err(),
        Some(ApiKeyRefusal::Unknown),
        "another key's row"
    );
    // a key is not a session credential either
    let as_bearer = parts("POST", Some(OWN), None, None, Some(k.shown.expose()));
    assert_eq!(
        presented_credential(&as_bearer).err(),
        Some(RequestRefusal::WrongCredentialKind)
    );
}

#[test]
fn an_api_key_request_is_checked_before_a_key_is_made() {
    let mut rng = TestRng(55);
    for (name, expires, ok) in [
        ("", None, false),
        ("a\nb", None, false),
        (&"n".repeat(129) as &str, None, false),
        (&"n".repeat(128) as &str, None, true),
        ("ci", Some(NOW), false),
        ("ci", Some(NOW.plus_ms(-1)), false),
        ("ci", Some(NOW.plus_ms(1)), true),
    ] {
        let r = issue_api_key(&mut rng, ws(), id("role-1"), name, expires, NOW);
        assert_eq!(r.is_ok(), ok, "{name:?} {expires:?}");
        if !ok {
            assert_eq!(r.err(), Some(ApiKeyRefusal::InvalidRequest));
        }
    }
    assert!(issue_api_key(&mut FailingRng, ws(), id("role-1"), "ci", None, NOW).is_err());
}

// ---- decision 9: the pure counter -------------------------------------------------------------------------------------

#[test]
fn the_counter_counts_per_account_and_per_address_in_a_window() {
    let limits = ThrottleLimits {
        window_ms: 60_000,
        max_per_account: 3,
        max_per_address: 5,
    };
    let (mut account, mut address) = (None, None);
    for i in 0..3 {
        let o = record_attempt(account, address, NOW.plus_ms(i * 1000), &limits);
        assert_eq!(o.decision, ThrottleDecision::Allow, "attempt {i}");
        account = Some(o.account);
        address = Some(o.address);
    }
    let blocked = record_attempt(account, address, NOW.plus_ms(10_000), &limits);
    assert_eq!(
        blocked.decision,
        ThrottleDecision::Refuse {
            retry_after_ms: 50_000
        }
    );
    assert_eq!(blocked.account.count, 3, "a refused attempt is not counted");
    assert_eq!(
        blocked.address.count, 3,
        "and neither counter moves when one refuses"
    );
    // another account from the same address is allowed until the address's own limit
    let other = record_attempt(None, Some(blocked.address), NOW.plus_ms(10_000), &limits);
    assert_eq!(other.decision, ThrottleDecision::Allow);
    assert_eq!(other.address.count, 4);
    let other = record_attempt(None, Some(other.address), NOW.plus_ms(11_000), &limits);
    assert_eq!(other.address.count, 5);
    let capped = record_attempt(None, Some(other.address), NOW.plus_ms(12_000), &limits);
    assert!(
        matches!(capped.decision, ThrottleDecision::Refuse { .. }),
        "the address limit"
    );
    // after the window the counters start again
    let fresh = record_attempt(account, address, NOW.plus_ms(60_000), &limits);
    assert_eq!(fresh.decision, ThrottleDecision::Allow);
    assert_eq!((fresh.account.count, fresh.address.count), (1, 1));
    assert_eq!(fresh.account.window_start, NOW.plus_ms(60_000));
}

#[test]
fn the_counter_handles_a_clock_that_went_back_and_a_full_counter() {
    let limits = ThrottleLimits {
        window_ms: 1000,
        max_per_account: 1,
        max_per_address: 1,
    };
    let late = AttemptCounter {
        window_start: NOW.plus_ms(10_000),
        count: 7,
    };
    let o = record_attempt(Some(late), Some(late), NOW, &limits);
    assert_eq!(
        o.decision,
        ThrottleDecision::Allow,
        "a window that starts in the future is not trusted"
    );
    let max = AttemptCounter {
        window_start: NOW,
        count: u32::MAX,
    };
    let o = record_attempt(Some(max), Some(max), NOW.plus_ms(1), &limits);
    assert!(matches!(o.decision, ThrottleDecision::Refuse { .. }));
    let zero = ThrottleLimits {
        window_ms: 1000,
        max_per_account: 0,
        max_per_address: 10,
    };
    assert!(
        matches!(record_attempt(None, None, NOW, &zero).decision, ThrottleDecision::Refuse { retry_after_ms } if retry_after_ms >= 1)
    );
}

// ---- what the store holds -----------------------------------------------------------------------------------------------

#[test]
fn the_store_side_values_contain_no_secret() {
    let mut rng = TestRng(60);
    let hasher = CountingHasher::cheap();
    let user = user_with(Some(cheap_hash(PW)));
    let issued = sign_in(
        &hasher,
        &mut rng,
        Some(&user),
        Some(&membership()),
        &pw(PW),
        ORIGIN,
        NOW,
        &Policy::OBSERVED,
    )
    .unwrap();
    let login_shown = issued.shown.expose().to_owned();
    let ex = exchange_login_token(
        &mut rng,
        &login_shown,
        ORIGIN,
        &ws(),
        Some(&issued.stored),
        Some(&membership()),
        ClientInfo::default(),
        NOW,
        &Policy::OBSERVED,
    )
    .unwrap();
    let (cookie, access, refresh) = (
        ex.issued.session_secret.expose().to_owned(),
        ex.issued.access.secret.expose().to_owned(),
        ex.issued.refresh.secret.expose().to_owned(),
    );
    let renewal = renew(
        &mut rng,
        &refresh,
        Some(&ex.session),
        NOW.plus_ms(MIN),
        &Policy::OBSERVED,
    )
    .unwrap();
    let (new_access, new_refresh) = (
        renewal.access.secret.expose().to_owned(),
        renewal.refresh.secret.expose().to_owned(),
    );
    let key = issue_api_key(&mut rng, ws(), id("role-1"), "ci", None, NOW).unwrap();
    let key_shown = key.shown.expose().to_owned();
    let legacy = user_with(Some(phc(BCRYPT_STAPLE_COST4)));
    let rehash = try_sign_in(&hasher, Some(&legacy), Some(&membership()), PW)
        .unwrap()
        .rehash
        .unwrap();
    let change = set_password(&hasher, &mut rng, &user, &pw("a brand new password"), NOW).unwrap();

    let stored = [
        serde_json::to_string(&user).unwrap(),
        serde_json::to_string(&membership()).unwrap(),
        serde_json::to_string(&issued.stored).unwrap(),
        serde_json::to_string(&ex.consumption).unwrap(),
        serde_json::to_string(&ex.session).unwrap(),
        serde_json::to_string(&renewal.rotation).unwrap(),
        serde_json::to_string(&sign_out(&ex.session, NOW)).unwrap(),
        serde_json::to_string(&key.stored).unwrap(),
        serde_json::to_string(&revoke_api_key(&key.stored, NOW)).unwrap(),
        serde_json::to_string(&rehash).unwrap(),
        serde_json::to_string(&change).unwrap(),
        format!("{:?}", ex.session),
        format!("{:?}", issued.stored),
        format!("{:?}", key.stored),
        format!("{:?}", renewal.rotation),
    ]
    .join("\n");
    for secret in [
        &login_shown,
        &cookie,
        &access,
        &refresh,
        &new_access,
        &new_refresh,
        &key_shown,
    ] {
        let body = &secret[secret.find('_').unwrap() + 1..];
        assert!(
            !stored.contains(secret.as_str()),
            "a shown secret is in a stored value"
        );
        assert!(
            !stored.contains(body),
            "the body of a shown secret is in a stored value"
        );
    }
    for text in [PW, "a brand new password"] {
        assert!(!stored.contains(text), "a password is in a stored value");
    }
    // what is in there is the hash
    assert!(stored.contains(&ex.session.token_hash.to_hex()));
    assert!(stored.contains(&issued.stored.token_hash.to_hex()));
    assert!(stored.contains(&key.stored.secret_hash.to_hex()));
    // and the stored values round-trip
    let back: StoredSession =
        serde_json::from_str(&serde_json::to_string(&ex.session).unwrap()).unwrap();
    assert_eq!(back, ex.session);
    let back: StoredApiKey =
        serde_json::from_str(&serde_json::to_string(&key.stored).unwrap()).unwrap();
    assert_eq!(back, key.stored);
    let back: StoredUser = serde_json::from_str(&serde_json::to_string(&user).unwrap()).unwrap();
    assert_eq!(back, user);
}

#[test]
fn identifiers_are_validated_text() {
    assert!(UserId::new("20202020-9e3b-46d4-a556-88b9ddc2b034").is_ok());
    assert!(UserId::new("a:b_c.d-e").is_ok());
    for bad in [
        "",
        "has space",
        "slash/x",
        "q'uote",
        "semi;colon",
        "\u{e4}",
        &"x".repeat(129),
    ] {
        assert!(UserId::new(bad).is_err(), "{bad:?}");
    }
    assert!(serde_json::from_str::<UserId>("\"a b\"").is_err());
    assert_eq!(
        serde_json::to_string(&UserId::new("u1").unwrap()).unwrap(),
        "\"u1\""
    );
    let a = SessionId::generate(&mut TestRng(70)).unwrap();
    let b = SessionId::generate(&mut TestRng(71)).unwrap();
    assert_ne!(a, b);
    assert!(ApiKeyId::generate(&mut TestRng(72)).is_ok());
}

#[test]
fn the_random_adapter_for_rand_core_generators() {
    struct Counting(u8);
    impl rand_core::RngCore for Counting {
        fn next_u32(&mut self) -> u32 {
            0
        }
        fn next_u64(&mut self) -> u64 {
            0
        }
        fn fill_bytes(&mut self, dest: &mut [u8]) {
            for b in dest {
                self.0 = self.0.wrapping_add(1);
                *b = self.0;
            }
        }
        fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rand_core::Error> {
            self.fill_bytes(dest);
            Ok(())
        }
    }
    impl rand_core::CryptoRng for Counting {}
    let mut adapter = RngCoreAdapter(Counting(0));
    let (shown, _) = issue_secret(SecretKind::Session, &mut adapter).unwrap();
    assert_eq!(
        shown.expose(),
        "sess_AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA"
    );
}

#[test]
fn the_policy_is_what_was_observed() {
    let p = Policy::OBSERVED;
    assert_eq!(p.login_token_ttl_ms, 900_000);
    assert_eq!(p.access_token_ttl_ms, 1_800_000);
    assert_eq!(p.refresh_token_ttl_ms, 5_184_000_000);
    assert_eq!(p.session_absolute_ttl_ms, 180 * DAY);
    assert_eq!(p.session_idle_timeout_ms, 30 * DAY);
    assert_eq!(p.touch_due_after_ms(), 5 * MIN);
    assert_eq!(Policy::default(), p);
    assert_eq!(
        SecretError::WrongKind.to_string(),
        "the secret is of another kind"
    );
}
