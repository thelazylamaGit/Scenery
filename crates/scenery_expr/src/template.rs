//! [`Template`]: the text a `format` fills in.
use std::fmt::{self, Write as _};

/// The most decimals a placeholder can ask for: past 17 digits an `f64`
/// has nothing more to show.
const MAX_DECIMALS: u8 = 17;

/// Text with a gap for each number, parsed once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Template {
    /// The text before each gap, with the gap's decimals.
    gaps: Vec<(Box<str>, Option<u8>)>,
    /// The text after the last gap.
    end: Box<str>,
}

/// Why a [`format`](crate::format()) template can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TemplateError {
    /// A `{` or `}` that is neither a placeholder nor doubled.
    Brace {
        /// The template.
        template: Box<str>,
    },
    /// The template has a different number of placeholders than values.
    Count {
        /// The template.
        template: Box<str>,
        /// How many placeholders it has.
        placeholders: usize,
        /// How many values it was given.
        values: usize,
    },
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Brace { template } => write!(
                f,
                "\"{template}\" has a brace that isn't `{{}}` or \
                 `{{:.2}}` (up to {MAX_DECIMALS} decimals); double it \
                 to show it"
            ),
            Self::Count {
                template,
                placeholders,
                values,
            } => write!(
                f,
                "\"{template}\" has {placeholders} placeholders, but \
                 was given {values} values"
            ),
        }
    }
}

impl std::error::Error for TemplateError {}

impl Template {
    pub(crate) fn parse(
        template: &str,
        values: usize,
    ) -> Result<Self, TemplateError> {
        let brace = || TemplateError::Brace {
            template: template.into(),
        };
        let mut gaps = Vec::new();
        let mut text = String::new();
        let mut rest = template;
        while let Some(at) = rest.find(['{', '}']) {
            text.push_str(&rest[..at]);
            rest = &rest[at..];
            if let Some(after) = rest.strip_prefix("{{") {
                text.push('{');
                rest = after;
            } else if let Some(after) = rest.strip_prefix("}}") {
                text.push('}');
                rest = after;
            } else {
                let (inside, after) = rest
                    .strip_prefix('{')
                    .and_then(|rest| rest.split_once('}'))
                    .ok_or_else(brace)?;
                let decimals = if inside.is_empty() {
                    None
                } else {
                    let decimals = inside
                        .strip_prefix(":.")
                        .and_then(|digits| digits.parse().ok())
                        .filter(|&digits| digits <= MAX_DECIMALS);
                    Some(decimals.ok_or_else(brace)?)
                };
                let before = std::mem::take(&mut text);
                gaps.push((before.into(), decimals));
                rest = after;
            }
        }
        text.push_str(rest);
        if gaps.len() != values {
            return Err(TemplateError::Count {
                template: template.into(),
                placeholders: gaps.len(),
                values,
            });
        }
        Ok(Self {
            gaps,
            end: text.into(),
        })
    }

    /// The text with `numbers` in its gaps.
    pub(crate) fn fill(
        &self,
        numbers: impl Iterator<Item = f64>,
    ) -> String {
        let mut text = String::new();
        for ((before, decimals), number) in
            self.gaps.iter().zip(numbers)
        {
            text.push_str(before);
            match decimals {
                Some(decimals) => write!(
                    text,
                    "{number:.*}",
                    usize::from(*decimals)
                ),
                None => write!(text, "{number}"),
            }
            .expect("writing to a string can't fail");
        }
        text.push_str(&self.end);
        text
    }
}
