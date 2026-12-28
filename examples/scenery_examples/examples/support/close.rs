//! Comparing frames that were worked out in different ways.
//!
//! [`fingerprint`](super::fingerprint) sees the last bit of every number,
//! and a script's `PI() / 3` differs there from Rust's `FRAC_PI_3`.

/// The most two numbers can differ by: far less than can be seen.
const CLOSE: f64 = 1e-6;

/// Check that two frames, as `fingerprint::describe` gives them, hold the
/// same items with numbers that are the same but for rounding.
#[track_caller]
pub fn assert_close(found: &str, expected: &str) {
    let (mut a, mut b) = (parts(found), parts(expected));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return,
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b))
                if matches!(
                    (a.parse::<f64>(), b.parse::<f64>()),
                    (Ok(a), Ok(b)) if (a - b).abs() <= CLOSE
                ) => {}
            (a, b) => panic!("found {a:?}, expected {b:?}"),
        }
    }
}

/// Numbers, such as `4.5e-16`, and what is between them. Words are split at
/// each "e", the same way in both texts.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    let number = |c: char| c.is_ascii_digit() || "+-.e".contains(c);
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = number(rest.chars().next()?);
        let end =
            rest.find(|c| number(c) != first).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        rest = after;
        Some(part)
    })
}
