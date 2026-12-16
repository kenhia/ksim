//! A tiny deterministic random source, so the crate needs no dependencies and
//! a battle replays exactly from its seed.

const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn unit(bits: u64) -> f32 {
    // 24 high bits: every value is exactly representable in an f32.
    (bits >> 40) as f32 / (1u32 << 24) as f32
}

/// SplitMix64. Used in sequence while a battle is set up.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(GOLDEN);
        mix(self.0)
    }

    /// Uniform in `[0, 1)`.
    pub fn f32(&mut self) -> f32 {
        unit(self.next_u64())
    }
}

/// Uniform in `[0, 1)`, a pure function of its inputs.
///
/// The step uses this instead of a shared generator, so a drone's randomness
/// never depends on the order drones are visited in. That keeps results
/// independent of scan order and leaves the step free to run in parallel.
pub fn hash01(seed: u64, a: u64, b: u64) -> f32 {
    unit(mix(
        seed ^ mix(a.wrapping_mul(GOLDEN) ^ mix(b.wrapping_add(GOLDEN)))
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_stay_in_the_unit_interval() {
        let mut rng = Rng::new(7);
        for i in 0..10_000u64 {
            let a = rng.f32();
            let b = hash01(7, i, i * 3);
            assert!((0.0..1.0).contains(&a) && (0.0..1.0).contains(&b));
        }
    }

    #[test]
    fn same_seed_same_sequence() {
        let (mut a, mut b) = (Rng::new(42), Rng::new(42));
        assert!((0..100).all(|_| a.next_u64() == b.next_u64()));
        assert_eq!(hash01(1, 2, 3), hash01(1, 2, 3));
        assert_ne!(hash01(1, 2, 3), hash01(1, 3, 2));
    }
}
