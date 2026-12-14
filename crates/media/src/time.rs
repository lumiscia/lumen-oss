use std::num::NonZeroU32;

/// Seconds per timestamp tick, as a fraction with a nonzero numerator and denominator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeBase {
    num: u32,
    den: u32,
}

impl TimeBase {
    pub const fn new(num: u32, den: u32) -> Option<Self> {
        if num == 0 || den == 0 {
            None
        } else {
            Some(Self { num, den })
        }
    }

    /// One tick per sample at `rate` samples a second.
    pub const fn per_second(rate: NonZeroU32) -> Self {
        Self {
            num: 1,
            den: rate.get(),
        }
    }

    pub const fn num(self) -> u32 {
        self.num
    }

    pub const fn den(self) -> u32 {
        self.den
    }

    pub fn seconds(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }
}

/// How [`rescale`] rounds a time that falls between ticks of the new time base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rounding {
    /// To the nearest tick, halves away from zero.
    Nearest,
    /// To the next tick toward positive infinity.
    Up,
    /// To the previous tick toward negative infinity.
    Down,
}

/// `value` ticks of `from` as ticks of `to`, returning `None` when the rounded result does not
/// fit in `i64`. Rounding matches FFmpeg's `av_rescale_rnd` for representable results and
/// ordinary timestamps. Here `i64::MIN` is a number, so readers must filter any missing-timestamp
/// sentinel first.
pub fn checked_rescale(
    value: i64,
    from: TimeBase,
    to: TimeBase,
    rounding: Rounding,
) -> Option<i64> {
    // |value| <= 2^63 and each product of two u32s is < 2^64, so this stays below 2^127.
    let numerator = i128::from(value) * (i128::from(from.num) * i128::from(to.den));
    let denominator = i128::from(from.den) * i128::from(to.num);
    let floor = numerator.div_euclid(denominator);
    let remainder = numerator.rem_euclid(denominator);
    let rounded = match rounding {
        Rounding::Down => floor,
        Rounding::Up => floor + i128::from(remainder != 0),
        Rounding::Nearest => {
            let twice = remainder * 2;
            let up = if numerator >= 0 {
                twice >= denominator
            } else {
                twice > denominator
            };
            floor + i128::from(up)
        }
    };
    i64::try_from(rounded).ok()
}

/// `value` ticks of `from` as ticks of `to`, computed exactly and saturating at the `i64` range.
pub fn rescale(value: i64, from: TimeBase, to: TimeBase, rounding: Rounding) -> i64 {
    checked_rescale(value, from, to, rounding).unwrap_or(if value < 0 {
        i64::MIN
    } else {
        i64::MAX
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(num: u32, den: u32) -> TimeBase {
        TimeBase::new(num, den).unwrap()
    }

    #[test]
    fn rescale_rounds_halves_away_from_zero_and_directed_modes_by_sign() {
        let half = base(1, 2);
        let whole = base(1, 1);
        let cases = [
            (3, Rounding::Nearest, 2),
            (-3, Rounding::Nearest, -2),
            (1, Rounding::Nearest, 1),
            (-1, Rounding::Nearest, -1),
            (3, Rounding::Up, 2),
            (-3, Rounding::Up, -1),
            (3, Rounding::Down, 1),
            (-3, Rounding::Down, -2),
        ];
        for (value, rounding, expected) in cases {
            assert_eq!(
                rescale(value, half, whole, rounding),
                expected,
                "{value} {rounding:?}"
            );
        }
        assert_eq!(
            rescale(i64::MAX, base(1, 1), base(1, u32::MAX), Rounding::Nearest),
            i64::MAX
        );
        assert_eq!(
            rescale(i64::MIN, base(1, 1), base(1, u32::MAX), Rounding::Nearest),
            i64::MIN
        );
    }
}
