//! The bundled NVDA observations as chronological (Unix milliseconds, USD) points.

use std::sync::Arc;

use scenery_chart::jiff::{civil::Date, tz::Offset};
use scenery_motiongfx::canvas::Point;

/// Read the bundled history in ascending date order for use with `Series`.
pub fn prices() -> Arc<[Point]> {
    // This asset has quoted columns, day/month/year dates and grouped prices.
    let mut points: Vec<_> = include_str!("nvda.csv")
        .lines()
        .skip(1)
        .map(|line| {
            let mut columns = line.trim_matches('"').split("\",\"");
            let date = Date::strptime(
                "%d/%m/%Y",
                columns.next().expect("bundled date column"),
            )
            .expect("bundled date is valid");
            let time = Offset::UTC
                .to_timestamp(date.at(0, 0, 0, 0))
                .expect("bundled date is in range");
            let price = columns
                .next()
                .expect("bundled price column")
                .replace(',', "")
                .parse()
                .expect("bundled price is numeric");
            Point::new(time.as_millisecond() as f64, price)
        })
        .collect();
    points.sort_by(|a, b| a.x.total_cmp(&b.x));
    points.into()
}
