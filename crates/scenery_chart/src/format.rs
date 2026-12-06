//! [`NumberFormat`]: tick labels written as d3-format writes them.

use std::borrow::Cow;

use crate::ticks::{pow10, tick_step};

/// How a number is written as a label: fixed decimals, a percentage or SI
/// prefixes, with a currency symbol, thousands grouping and trimmed
/// zeros as options. A scale's `tick_format` fills in the precision its
/// ticks need. Writes as d3-format does in its default (US) locale,
/// including its minus sign, U+2212 (−).
///
/// ```
/// use scenery_chart::NumberFormat;
///
/// let price = NumberFormat::fixed().precision(2).currency("$").grouped();
/// assert_eq!(price.format(1234.5), "$1,234.50");
/// assert_eq!(price.format(-3.0), "−$3.00");
/// assert_eq!(NumberFormat::percent().format(0.25), "25%");
/// assert_eq!(NumberFormat::si().trim().format(1_500_000.0), "1.5M");
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct NumberFormat {
    notation: Notation,
    /// Decimals, or significant digits for [`Notation::Si`]; negative only
    /// as a scale computed it, and clamped when writing, as D3 clamps.
    precision: Option<i32>,
    currency: Option<Cow<'static, str>>,
    grouped: bool,
    trim: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Notation {
    /// d3-format's `f`.
    Fixed,
    /// d3-format's `%`.
    Percent,
    /// d3-format's `s`: each number with its own SI prefix.
    Si,
    /// d3-format's `formatPrefix`: every number with the prefix for
    /// 10 to this power.
    SiPrefix(i32),
}

/// SI prefixes from 10⁻²⁴ to 10²⁴ in steps of 10³, as D3 writes them.
const PREFIXES: [&str; 17] = [
    "y", "z", "a", "f", "p", "n", "µ", "m", "", "k", "M", "G", "T",
    "P", "E", "Z", "Y",
];

/// d3-format's minus sign.
const MINUS: char = '\u{2212}';

impl NumberFormat {
    fn new(notation: Notation) -> Self {
        Self {
            notation,
            precision: None,
            currency: None,
            grouped: false,
            trim: false,
        }
    }

    /// Fixed-point decimals: whole numbers unless given a
    /// [`precision`](Self::precision) (D3 defaults to six). d3-format's
    /// `f`.
    #[must_use]
    pub fn fixed() -> Self {
        Self::new(Notation::Fixed)
    }

    /// The number times 100 with a percent sign: whole percentages unless
    /// given a [`precision`](Self::precision) (D3 defaults to six).
    /// d3-format's `%`.
    #[must_use]
    pub fn percent() -> Self {
        Self::new(Notation::Percent)
    }

    /// Significant digits with an SI prefix (k, M, G, m, µ, …): six
    /// digits unless given a [`precision`](Self::precision), so usually
    /// [`trim`](Self::trim)med. d3-format's `s`. A scale's `tick_format`
    /// gives every tick the prefix of its largest value instead, as
    /// d3-format's `formatPrefix`.
    #[must_use]
    pub fn si() -> Self {
        Self::new(Notation::Si)
    }

    /// This format with `digits` decimals, or significant digits for
    /// [`si`](Self::si): at most 20, and for SI at least 1.
    #[must_use]
    pub fn precision(self, digits: u32) -> Self {
        Self {
            precision: Some(digits.min(21) as i32),
            ..self
        }
    }

    /// This format with `symbol` before the digits, after any minus sign.
    #[must_use]
    pub fn currency(
        self,
        symbol: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            currency: Some(symbol.into()),
            ..self
        }
    }

    /// This format with a comma between each three whole digits.
    #[must_use]
    pub fn grouped(self) -> Self {
        Self {
            grouped: true,
            ..self
        }
    }

    /// This format without trailing zeros after the decimal point, nor
    /// the point if nothing follows it: `1.50` as `1.5`, `2.00` as `2`.
    #[must_use]
    pub fn trim(self) -> Self {
        Self { trim: true, ..self }
    }

    /// `value` written in this format.
    #[must_use]
    pub fn format(&self, value: f64) -> String {
        let mut out = String::new();
        self.write(value, &mut out);
        out
    }

    /// `value` written in this format, appended to `out`.
    pub fn write(&self, value: f64, out: &mut String) {
        if value.is_nan() {
            out.push_str("NaN");
            return;
        }
        let magnitude = value.abs();
        let (mut digits, suffix) = match self.notation {
            Notation::Fixed => {
                (fixed(magnitude, self.decimals()), "")
            }
            Notation::Percent => {
                (fixed(magnitude * 100.0, self.decimals()), "%")
            }
            Notation::SiPrefix(exponent) => (
                fixed(
                    pow10(f64::from(-exponent)) * magnitude,
                    self.decimals(),
                ),
                prefix(exponent),
            ),
            Notation::Si => {
                let significant =
                    self.precision.unwrap_or(6).clamp(1, 21);
                si(magnitude, significant as usize)
            }
        };
        if self.trim {
            trim(&mut digits);
        }
        // A negative value that rounds to zero is written without a sign.
        let zero = digits.bytes().all(|b| matches!(b, b'0' | b'.'));
        if (value < 0.0 || (value == 0.0 && value.is_sign_negative()))
            && !zero
        {
            out.push(MINUS);
        }
        if let Some(currency) = &self.currency {
            out.push_str(currency);
        }
        if self.grouped {
            group(&digits, out);
        } else {
            out.push_str(&digits);
        }
        out.push_str(suffix);
    }

    /// Decimals for a fixed-point notation, clamped as D3 clamps them.
    fn decimals(&self) -> usize {
        self.precision.unwrap_or(0).clamp(0, 20) as usize
    }

    /// Whether a precision was given or filled in.
    pub(crate) fn has_precision(&self) -> bool {
        self.precision.is_some()
    }

    /// This format for about `count` ticks from `start` to `stop`: the
    /// precision that tells them apart, unless it has one, and for SI the
    /// prefix of the larger end. d3-scale's `tickFormat`.
    pub(crate) fn for_ticks(
        self,
        start: f64,
        stop: f64,
        count: f64,
    ) -> Self {
        let step = tick_step(start, stop, count);
        let fixed = |offset: i32| {
            exponent(step).map(|exponent| (-exponent).max(0) - offset)
        };
        match self.notation {
            Notation::Fixed => Self {
                precision: self.precision.or_else(|| fixed(0)),
                ..self
            },
            Notation::Percent => Self {
                precision: self.precision.or_else(|| fixed(2)),
                ..self
            },
            Notation::Si | Notation::SiPrefix(_) => {
                let largest = start.abs().max(stop.abs());
                let prefix = prefix_exponent(largest);
                let precision = self.precision.or_else(|| {
                    exponent(step).map(|step| (prefix - step).max(0))
                });
                Self {
                    notation: Notation::SiPrefix(prefix),
                    precision,
                    ..self
                }
            }
        }
    }
}

/// The power of ten of `x`'s leading digit, as d3-format's `exponent`;
/// `None` if `x` isn't finite.
fn exponent(x: f64) -> Option<i32> {
    if !x.is_finite() {
        return None;
    }
    // The shortest representation, as JavaScript's `toExponential()`.
    let written = format!("{:e}", x.abs());
    let (_, exponent) = written.split_once('e')?;
    exponent.parse().ok()
}

/// The SI prefix's power of ten for `x`: a multiple of 3 from -24 to 24.
fn prefix_exponent(x: f64) -> i32 {
    exponent(x)
        .map_or(0, |exponent| exponent.div_euclid(3).clamp(-8, 8) * 3)
}

fn prefix(exponent: i32) -> &'static str {
    PREFIXES[(8 + exponent / 3) as usize]
}

/// `x` (finite and not negative) in `significant` digits with its own SI
/// prefix: the digits and the prefix. d3-format's `formatPrefixAuto`.
fn si(x: f64, significant: usize) -> (String, &'static str) {
    let Some((coefficient, exponent)) = scientific(x, significant)
    else {
        return (written(x), "");
    };
    // The prefix of the rounded value, which may have carried a power.
    let prefix_power = exponent.div_euclid(3).clamp(-8, 8) * 3;
    // Where the point goes in the coefficient's digits.
    let point = exponent - prefix_power + 1;
    let n = coefficient.len() as i32;
    let digits = if point == n {
        coefficient
    } else if point > n {
        coefficient + &"0".repeat((point - n) as usize)
    } else if point > 0 {
        let (whole, fraction) = coefficient.split_at(point as usize);
        format!("{whole}.{fraction}")
    } else {
        // Below 10⁻²⁴: zeros, then fewer significant digits.
        let rest = (significant as i32 + point - 1).max(0) as usize;
        let tail =
            scientific(x, rest).map_or_else(String::new, |(c, _)| c);
        format!("0.{}{tail}", "0".repeat((-point) as usize))
    };
    (digits, prefix(prefix_power))
}

/// `x` (finite and not negative) as JavaScript's `toExponential`
/// writes it: its significant digits without the point, and the power of
/// ten of the first, rounded to `significant` digits (0 for as few as
/// tell it apart), halves up.
fn scientific(x: f64, significant: usize) -> Option<(String, i32)> {
    if !x.is_finite() {
        return None;
    }
    let written = if significant == 0 {
        format!("{x:e}")
    } else {
        let decimals = significant - 1;
        let rounded = format!("{x:.decimals$e}");
        let (_, power) = rounded.split_once('e')?;
        let power: i32 = power.parse().ok()?;
        // A tie is decided at the last kept digit's place.
        if is_tie(x, decimals as i32 - power) {
            round_up_scientific(x, decimals)
        } else {
            rounded
        }
    };
    let (mantissa, power) = written.split_once('e')?;
    Some((mantissa.replace('.', ""), power.parse().ok()?))
}

/// `x` (finite and not negative) with `decimals` decimals, as
/// JavaScript's `toFixed` writes it: halves round up, where Rust's
/// formatting rounds them to even.
fn fixed(x: f64, decimals: usize) -> String {
    if !x.is_finite() {
        return written(x);
    }
    if is_tie(x, decimals as i32) {
        // Exact with one more digit, which is a 5: drop it and carry.
        let longer = format!("{x:.*}", decimals + 1);
        let mut digits = longer[..longer.len() - 1].to_owned();
        if digits.ends_with('.') {
            digits.pop();
        }
        increment(&mut digits);
        digits
    } else {
        format!("{x:.decimals$}")
    }
}

/// Infinity as JavaScript writes it, for the formats that can't.
fn written(x: f64) -> String {
    if x.is_infinite() {
        "Infinity".to_owned()
    } else {
        x.to_string()
    }
}

/// Whether `x` (finite and not negative) lies exactly halfway between
/// two multiples of 10^-`decimals`, so rounding to them is a tie.
fn is_tie(x: f64, decimals: i32) -> bool {
    if x == 0.0 {
        return false;
    }
    // x = mantissa × 2^power exactly.
    let bits = x.to_bits();
    let raw_power = ((bits >> 52) & 0x7ff) as i32;
    let (mantissa, power) = if raw_power == 0 {
        (bits & ((1 << 52) - 1), -1074)
    } else {
        ((bits & ((1 << 52) - 1)) | (1 << 52), raw_power - 1075)
    };
    let zeros = mantissa.trailing_zeros() as i32;
    let (odd, power) = (mantissa >> zeros, power + zeros);
    if decimals >= 0 {
        // x × 10^decimals = odd × 5^decimals × 2^(power + decimals), a
        // half exactly when that power of two is -1.
        power + decimals == -1
    } else {
        // x / 10^places = odd × 2^(power - places) / 5^places: a half
        // exactly when the power of two is -1 and 5^places divides odd.
        let places = -decimals;
        power - places == -1
            && 5u64
                .checked_pow(places as u32)
                .is_some_and(|five| odd % five == 0)
    }
}

/// `x` rounded up at `decimals` decimals in scientific notation, for a
/// tie, where Rust's formatting rounds to even.
fn round_up_scientific(x: f64, decimals: usize) -> String {
    let longer = format!("{x:.*e}", decimals + 1);
    let (mantissa, power) =
        longer.split_once('e').expect("scientific");
    let mut power: i32 = power.parse().expect("an exponent");
    let mut digits = mantissa[..mantissa.len() - 1].to_owned();
    if digits.ends_with('.') {
        digits.pop();
    }
    increment(&mut digits);
    // 9.99 carried to 10.00: one more power, one digit fewer.
    if digits.starts_with("10") {
        power += 1;
        digits = digits.replacen('.', "", 1);
        digits.insert(1, '.');
        digits.truncate(decimals + 2);
        if digits.ends_with('.') {
            digits.pop();
        }
    }
    format!("{digits}e{power}")
}

/// Adds one to the last digit of the decimal `digits`, carrying.
fn increment(digits: &mut String) {
    let mut bytes = std::mem::take(digits).into_bytes();
    let mut carry = true;
    for byte in bytes.iter_mut().rev() {
        match *byte {
            b'.' => {}
            b'9' => *byte = b'0',
            _ => {
                *byte += 1;
                carry = false;
                break;
            }
        }
    }
    if carry {
        bytes.insert(0, b'1');
    }
    *digits = String::from_utf8(bytes).expect("ASCII digits");
}

/// Removes trailing zeros after a decimal point, and the point if
/// nothing follows it. d3-format's `formatTrim`.
fn trim(digits: &mut String) {
    if digits.contains('.') {
        let kept =
            digits.trim_end_matches('0').trim_end_matches('.').len();
        digits.truncate(kept);
    }
}

/// `digits` with a comma between each three whole digits, appended to
/// `out`.
fn group(digits: &str, out: &mut String) {
    let whole = digits.find('.').unwrap_or(digits.len());
    for (index, digit) in digits[..whole].chars().enumerate() {
        if index > 0 && (whole - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out.push_str(&digits[whole..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ties_round_up_as_javascript_does() {
        assert_eq!(fixed(2.5, 0), "3");
        assert_eq!(fixed(0.125, 2), "0.13");
        assert_eq!(fixed(9.5, 0), "10");
        assert_eq!(fixed(0.995, 2), "0.99"); // Not a tie: below in binary.
        assert_eq!(fixed(1234565.0, 0), "1234565");
        assert_eq!(
            scientific(1_234_565.0, 6),
            Some(("123457".into(), 6))
        );
        assert_eq!(
            scientific(9_999_995.0, 6),
            Some(("100000".into(), 7))
        );
        assert_eq!(scientific(25.0, 1), Some(("3".into(), 1)));
    }

    #[test]
    fn exponents_are_the_leading_digits_power() {
        assert_eq!(exponent(0.0), Some(0));
        assert_eq!(exponent(0.05), Some(-2));
        assert_eq!(exponent(999.0), Some(2));
        assert_eq!(exponent(f64::INFINITY), None);
        assert_eq!(prefix_exponent(0.05), -3);
        assert_eq!(prefix_exponent(1e30), 24);
    }

    /// Expected values from d3-format 3.1, its call in each comment.
    #[test]
    fn formats_match_d3() {
        let f = |format: &NumberFormat, value| format.format(value);
        // d3.format(",.2f")
        let grouped = NumberFormat::fixed().precision(2).grouped();
        assert_eq!(f(&grouped, 1_234_567.891), "1,234,567.89");
        assert_eq!(f(&grouped, -0.001), "0.00");
        assert_eq!(f(&grouped, -1.0), "−1.00");
        // d3.format("$~f"), whose precision defaults to 6.
        let price =
            NumberFormat::fixed().precision(6).currency("$").trim();
        assert_eq!(f(&price, 12.0), "$12");
        assert_eq!(f(&price, -0.4), "−$0.4");
        // d3.format("$.0f"): rounded to zero, so no sign.
        let whole = NumberFormat::fixed().precision(0).currency("$");
        assert_eq!(f(&whole, -0.4), "$0");
        // d3.format(".1%")
        let percent = NumberFormat::percent().precision(1);
        assert_eq!(f(&percent, 0.1234), "12.3%");
        // d3.format("~s")
        let si = NumberFormat::si().trim();
        assert_eq!(f(&si, 1500.0), "1.5k");
        assert_eq!(f(&si, 0.00042), "420µ");
        assert_eq!(f(&si, 999_999_999.0), "1G");
        assert_eq!(f(&si, 0.0), "0");
        assert_eq!(f(&si, 42.0), "42");
        // d3.format(".3s")
        assert_eq!(
            f(&NumberFormat::si().precision(3), 1234.0),
            "1.23k"
        );
        assert_eq!(f(&NumberFormat::si().precision(3), 1.0), "1.00");
        assert_eq!(f(&NumberFormat::fixed(), f64::NAN), "NaN");
        assert_eq!(
            f(&NumberFormat::fixed(), -f64::INFINITY),
            "−Infinity"
        );
    }
}
