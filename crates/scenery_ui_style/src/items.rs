//! The list behind the types of properties that take several values.

use std::ops::Deref;
use std::sync::Arc;

/// Values in a row: known while compiling, so a stylesheet needs no
/// setting up, or shared by the styles that have them.
#[derive(Clone, Debug)]
pub(crate) enum Items<T: 'static> {
    Static(&'static [T]),
    Shared(Arc<[T]>),
}

impl<T> Deref for Items<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        match self {
            Self::Static(items) => items,
            Self::Shared(items) => items,
        }
    }
}

impl<T: PartialEq> PartialEq for Items<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}
