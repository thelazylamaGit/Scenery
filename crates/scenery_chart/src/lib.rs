//! Chart maths: scales that map data onto the screen, the ticks to label
//! them with, the formats to write the labels in, and the lines and
//! areas that draw the data.
//!
//! Everything here is plain functions and small values, with no scene,
//! timeline or renderer, so a chart in an animation, an editor panel or
//! an SVG export can share it. The algorithms follow D3's (d3-array,
//! d3-scale, d3-format, d3-shape) and the tests check against its
//! outputs.
//!
//! ```
//! use scenery_chart::{Linear, NumberFormat};
//!
//! // Prices from 3.2 to 487, onto a plot 400 pixels tall (y down).
//! let y = Linear::new((3.2, 487.0), (400.0, 0.0)).nice(5.0);
//! assert_eq!(y.domain(), (0.0, 500.0));
//! assert_eq!(y.map(250.0), 200.0);
//!
//! let mut ticks = Vec::new();
//! y.ticks(5.0, &mut ticks);
//! assert_eq!(ticks, [0.0, 100.0, 200.0, 300.0, 400.0, 500.0]);
//!
//! let format = y.tick_format(5.0, NumberFormat::fixed().currency("$"));
//! assert_eq!(format.format(300.0), "$300");
//! ```

mod format;
mod scale;
mod series;
mod shape;
mod ticks;
#[cfg(feature = "time")]
mod time;
mod zoom;

#[cfg(feature = "time")]
pub use jiff;
#[cfg(feature = "time")]
pub use time::{Interval, Time, TimeFormat};

pub use format::NumberFormat;
pub use scale::{Linear, Log, LogLabels, LogStep, Pow, Scale};
pub use series::{
    PrefixMaximum, Series, SeriesSampler, upper_envelope,
};
pub use shape::{AreaPoint, Curve, Lines};
pub use ticks::{nice, tick_increment, tick_step, ticks};
pub use zoom::{
    Ceiling, PriceCeiling, ZoomPath, ZoomView, fit_ceiling,
    fit_price_ceiling,
};
