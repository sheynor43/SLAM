//! .NET's `System.Random` with a seed, which lazer's Random and Target Practice draw from.

/// `int.MaxValue`.
const MBIG: i32 = i32::MAX;
/// The constant of Knuth's subtractive generator.
const MSEED: i32 = 161_803_398;

// Ported from .NET 8: src/libraries/System.Private.CoreLib/src/System/Random.Net5CompatImpl.cs (CompatPrng)
/// `new Random(seed)`: .NET keeps Knuth's subtractive generator for seeded instances, so the
/// same seed gives the same numbers in every .NET version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetRandom {
    seed_array: [i32; 56],
    inext: usize,
    inextp: usize,
}

impl NetRandom {
    /// The generator of `seed`.
    pub fn new(seed: i32) -> NetRandom {
        let subtraction = if seed == i32::MIN {
            i32::MAX
        } else {
            seed.abs()
        };
        let mut seed_array = [0i32; 56];
        let mut mj = MSEED - subtraction;
        seed_array[55] = mj;
        let mut mk = 1;
        let mut ii = 0;
        for _ in 1..55 {
            ii += 21;
            if ii >= 55 {
                ii -= 55;
            }
            seed_array[ii] = mk;
            mk = mj - mk;
            if mk < 0 {
                mk += MBIG;
            }
            mj = seed_array[ii];
        }
        for _ in 1..5 {
            for i in 1..56 {
                let mut n = i + 30;
                if n >= 55 {
                    n -= 55;
                }
                seed_array[i] = seed_array[i].wrapping_sub(seed_array[1 + n]);
                if seed_array[i] < 0 {
                    seed_array[i] += MBIG;
                }
            }
        }
        NetRandom {
            seed_array,
            inext: 0,
            inextp: 21,
        }
    }

    /// `InternalSample`: the next number in `[0, int.MaxValue)`.
    fn internal_sample(&mut self) -> i32 {
        let mut next = self.inext + 1;
        if next >= 56 {
            next = 1;
        }
        let mut nextp = self.inextp + 1;
        if nextp >= 56 {
            nextp = 1;
        }
        let mut value = self.seed_array[next].wrapping_sub(self.seed_array[nextp]);
        if value == MBIG {
            value -= 1;
        }
        if value < 0 {
            value += MBIG;
        }
        self.seed_array[next] = value;
        self.inext = next;
        self.inextp = nextp;
        value
    }

    /// `Next()`: a number in `[0, int.MaxValue)`.
    pub fn next_int(&mut self) -> i32 {
        self.internal_sample()
    }

    /// `NextDouble()`: a number in `[0, 1)`.
    pub fn next_double(&mut self) -> f64 {
        f64::from(self.internal_sample()) * (1.0 / f64::from(MBIG))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_give_dotnets_numbers() {
        // `new Random(0).Next()` and `new Random(42).Next()` in .NET.
        assert_eq!(NetRandom::new(0).next_int(), 1_559_595_546);
        assert_eq!(NetRandom::new(42).next_int(), 1_434_747_710);
        let mut random = NetRandom::new(42);
        let first = random.next_double();
        assert!((0.0..1.0).contains(&first));
        // The minimum seed counts as the maximum.
        assert_eq!(NetRandom::new(i32::MIN), NetRandom::new(i32::MAX));
        assert_eq!(NetRandom::new(-7), NetRandom::new(7));
    }
}
