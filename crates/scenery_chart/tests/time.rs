//! Expectations from d3-scale 4.0.3 and d3-time 3.1, run in Node.
#![cfg(feature = "time")]
use scenery_chart::{Interval, Scale, Time, TimeFormat};

#[test]
fn a_tiny_tick_count_can_leave_no_calendar_boundary_in_the_domain() {
    // d3.scaleUtc([new Date('2024-01-01'), new Date('2025-01-01')]).ticks(1e-9).
    let scale =
        Time::new((1704067200000.0, 1735689600000.0), (0.0, 1.0));
    let mut ticks = vec![1.0];
    scale.ticks(1e-9, &mut ticks);
    assert!(ticks.is_empty());
}

fn check(
    domain: (f64, f64),
    count: f64,
    expected: &[f64],
    labels: &[&str],
    nice: (f64, f64),
) {
    for reverse in [false, true] {
        let domain = if reverse {
            (domain.1, domain.0)
        } else {
            domain
        };
        let scale = Time::new(domain, (10.0, 110.0));
        let mut ticks = vec![f64::NAN];
        scale.ticks(count, &mut ticks);
        let mut expected = expected.to_vec();
        let mut labels = labels.to_vec();
        if reverse {
            expected.reverse();
            labels.reverse();
        }
        assert_eq!(
            ticks, expected,
            "domain {domain:?}, count {count}"
        );
        // Ticking at the interval that count takes gives the same ticks.
        let interval =
            scale.tick_step(count).expect("the domain has ticks");
        let mut every = Vec::new();
        scale.ticks_every(&interval, &mut every);
        assert_eq!(every, ticks, "{interval:?} over {domain:?}");
        let mut actual = vec!["stale".to_owned()];
        scale.tick_labels(
            count,
            &scale.default_format(),
            &ticks,
            &mut actual,
        );
        assert_eq!(
            actual, labels,
            "domain {domain:?}, count {count}"
        );
        let nice = if reverse { (nice.1, nice.0) } else { nice };
        assert_eq!(scale.nice(count).domain(), nice);
        assert_eq!(scale.nice(count).nice(count), scale.nice(count));
        assert_eq!(scale.with_range((0.0, 1.0)).range(), (0.0, 1.0));
        if domain.0 != domain.1 {
            assert_eq!(scale.map(domain.0), 10.0);
            assert_eq!(scale.map(domain.1), 110.0);
            let middle = domain.0 / 2.0 + domain.1 / 2.0;
            assert!(
                (scale.invert(scale.map(middle)) - middle).abs()
                    < 0.001
            );
        }
    }
}

#[test]
fn invalid_domains_and_counts_clear_the_ticks() {
    for domain in
        [(f64::NAN, 0.0), (0.0, f64::INFINITY), (-1e18, 0.0)]
    {
        let scale = Time::new(domain, (0.0, 1.0));
        let mut ticks = vec![1.0];
        scale.ticks(5.0, &mut ticks);
        assert!(ticks.is_empty());
    }
    let scale = Time::new((0.0, 1.0), (0.0, 1.0));
    for count in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let mut ticks = vec![1.0];
        scale.ticks(count, &mut ticks);
        assert!(ticks.is_empty());
        assert_eq!(scale.nice(count), scale);
    }
    assert!(TimeFormat::default().format(f64::NAN).is_empty());
    assert!(TimeFormat::new("%?").is_err());
}

#[test]
fn custom_date_labels_include_context() {
    // d3.utcFormat("%b %Y") and d3.utcFormat("%d %b") on 2007-03-14.
    let ts: scenery_chart::jiff::Timestamp =
        "2007-03-14T00:00:00Z".parse().unwrap();
    let value = ts.as_millisecond() as f64;
    assert_eq!(
        TimeFormat::new("%b %Y").unwrap().format(value),
        "Mar 2007"
    );
    assert_eq!(
        TimeFormat::new("%d %b").unwrap().format(value),
        "14 Mar"
    );
}
// s = scaleUtc([new Date(a), new Date(b)], [10, 110]);
// s.ticks(count), ticks.map(s.tickFormat(count)), s.nice(count).domain().
#[test]
fn utc_ticks_labels_and_nice_match_d3() {
    check(
        (0.0, 25.0),
        5.0,
        &[0.0, 5.0, 10.0, 15.0, 20.0, 25.0],
        &["1970", ".005", ".010", ".015", ".020", ".025"],
        (0.0, 25.0),
    );
    check(
        (0.0, 5000.0),
        5.0,
        &[0.0, 1000.0, 2000.0, 3000.0, 4000.0, 5000.0],
        &["1970", ":01", ":02", ":03", ":04", ":05"],
        (0.0, 5000.0),
    );
    check(
        (0.0, 60000.0),
        4.0,
        &[0.0, 15000.0, 30000.0, 45000.0, 60000.0],
        &["1970", ":15", ":30", ":45", "12:01"],
        (0.0, 60000.0),
    );
    check(
        (0.0, 300000.0),
        5.0,
        &[0.0, 60000.0, 120000.0, 180000.0, 240000.0, 300000.0],
        &["1970", "12:01", "12:02", "12:03", "12:04", "12:05"],
        (0.0, 300000.0),
    );
    check(
        (0.0, 3600000.0),
        4.0,
        &[0.0, 900000.0, 1800000.0, 2700000.0, 3600000.0],
        &["1970", "12:15", "12:30", "12:45", "01 AM"],
        (0.0, 3600000.0),
    );
    check(
        (0.0, 10800000.0),
        3.0,
        &[0.0, 3600000.0, 7200000.0, 10800000.0],
        &["1970", "01 AM", "02 AM", "03 AM"],
        (0.0, 10800000.0),
    );
    check(
        (0.0, 86400000.0),
        4.0,
        &[0.0, 21600000.0, 43200000.0, 64800000.0, 86400000.0],
        &["1970", "06 AM", "12 PM", "06 PM", "Fri 02"],
        (0.0, 86400000.0),
    );
    check(
        (0.0, 259200000.0),
        3.0,
        &[0.0, 86400000.0, 172800000.0, 259200000.0],
        &["1970", "Fri 02", "Sat 03", "Jan 04"],
        (0.0, 259200000.0),
    );
    check(
        (0.0, 864000000.0),
        5.0,
        &[
            0.0,
            172800000.0,
            345600000.0,
            518400000.0,
            691200000.0,
            864000000.0,
        ],
        &["1970", "Sat 03", "Mon 05", "Wed 07", "Fri 09", "Jan 11"],
        (0.0, 864000000.0),
    );
    check(
        (1706486400000.0, 1707177600000.0),
        4.0,
        &[
            1706572800000.0,
            1706745600000.0,
            1706918400000.0,
            1707091200000.0,
        ],
        &["Tue 30", "February", "Sat 03", "Mon 05"],
        (1706400000000.0, 1707264000000.0),
    );
    check(
        (1707523200000.0, 1713571200000.0),
        3.0,
        &[1709251200000.0, 1711929600000.0],
        &["March", "April"],
        (1706745600000.0, 1714521600000.0),
    );
    check(
        (1704067200000.0, 1735689600000.0),
        4.0,
        &[
            1704067200000.0,
            1711929600000.0,
            1719792000000.0,
            1727740800000.0,
            1735689600000.0,
        ],
        &["2024", "April", "July", "October", "2025"],
        (1704067200000.0, 1735689600000.0),
    );
    check(
        (665366400000.0, 1935360000000.0),
        4.0,
        &[
            946684800000.0,
            1262304000000.0,
            1577836800000.0,
            1893456000000.0,
        ],
        &["2000", "2010", "2020", "2030"],
        (631152000000.0, 2208988800000.0),
    );
    check(
        (-1036800000.0, 777600000.0),
        3.0,
        &[-950400000.0, -345600000.0, 259200000.0],
        &["Dec 21", "Dec 28", "Jan 04"],
        (-1555200000.0, 864000000.0),
    );
    check(
        (1709987400000.0, 1710038400000.0),
        4.0,
        &[
            1709996400000.0,
            1710007200000.0,
            1710018000000.0,
            1710028800000.0,
        ],
        &["03 PM", "06 PM", "09 PM", "Mar 10"],
        (1709985600000.0, 1710039600000.0),
    );
    check((100.0, 100.0), 10.0, &[100.0], &[".100"], (100.0, 100.0));
    check(
        (0.0, 1.0),
        10.0,
        &[0.0, 1.0],
        &["1970", ".001"],
        (0.0, 1.0),
    );
}

#[test]
fn intervals_step_by_calendar_units_over_any_domain() {
    // 2024-01-01 to 2025-01-01, a leap year.
    let year =
        Time::new((1704067200000.0, 1735689600000.0), (0.0, 1.0));
    let count = |interval: Interval| {
        let mut ticks = Vec::new();
        year.ticks_every(&interval, &mut ticks);
        ticks.len()
    };
    assert_eq!(count(Interval::months(1)), 13);
    assert_eq!(count(Interval::months(3)), 5);
    assert_eq!(count(Interval::years(1)), 2);
    assert_eq!(count(Interval::days(1)), 367);
    // 2024 began on a Monday: its first Sunday was the 7th, its last the
    // 29th of December.
    assert_eq!(count(Interval::weeks(1)), 52);
    let mut ticks = Vec::new();
    year.ticks_every(&Interval::weeks(1), &mut ticks);
    assert_eq!(ticks[0], 1704585600000.0);
    // Too fine for the domain: nothing, rather than millions of ticks.
    assert_eq!(count(Interval::seconds(1)), 0);
}
