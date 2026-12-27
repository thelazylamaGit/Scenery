//! What the properties of a node are given as: a value, or a closure that
//! follows signals.

use std::fmt;

use accesskit::Toggled;

/// Whether something holds: a `bool`, or with the `reactive` feature a
/// closure that returns one, called again when a signal it read changes.
pub struct Condition {
    /// Whether it does, unless it follows a closure.
    pub(super) holds: bool,
    #[cfg(feature = "reactive")]
    pub(super) follows: Option<Box<dyn Fn() -> bool>>,
}

impl fmt::Debug for Condition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.holds.fmt(f)
    }
}

#[cfg(feature = "reactive")]
impl Condition {
    /// A closure that says whether it holds.
    pub(crate) fn into_closure(self) -> Box<dyn Fn() -> bool> {
        let holds = self.holds;
        self.follows.unwrap_or_else(|| Box::new(move || holds))
    }
}

impl From<bool> for Condition {
    fn from(holds: bool) -> Self {
        Self {
            holds,
            #[cfg(feature = "reactive")]
            follows: None,
        }
    }
}

#[cfg(feature = "reactive")]
impl<F: Fn() -> bool + 'static> From<F> for Condition {
    fn from(holds: F) -> Self {
        Self {
            holds: false,
            follows: Some(Box::new(holds)),
        }
    }
}

/// Whether something is on, off, or partly each: a `bool` or a
/// [`Toggled`], or with the `reactive` feature a closure that returns one,
/// called again when a signal it read changes. ARIA's "tristate".
pub struct Tristate {
    /// What it is, unless it follows a closure.
    pub(super) fixed: Toggled,
    #[cfg(feature = "reactive")]
    pub(super) follows: Option<Box<dyn Fn() -> Toggled>>,
}

impl fmt::Debug for Tristate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.fixed.fmt(f)
    }
}

impl From<Toggled> for Tristate {
    fn from(fixed: Toggled) -> Self {
        Self {
            fixed,
            #[cfg(feature = "reactive")]
            follows: None,
        }
    }
}

impl From<bool> for Tristate {
    fn from(on: bool) -> Self {
        Toggled::from(on).into()
    }
}

#[cfg(feature = "reactive")]
impl<V: Into<Toggled>, F: Fn() -> V + 'static> From<F> for Tristate {
    fn from(on: F) -> Self {
        Self {
            fixed: Toggled::False,
            follows: Some(Box::new(move || on().into())),
        }
    }
}

/// A number: an `f64`, or what becomes one, or with the `reactive` feature
/// a closure that returns one, called again when a signal it read changes.
pub struct Number {
    /// What it is, unless it follows a closure.
    pub(super) fixed: f64,
    #[cfg(feature = "reactive")]
    pub(super) follows: Option<Box<dyn Fn() -> f64>>,
}

impl Number {
    /// What it is now. A closure reading it follows what it does.
    ///
    /// ```
    /// use scenery_ui::{Number, RwSignal};
    ///
    /// let length = RwSignal::new(8.0);
    /// let max = Number::from(move || length.get());
    /// length.set(12.0);
    /// assert_eq!(max.get(), 12.0);
    /// assert_eq!(Number::from(3).get(), 3.0);
    /// ```
    #[must_use]
    pub fn get(&self) -> f64 {
        #[cfg(feature = "reactive")]
        if let Some(follows) = &self.follows {
            return follows();
        }
        self.fixed
    }
}

impl fmt::Debug for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        #[cfg(feature = "reactive")]
        if self.follows.is_some() {
            return f.write_str("a closure");
        }
        self.fixed.fmt(f)
    }
}

macro_rules! numbers {
    ($($from:ty),+) => {$(
        impl From<$from> for Number {
            fn from(number: $from) -> Self {
                Self {
                    fixed: number.into(),
                    #[cfg(feature = "reactive")]
                    follows: None,
                }
            }
        }
    )+};
}

numbers!(f64, f32, i32, u32);

#[cfg(feature = "reactive")]
impl<V: Into<f64>, F: Fn() -> V + 'static> From<F> for Number {
    fn from(number: F) -> Self {
        Self {
            fixed: 0.0,
            follows: Some(Box::new(move || number().into())),
        }
    }
}
