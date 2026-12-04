//! [`Group`]: a node with no drawing of its own.

use super::{Draws, Kind, Kinds, sealed::Stored};

/// A node that draws nothing itself: its children move, turn, scale and
/// fade with it. Use one to animate several objects as a unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Group;

impl Stored for Group {
    fn store(_: &mut Kinds, _: u32, _: Self) -> Draws {
        Draws::Nothing
    }
    fn get(_: &Kinds, draws: Draws) -> Option<&Self> {
        (draws == Draws::Nothing).then_some(&Group)
    }
    fn get_mut(_: &mut Kinds, _: Draws) -> Option<&mut Self> {
        // A group has no data to change.
        None
    }
}
impl Kind for Group {}
crate::insert::placement!(Group);
