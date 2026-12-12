//! Shape geometry the painter builds from objects' data: triangle and
//! chevron outlines, and paths trimmed to the part being drawn.

mod trace;
mod wedge;

pub(crate) use trace::{Measured, trace_range};
pub(crate) use wedge::{Geometry, rounded, vertices};
