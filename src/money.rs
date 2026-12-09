//! Exact Thai-baht amounts.
//!
//! Every money field in the P2Pay API is **THB** with at most two decimals
//! (`500` is ฿500, `1234.56` is ฿1,234.56). Floating point cannot represent
//! most of those values exactly, so [`Baht`] stores an integer number of
//! **satang** (1 THB = 100 satang) — the same unit the gateway uses
//! internally — and converts to and from a JSON number only at the boundary.

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};
use std::str::FromStr;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An amount of Thai baht, stored exactly as integer satang.
///
/// Serializes as a JSON number in baht (`500`, `1234.56`), which is what the
/// API expects, and deserializes from a JSON number (or a numeric string).
///
/// ```
/// use p2pay::Baht;
///
/// let a = Baht::from_baht(500);
/// assert_eq!(a.satang(), 50_000);
/// assert_eq!(a.to_string(), "500.00");
///
/// let b: Baht = "1234.56".parse().unwrap();
/// assert_eq!(b.satang(), 123_456);
/// assert!(Baht::from_baht(1500).is_whole_hundred());
/// ```
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Baht(i64);

/// Returned when a value cannot be represented as baht with ≤ 2 decimals.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid baht amount: {0}")]
pub struct InvalidAmount(pub String);

impl Baht {
    /// ฿0.
    pub const ZERO: Baht = Baht(0);

    /// From whole baht: `Baht::from_baht(500)` is ฿500.
    pub const fn from_baht(baht: i64) -> Self {
        Baht(baht * 100)
    }

    /// From satang: `Baht::from_satang(123_456)` is ฿1,234.56.
    pub const fn from_satang(satang: i64) -> Self {
        Baht(satang)
    }

    /// From a floating-point baht value. Fails if it is not finite or has
    /// more than two decimal places (which the API would reject with `400`).
    pub fn try_from_f64(value: f64) -> Result<Self, InvalidAmount> {
        if !value.is_finite() {
            return Err(InvalidAmount(value.to_string()));
        }
        // `{}` on f64 prints the shortest representation that round-trips,
        // so 1234.56 becomes "1234.56", not 1234.5599999….
        value.to_string().parse()
    }

    /// The amount in satang (exact).
    pub const fn satang(self) -> i64 {
        self.0
    }

    /// The amount in baht as `f64` (for display or arithmetic where exactness
    /// does not matter).
    pub fn as_f64(self) -> f64 {
        self.0 as f64 / 100.0
    }

    /// The whole-baht part, truncated toward zero.
    pub const fn whole_baht(self) -> i64 {
        self.0 / 100
    }

    /// `true` when this is a whole multiple of ฿100 — the step the API
    /// requires for deposit and withdrawal amounts (`DEPOSIT_STEP_THB` /
    /// `WITHDRAWAL_STEP_THB`).
    pub const fn is_whole_hundred(self) -> bool {
        self.0 % 10_000 == 0
    }

    /// `true` for ฿0.
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Checked addition.
    pub const fn checked_add(self, rhs: Baht) -> Option<Baht> {
        match self.0.checked_add(rhs.0) {
            Some(v) => Some(Baht(v)),
            None => None,
        }
    }

    /// Checked subtraction.
    pub const fn checked_sub(self, rhs: Baht) -> Option<Baht> {
        match self.0.checked_sub(rhs.0) {
            Some(v) => Some(Baht(v)),
            None => None,
        }
    }
}

impl fmt::Display for Baht {
    /// Always two decimals: `500.00`, `-12.50`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        write!(f, "{sign}{}.{:02}", abs / 100, abs % 100)
    }
}

impl fmt::Debug for Baht {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "฿{self}")
    }
}

impl FromStr for Baht {
    type Err = InvalidAmount;

    /// Parses `"500"`, `"500.5"`, `"1234.56"`, `"-3.25"`. Scientific notation
    /// is accepted only when it resolves to ≤ 2 decimals (`"1e3"`).
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || InvalidAmount(s.to_string());
        let t = s.trim();
        if t.is_empty() {
            return Err(err());
        }
        if t.contains(['e', 'E']) {
            return expand_exponent(t)
                .ok_or_else(err)
                .and_then(|plain| plain.parse().map_err(|_| err()));
        }
        let (neg, digits) = match t.as_bytes()[0] {
            b'-' => (true, &t[1..]),
            b'+' => (false, &t[1..]),
            _ => (false, t),
        };
        let (int, frac) = match digits.split_once('.') {
            Some((i, f)) => (i, f),
            None => (digits, ""),
        };
        if int.is_empty() && frac.is_empty() {
            return Err(err());
        }
        if !int.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return Err(err());
        }
        // Trailing zeros beyond two decimals are harmless ("1.500").
        let frac = frac.trim_end_matches('0');
        if frac.len() > 2 {
            return Err(err());
        }
        let int_val: i64 = if int.is_empty() {
            0
        } else {
            int.parse().map_err(|_| err())?
        };
        let frac_val: i64 = match frac.len() {
            0 => 0,
            1 => frac.parse::<i64>().map_err(|_| err())? * 10,
            _ => frac.parse().map_err(|_| err())?,
        };
        let satang = int_val
            .checked_mul(100)
            .and_then(|v| v.checked_add(frac_val))
            .ok_or_else(err)?;
        Ok(Baht(if neg { -satang } else { satang }))
    }
}

/// Rewrites `"1.5e3"` as `"1500"` so the decimal parser can check precision.
fn expand_exponent(s: &str) -> Option<String> {
    let (mantissa, exp) = s.split_once(['e', 'E'])?;
    let exp: i32 = exp.parse().ok()?;
    let (neg, m) = match mantissa.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, mantissa.strip_prefix('+').unwrap_or(mantissa)),
    };
    let (int, frac) = m.split_once('.').unwrap_or((m, ""));
    let mut digits: String = format!("{int}{frac}");
    let mut point = int.len() as i32 + exp;
    if point < 0 {
        digits = "0".repeat((-point) as usize) + &digits;
        point = 0;
    }
    let point = point as usize;
    if point > digits.len() {
        digits.push_str(&"0".repeat(point - digits.len()));
    }
    let (i, f) = digits.split_at(point);
    let i = if i.is_empty() { "0" } else { i };
    let sign = if neg { "-" } else { "" };
    Some(if f.is_empty() {
        format!("{sign}{i}")
    } else {
        format!("{sign}{i}.{f}")
    })
}

impl TryFrom<f64> for Baht {
    type Error = InvalidAmount;
    fn try_from(value: f64) -> Result<Self, Self::Error> {
        Baht::try_from_f64(value)
    }
}

impl From<i64> for Baht {
    /// Whole baht.
    fn from(baht: i64) -> Self {
        Baht::from_baht(baht)
    }
}

impl From<i32> for Baht {
    /// Whole baht.
    fn from(baht: i32) -> Self {
        Baht::from_baht(baht as i64)
    }
}

impl From<u32> for Baht {
    /// Whole baht.
    fn from(baht: u32) -> Self {
        Baht::from_baht(baht as i64)
    }
}

impl Add for Baht {
    type Output = Baht;
    fn add(self, rhs: Baht) -> Baht {
        Baht(self.0 + rhs.0)
    }
}

impl AddAssign for Baht {
    fn add_assign(&mut self, rhs: Baht) {
        self.0 += rhs.0;
    }
}

impl Sub for Baht {
    type Output = Baht;
    fn sub(self, rhs: Baht) -> Baht {
        Baht(self.0 - rhs.0)
    }
}

impl SubAssign for Baht {
    fn sub_assign(&mut self, rhs: Baht) {
        self.0 -= rhs.0;
    }
}

impl Neg for Baht {
    type Output = Baht;
    fn neg(self) -> Baht {
        Baht(-self.0)
    }
}

impl Sum for Baht {
    fn sum<I: Iterator<Item = Baht>>(iter: I) -> Baht {
        iter.fold(Baht::ZERO, Add::add)
    }
}

impl<'a> Sum<&'a Baht> for Baht {
    fn sum<I: Iterator<Item = &'a Baht>>(iter: I) -> Baht {
        iter.copied().sum()
    }
}

impl Serialize for Baht {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0 % 100 == 0 {
            // Whole baht → JSON integer, exactly as in the docs (`"amount": 500`).
            serializer.serialize_i64(self.0 / 100)
        } else {
            // ≤ 2 decimals always round-trips through f64's shortest repr.
            serializer.serialize_f64(self.0 as f64 / 100.0)
        }
    }
}

impl<'de> Deserialize<'de> for Baht {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BahtVisitor;

        impl Visitor<'_> for BahtVisitor {
            type Value = Baht;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an amount in baht (number or numeric string)")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Baht, E> {
                v.checked_mul(100)
                    .map(Baht)
                    .ok_or_else(|| E::custom("amount out of range"))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Baht, E> {
                i64::try_from(v)
                    .ok()
                    .and_then(|v| v.checked_mul(100))
                    .map(Baht)
                    .ok_or_else(|| E::custom("amount out of range"))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Baht, E> {
                if !v.is_finite() {
                    return Err(E::custom("amount is not finite"));
                }
                // Server values have ≤ 2 decimals; rounding to the nearest
                // satang recovers them exactly from the binary float.
                Ok(Baht((v * 100.0).round() as i64))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Baht, E> {
                v.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_any(BahtVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_display() {
        assert_eq!("500".parse::<Baht>().unwrap(), Baht::from_baht(500));
        assert_eq!("1234.56".parse::<Baht>().unwrap().satang(), 123_456);
        assert_eq!("0.5".parse::<Baht>().unwrap().satang(), 50);
        assert_eq!(".5".parse::<Baht>().unwrap().satang(), 50);
        assert_eq!("-3.25".parse::<Baht>().unwrap().satang(), -325);
        assert_eq!("1.500".parse::<Baht>().unwrap().satang(), 150);
        assert_eq!("1e3".parse::<Baht>().unwrap(), Baht::from_baht(1000));
        assert_eq!("1.5e-1".parse::<Baht>().unwrap().satang(), 15);
        assert!("1.234".parse::<Baht>().is_err());
        assert!("1.5e-3".parse::<Baht>().is_err());
        assert!("abc".parse::<Baht>().is_err());
        assert!("".parse::<Baht>().is_err());
        assert!(".".parse::<Baht>().is_err());
        assert_eq!(Baht::from_satang(-1250).to_string(), "-12.50");
        assert_eq!(Baht::from_satang(5).to_string(), "0.05");
    }

    #[test]
    fn from_f64() {
        assert_eq!(Baht::try_from_f64(1234.56).unwrap().satang(), 123_456);
        assert_eq!(Baht::try_from_f64(0.1 + 0.2).ok(), None); // 0.30000000000000004
        assert_eq!(Baht::try_from_f64(2.5).unwrap().satang(), 250);
        assert!(Baht::try_from_f64(f64::NAN).is_err());
    }

    #[test]
    fn serde_roundtrip() {
        assert_eq!(serde_json::to_string(&Baht::from_baht(500)).unwrap(), "500");
        assert_eq!(
            serde_json::to_string(&Baht::from_satang(123_456)).unwrap(),
            "1234.56"
        );
        assert_eq!(
            serde_json::to_string(&Baht::from_satang(250)).unwrap(),
            "2.5"
        );
        let v: Baht = serde_json::from_str("12497.50").unwrap();
        assert_eq!(v.satang(), 1_249_750);
        let v: Baht = serde_json::from_str("3323.3").unwrap();
        assert_eq!(v.satang(), 332_330);
        let v: Baht = serde_json::from_str("\"99.99\"").unwrap();
        assert_eq!(v.satang(), 9_999);
        let v: Baht = serde_json::from_str("-6").unwrap();
        assert_eq!(v.satang(), -600);
    }

    #[test]
    fn hundred_step() {
        assert!(Baht::from_baht(500).is_whole_hundred());
        assert!(!Baht::from_baht(150).is_whole_hundred());
        assert!(!Baht::from_satang(10_001).is_whole_hundred());
    }

    #[test]
    fn arithmetic() {
        let total: Baht = [100, 200, 50, 150].into_iter().map(Baht::from_baht).sum();
        assert_eq!(total, Baht::from_baht(500));
        assert_eq!(
            Baht::from_baht(5) - Baht::from_satang(250),
            Baht::from_satang(250)
        );
    }
}
