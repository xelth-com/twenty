//! Randomness is an argument. Production passes the operating system's generator through
//! [`RngCoreAdapter`]; tests pass a deterministic one.

use rand_core::{CryptoRng, RngCore};

use crate::error::RandomError;

/// A source of cryptographically secure random bytes. The crate never creates one.
pub trait SecureRandom {
    /// Fills `buf` with random bytes, or fails (and then nothing may be used).
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError>;
}

impl<T: SecureRandom + ?Sized> SecureRandom for &mut T {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        (**self).fill(buf)
    }
}

/// Makes any `rand_core` generator that is marked cryptographically secure a [`SecureRandom`]:
/// `RngCoreAdapter(OsRng)` is the production source (`OsRng` comes from the caller's `rand_core`
/// with its `getrandom` feature; this crate does not enable it).
pub struct RngCoreAdapter<R>(pub R);

impl<R: RngCore + CryptoRng> SecureRandom for RngCoreAdapter<R> {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        self.0.try_fill_bytes(buf).map_err(|_| RandomError)
    }
}

/// `N` random bytes. A generator that hands back only zeros (a broken one) is refused, so that two
/// secrets can never be the same all-zero secret.
pub(crate) fn fill_array<const N: usize, R: SecureRandom + ?Sized>(
    rng: &mut R,
) -> Result<[u8; N], RandomError> {
    let mut out = [0u8; N];
    rng.fill(&mut out)?;
    if N >= 8 && out.iter().all(|b| *b == 0) {
        return Err(RandomError);
    }
    Ok(out)
}
