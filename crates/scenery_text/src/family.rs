//! Which fonts text asks for, by name.

use std::fmt;
use std::sync::Arc;

use parley::GenericFamily;

/// The font families text is set in, best first: one name, or a list of
/// fallbacks. Each letter is drawn with the first that has it.
///
/// An array holds one name in each place. A string is read as CSS's
/// `font-family` is, so it can be a whole list. Besides names there are
/// the generic families, such as `system-ui` and `monospace`.
///
/// ```
/// use scenery_text::FontFamily;
///
/// let listed = FontFamily::from(["Comic Sans MS", "monospace"]);
/// assert_eq!(listed, "\"Comic Sans MS\", monospace".into());
/// ```
///
/// The default names none, for the font text is set in unless told
/// otherwise.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FontFamily(Arc<str>);

impl FontFamily {
    /// The families as CSS writes them.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for FontFamily {
    fn default() -> Self {
        Self("".into())
    }
}

impl fmt::Display for FontFamily {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<Arc<str>> for FontFamily {
    fn from(families: Arc<str>) -> Self {
        Self(families)
    }
}

impl From<&str> for FontFamily {
    fn from(families: &str) -> Self {
        Self(families.into())
    }
}

impl From<String> for FontFamily {
    fn from(families: String) -> Self {
        Self(families.into())
    }
}

impl<S: AsRef<str>, const N: usize> From<[S; N]> for FontFamily {
    fn from(names: [S; N]) -> Self {
        let names: Vec<_> =
            names.iter().map(|name| quoted(name.as_ref())).collect();
        Self(names.join(", ").into())
    }
}

/// `name` as an item of a CSS list, where only names are quoted.
fn quoted(name: &str) -> String {
    if GenericFamily::parse(name).is_some() {
        name.to_owned()
    } else if name.contains('"') {
        format!("'{name}'")
    } else {
        format!("\"{name}\"")
    }
}
