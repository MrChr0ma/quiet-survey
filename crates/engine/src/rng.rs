//! Seeds and random numbers.
//!
//! ChaCha8 gives the same stream of numbers on every platform. The helpers that
//! turn a number into a choice are written here, because the ones of the `rand`
//! crate are allowed to change between versions and would break old seeds.

use std::fmt;

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng as _, SeedableRng};

/// Identifies a run. Shown as `7F3A-19C2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seed(pub u32);

impl fmt::Display for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04X}-{:04X}", self.0 >> 16, self.0 & 0xFFFF)
    }
}

impl Seed {
    /// Accepts `7F3A-19C2`, `7f3a19c2` or fewer digits. `None` when it is not a seed.
    pub fn parse(text: &str) -> Option<Seed> {
        let digits: String = text
            .chars()
            .filter(|c| *c != '-' && !c.is_whitespace())
            .collect();
        if digits.is_empty() || digits.len() > 8 {
            return None;
        }
        // `from_str_radix` alone would accept a leading "+".
        if !digits.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(&digits, 16).ok().map(Seed)
    }
}

pub struct GameRng {
    inner: ChaCha8Rng,
}

impl GameRng {
    pub fn new(seed: Seed) -> Self {
        let mut key = [0u8; 32];
        key[..4].copy_from_slice(&seed.0.to_le_bytes());
        GameRng {
            inner: ChaCha8Rng::from_seed(key),
        }
    }

    /// Another stream for the same seed, so that the start of a run never moves
    /// what the rest of the world draws.
    pub fn for_start(seed: Seed, version: u32) -> Self {
        let mut key = [0u8; 32];
        key[..4].copy_from_slice(&seed.0.to_le_bytes());
        key[4..9].copy_from_slice(b"start");
        key[12..16].copy_from_slice(&version.to_le_bytes());
        GameRng {
            inner: ChaCha8Rng::from_seed(key),
        }
    }

    /// A number from 0 to `limit - 1`. Returns 0 when `limit` is 0.
    pub fn below(&mut self, limit: usize) -> usize {
        if limit == 0 {
            return 0;
        }
        let number = u64::from(self.inner.next_u32());
        // Scales a 32-bit number to the range: the bias is negligible here.
        ((number * limit as u64) >> 32) as usize
    }

    pub fn between(&mut self, low: usize, high: usize) -> usize {
        low + self.below(high - low + 1)
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }

    /// Fisher-Yates shuffle.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}
