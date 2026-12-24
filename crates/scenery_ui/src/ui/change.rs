//! Changing what a property is set to where it is set, as the inspector's
//! panel does: a rule through hot reload's path, or a node's own style.

use std::error::Error;
use std::fmt;

use scenery_ui_style::ParsedSheet;

use super::Ui;
use super::inspect::Source;
use crate::node::NodeId;
use crate::style::Styled;

/// Why [`Ui::set_property`] changed nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SetPropertyError {
    /// The node was removed, or no rule that is there applies to it.
    NotThere,
    /// This is wrong with the name or value.
    Css(String),
}

impl fmt::Display for SetPropertyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotThere => {
                f.write_str("what sets it is no longer there")
            }
            Self::Css(message) => f.write_str(message),
        }
    }
}

impl Error for SetPropertyError {}

impl Ui {
    /// Sets the property called `name` to `value`, both as CSS writes
    /// them, where `source` says, one of those [`inspect`](Self::inspect)
    /// gives for `id`. The next frame shows it.
    ///
    /// In a [rule](Source::Rule) it changes for every node the rule
    /// applies to, until the stylesheet is read again: its file isn't
    /// written. [In Rust](Source::Rust) it is set on `id` alone, over all
    /// rules, until the program sets it again. `name` may be a shorthand,
    /// or a variable, and need not have been set there before.
    ///
    /// # Errors
    ///
    /// If either can't be read, or what sets it isn't there any more.
    ///
    /// ```
    /// use scenery_ui::devtools::Source;
    /// use scenery_ui::{div, harness::Harness};
    ///
    /// let mut harness = Harness::new();
    /// let node = harness.mount(div());
    /// let ui = harness.ui_mut();
    /// ui.set_property(node, &Source::Rust, "padding", "4px 8px")?;
    /// harness.frame();
    /// assert_eq!(harness.rect(node).height(), 8.0);
    /// # Ok::<(), scenery_ui::devtools::SetPropertyError>(())
    /// ```
    pub fn set_property(
        &mut self,
        id: NodeId,
        source: &Source,
        name: &str,
        value: &str,
    ) -> Result<(), SetPropertyError> {
        if !self.contains(id) {
            return Err(SetPropertyError::NotThere);
        }
        let declarations = ParsedSheet::declarations(name, value)
            .map_err(SetPropertyError::Css)?;
        if *source == Source::Rust {
            self.set_style(id, |mut style| {
                for declaration in declarations {
                    style.declare(declaration);
                }
                style
            });
            return Ok(());
        }
        let (sheet, rule) = self
            .rules_of(id)
            .into_iter()
            .find(|&at| Self::source(at) == *source)
            .ok_or(SetPropertyError::NotThere)?;
        let now = sheet.with_declared(rule, declarations);
        self.replace_sheet(sheet, now);
        Ok(())
    }
}
