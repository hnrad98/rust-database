use std::cmp::Ordering;
use std::fmt;

/// The most digits that always fit in an `i64`.
pub const MAX_PRECISION: u8 = 18;

/// An exact number, kept as a count of its smallest step: 2.50 is 250 with scale 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal {
    pub units: i64,
    pub scale: u8,
}

impl Decimal {
    /// Returns `None` if the text isn't a number, or needs more digits than allowed.
    /// Nothing is ever rounded.
    pub fn parse(text: &str, precision: u8, scale: u8) -> Option<Decimal> {
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));

        if whole.is_empty() && fraction.is_empty() {
            return None;
        }
        if !is_digits(whole) || !is_digits(fraction) || fraction.len() > scale as usize {
            return None;
        }

        let width = scale as usize;
        let units: i64 = format!("{whole}{fraction:0<width$}").parse().ok()?;
        let units = if negative { -units } else { units };
        let decimal = Decimal { units, scale };
        if !decimal.fits(precision, scale) {
            return None;
        }
        Some(decimal)
    }

    pub fn fits(self, precision: u8, scale: u8) -> bool {
        let limit = 10_u64.pow(precision as u32);
        self.scale == scale && self.units.unsigned_abs() < limit
    }

    /// The same number with another scale: 2.5 becomes 2.50.
    /// Returns `None` if a digit would be lost or the number gets too big.
    pub fn with_scale(self, scale: u8) -> Option<Decimal> {
        let units = if scale >= self.scale {
            let step = 10_i64.pow((scale - self.scale) as u32);
            self.units.checked_mul(step)?
        } else {
            let step = 10_i64.pow((self.scale - scale) as u32);
            if self.units % step != 0 {
                return None;
            }
            self.units / step
        };
        Some(Decimal { units, scale })
    }

    pub fn checked_add(self, other: Decimal) -> Option<Decimal> {
        let scale = self.scale.max(other.scale);
        let left = self.with_scale(scale)?.units;
        let right = other.with_scale(scale)?.units;
        let units = left.checked_add(right)?;
        Some(Decimal { units, scale })
    }

    pub fn checked_sub(self, other: Decimal) -> Option<Decimal> {
        let scale = self.scale.max(other.scale);
        let left = self.with_scale(scale)?.units;
        let right = other.with_scale(scale)?.units;
        let units = left.checked_sub(right)?;
        Some(Decimal { units, scale })
    }

    /// 1.5 times 0.25 is 15 times 25 = 375 steps, with 1 + 2 = 3 decimals: 0.375.
    pub fn checked_mul(self, other: Decimal) -> Option<Decimal> {
        let units = self.units.checked_mul(other.units)?;
        let scale = self.scale + other.scale;
        Some(Decimal { units, scale })
    }

    /// Brings both to the same scale first. `i128` has room for every case.
    pub fn compare(self, other: Decimal) -> Ordering {
        let left = self.units as i128 * 10_i128.pow(other.scale as u32);
        let right = other.units as i128 * 10_i128.pow(self.scale as u32);
        left.cmp(&right)
    }
}

fn is_digits(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit())
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let sign = if self.units < 0 { "-" } else { "" };
        let size = self.units.unsigned_abs();
        if self.scale == 0 {
            return write!(f, "{sign}{size}");
        }

        let one = 10_u64.pow(self.scale as u32);
        let width = self.scale as usize;
        write!(f, "{sign}{}.{:0width$}", size / one, size % one)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printed(text: &str) -> Option<String> {
        Decimal::parse(text, 6, 2).map(|decimal| decimal.to_string())
    }

    #[test]
    fn prints_what_it_read() {
        for text in ["0.00", "2.50", "-2.50", "0.07", "-0.07", "9999.99"] {
            assert_eq!(printed(text).as_deref(), Some(text));
        }
    }

    #[test]
    fn fills_in_missing_decimals() {
        assert_eq!(printed("3").as_deref(), Some("3.00"));
        assert_eq!(printed("3.5").as_deref(), Some("3.50"));
        assert_eq!(printed(".5").as_deref(), Some("0.50"));
    }

    #[test]
    fn refuses_what_does_not_fit() {
        for text in ["2.505", "10000", "-10000", "99999999999999999999"] {
            assert_eq!(printed(text), None, "{text}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_number() {
        for text in [
            "", "-", ".", "--1", "+1", "1.-5", "1.2.3", "1,5", "abc", "1e3",
        ] {
            assert_eq!(printed(text), None, "{text}");
        }
    }

    #[test]
    fn works_without_decimals_and_with_the_most_digits() {
        let whole = Decimal::parse("42", 6, 0).unwrap();
        assert_eq!(whole.to_string(), "42");

        let longest = "9".repeat(MAX_PRECISION as usize);
        let decimal = Decimal::parse(&longest, MAX_PRECISION, 0).unwrap();
        assert_eq!(decimal.to_string(), longest);
    }

    #[test]
    fn calculates_exactly() {
        let read = |text: &str| {
            let scale = text.split_once('.').map_or(0, |(_, end)| end.len());
            Decimal::parse(text, MAX_PRECISION, scale as u8).unwrap()
        };
        let printed = |result: Option<Decimal>| result.map(|decimal| decimal.to_string());

        assert_eq!(
            printed(read("0.1").checked_add(read("0.2"))).unwrap(),
            "0.3"
        );
        assert_eq!(
            printed(read("1").checked_sub(read("0.05"))).unwrap(),
            "0.95"
        );
        assert_eq!(
            printed(read("-1.5").checked_mul(read("0.25"))).unwrap(),
            "-0.375"
        );

        let largest = read(&"9".repeat(18));
        assert_eq!(largest.checked_mul(largest), None);
        assert_eq!(largest.checked_add(read("0.01")), None);
        assert_eq!(read("-10").compare(read("-9.99")), Ordering::Less);
        assert_eq!(
            largest.compare(read("0.000000000000000001")),
            Ordering::Greater
        );
    }
}
