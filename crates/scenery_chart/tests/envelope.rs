use kurbo::Point;
use scenery_chart::{Domain, Series, upper_envelope};

#[test]
fn upper_bound_covers_crossing_lines_with_different_sampling_and_coverage()
 {
    let first = [Point::new(0.0, 10.0), Point::new(10.0, 0.0)];
    let second = [Point::new(2.0, 0.0), Point::new(20.0, 20.0)];
    let inputs = [Series::new(&first), Series::new(&second)];
    let points = upper_envelope(&inputs);
    let envelope = Series::new(&points);
    for step in 0..=200 {
        let x = f64::from(step) / 10.0;
        let bound = envelope.y_at(x).unwrap();
        for series in &inputs {
            let (start, end) = series.span().unwrap();
            if x >= start && x <= end {
                assert!(
                    bound + 1e-10 >= series.y_at(x).unwrap(),
                    "upper envelope missed data at {x}"
                );
            }
        }
    }
}

#[test]
fn upper_bound_preserves_duplicate_x_peaks_and_accepts_empty_series()
{
    let points = [
        Point::new(0.0, 1.0),
        Point::new(1.0, 2.0),
        Point::new(1.0, 10.0),
        Point::new(2.0, 1.0),
    ];
    let bound =
        upper_envelope(&[Series::new(&[]), Series::new(&points)]);
    assert_eq!(bound[1], Point::new(1.0, 10.0));
    assert!(upper_envelope(&[]).is_empty());
}

#[test]
fn named_domains_accept_numeric_ranges() {
    let domain = Domain::from(-10.0..20.0);
    assert_eq!(domain.start, -10.0);
    assert_eq!(domain.end, 20.0);
    assert_eq!(domain.span(), 30.0);
}

#[test]
#[should_panic(expected = "finite and increasing")]
fn reversed_domain_is_rejected() {
    let _ = Domain::new(10.0, 0.0);
}
