//! Properties of a node that follow signals, set to closures.

use std::fmt;

use super::prop::{
    BackgroundParts, CustomProperty, Declares, Follows, IntoProp,
    One, Sides,
};
use super::property::{Declaration, Properties, StyleTarget, Styled};
use super::value::{Keyword, Value, Var, VarValue};

/// Which properties a kind is of.
#[doc(hidden)]
pub trait Kind {
    /// Calls `each` with a declaration of every one.
    fn each(&self, each: impl FnMut(&Declaration));
}

impl<T: 'static> Kind for One<T> {
    fn each(&self, mut each: impl FnMut(&Declaration)) {
        for declare in self.0 {
            each(&declare(Value::Keyword(Keyword::Unset)));
        }
    }
}

impl<T: 'static> Kind for Sides<T> {
    fn each(&self, mut each: impl FnMut(&Declaration)) {
        for declare in self.0 {
            each(&declare(Value::Keyword(Keyword::Unset)));
        }
    }
}

impl Kind for BackgroundParts {
    fn each(&self, mut each: impl FnMut(&Declaration)) {
        Keyword::Unset
            .declare(self, |declaration| each(&declaration));
    }
}

impl Kind for CustomProperty {
    fn each(&self, mut each: impl FnMut(&Declaration)) {
        each(&Declaration::Var(self.0, VarValue::Number(0.0)));
    }
}

impl<S, K, V, F> IntoProp<S, K, Follows> for F
where
    S: Styled<Target: FollowTarget>,
    K: Kind + 'static,
    V: Declares<K>,
    F: Fn() -> V + 'static,
{
    fn set(self, on: &mut S, kind: K) {
        let mut sets = SetBy::default();
        kind.each(|declaration| sets.add(declaration));
        on.target_mut().follow(Follow {
            sets,
            run: Box::new(move |set| self().declare(&kind, set)),
        });
    }
}

/// What can have properties that follow signals: what the builders of
/// nodes are made on.
#[doc(hidden)]
pub trait FollowTarget: StyleTarget {
    /// Has the node's properties follow `follow`, rather than anything
    /// that set them before.
    fn follow(&mut self, follow: Follow);
}

/// The properties a closure sets, less those set again since.
#[derive(Clone, Copy, Debug, Default)]
struct SetBy {
    properties: Properties,
    var: Option<Var>,
}

impl SetBy {
    fn add(&mut self, declaration: &Declaration) {
        match declaration {
            Declaration::Var(var, _) => self.var = Some(*var),
            declaration => {
                self.properties.insert(declaration.properties());
            }
        }
    }

    fn remove(&mut self, declaration: &Declaration) {
        match declaration {
            Declaration::Var(var, _) => {
                self.var = self.var.filter(|held| held != var);
            }
            declaration => {
                self.properties.remove(declaration.properties());
            }
        }
    }

    fn has(&self, declaration: &Declaration) -> bool {
        match declaration {
            Declaration::Var(var, _) => self.var == Some(*var),
            declaration => self.properties.has(declaration),
        }
    }

    fn is_empty(&self) -> bool {
        self.properties == Properties::NONE && self.var.is_none()
    }
}

/// Sets properties to what a closure returns.
type SetAll = dyn Fn(&mut dyn FnMut(Declaration));

/// A closure that properties of a node are set to.
#[doc(hidden)]
pub struct Follow {
    sets: SetBy,
    run: Box<SetAll>,
}

impl Follow {
    /// Calls the closure, and `set` with each property it still sets.
    pub fn run(&self, mut set: impl FnMut(Declaration)) {
        (self.run)(&mut |declaration| {
            if self.sets.has(&declaration) {
                set(declaration);
            }
        });
    }

    /// Leaves `declaration`'s property to what set it since. Returns
    /// whether there are others left to set.
    #[must_use]
    pub fn leave(&mut self, declaration: &Declaration) -> bool {
        self.sets.remove(declaration);
        !self.sets.is_empty()
    }

    /// Leaves every property `other` sets to it. Returns whether there
    /// are others left to set.
    #[must_use]
    pub fn leave_to(&mut self, other: &Self) -> bool {
        self.sets.properties.remove(other.sets.properties);
        if self.sets.var == other.sets.var {
            self.sets.var = None;
        }
        !self.sets.is_empty()
    }
}

impl fmt::Debug for Follow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Follow")
            .field("sets", &self.sets)
            .finish_non_exhaustive()
    }
}
