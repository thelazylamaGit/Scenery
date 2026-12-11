//! D3 interpolateZoom fixtures generated in Node.
use kurbo::Point;
use scenery_chart::{
    Series, ZoomPath, ZoomView, fit_ceiling, fit_price_ceiling,
};

#[test]
fn fitted_price_ceilings_match_the_supplied_scene() {
    // nvidia-stock/src/charts/motion.ts zoomPath, run in Node; from [0,20] to [4,8].
    let points =
        [(0.0, 10.0), (10.0, 30.0), (20.0, 20.0)].map(Point::from);
    let series = Series::new(&points);
    let path = ZoomPath::new((0.0, 20.0), (4.0, 8.0));
    let ceiling = fit_price_ceiling(&series, &path, 0.13).unwrap();
    for (progress, expected) in
        [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().zip([
            33.9,
            32.66934538540969,
            31.50184531497484,
            30.406647829066436,
            29.379999999999995,
        ])
    {
        close(ceiling.at(progress), expected);
    }
    assert_eq!(ceiling.at(-1.0), ceiling.at(0.0));
    assert_eq!(ceiling.at(2.0), ceiling.at(1.0));
    assert!(
        fit_price_ceiling(&Series::new(&[]), &path, 0.13).is_none()
    );
    let negative = [Point::new(0.0, -1.0), Point::new(20.0, -1.0)];
    assert!(
        fit_price_ceiling(&Series::new(&negative), &path, 0.13)
            .is_none()
    );
    // Same call over a pan from [0,1] to [19,20], crossing a taller peak.
    let points =
        [(0.0, 2.0), (10.0, 100.0), (20.0, 3.0)].map(Point::from);
    let path = ZoomPath::new((0.0, 1.0), (19.0, 20.0));
    let ceiling =
        fit_price_ceiling(&Series::new(&points), &path, 0.13)
            .unwrap();
    for (progress, expected) in
        [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().zip([
            13.334,
            68.20820680864483,
            118.9731548694513,
            70.76157469303375,
            14.351000000000003,
        ])
    {
        close(ceiling.at(progress), expected);
    }
}

type View = ((f64, f64), f64);

#[test]
fn zoom_descriptions_keep_their_storage_small() {
    assert!(std::mem::size_of::<ZoomPath>() <= 120);
    assert_eq!(
        std::mem::size_of::<scenery_chart::Ceiling>(),
        std::mem::size_of::<usize>()
    );
}

#[test]
fn a_long_pan_keeps_its_intermediate_views_finite() {
    let path = ZoomPath::view(
        ZoomView::new(Point::ORIGIN, 1.0),
        ZoomView::new((1e200, 0.0), 1.0),
    );
    for t in [0.0, 0.1, 0.5, 0.8, 1.0] {
        let ZoomView {
            center: centre,
            width,
        } = path.view_at(t);
        assert!(
            centre.x.is_finite()
                && centre.y.is_finite()
                && width.is_finite()
                && width > 0.0,
            "at {t}: {centre:?}, {width}"
        );
    }
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-8 * expected.abs().max(1.0),
        "{actual} != {expected}"
    );
}

fn check(from: View, to: View, expected: &[View]) {
    let from = ZoomView::new(from.0, from.1);
    let to = ZoomView::new(to.0, to.1);
    let path = ZoomPath::view(from, to);
    let reverse = ZoomPath::view(to, from);
    for (t, &(centre, width)) in
        [-0.1, 0.0, 0.25, 0.5, 0.75, 1.0, 1.1]
            .into_iter()
            .zip(expected)
    {
        let actual = path.view_at(t);
        close(actual.center.x, centre.0);
        close(actual.center.y, centre.1);
        close(actual.width, width);
        let back = reverse.view_at(1.0 - t);
        close(actual.center.x, back.center.x);
        close(actual.center.y, back.center.y);
        close(actual.width, back.width);
        let domain = path.at(t);
        close(domain.0, centre.0 - width / 2.0);
        close(domain.1, centre.0 + width / 2.0);
    }
    assert_eq!(path.view_at(0.0), from);
    assert_eq!(path.view_at(1.0), to);
}

#[test]
fn a_domain_zoom_and_a_view_zoom_share_the_same_path() {
    let domain = ZoomPath::new((-20.0, 180.0), (30.0, 70.0));
    let view = ZoomPath::view(
        ZoomView::new((80.0, 0.0), 200.0),
        ZoomView::new((50.0, 0.0), 40.0),
    );
    for index in 0..=100 {
        assert_eq!(
            domain.at(f64::from(index) / 100.0),
            view.at(f64::from(index) / 100.0)
        );
    }
}

#[test]
fn a_fitted_ceiling_anticipates_peaks_and_bounds_the_whole_path() {
    // Narrow spikes make checking only the sampled knots insufficient.
    let points = [
        (0.0, 2.0),
        (20.0, 2.0),
        (20.001, 90.0),
        (20.002, 2.0),
        (70.0, 3.0),
        (70.001, 120.0),
        (70.002, 3.0),
        (100.0, 3.0),
    ]
    .map(Point::from);
    let series = Series::new(&points);
    for (from, to) in [
        ((0.0, 100.0), (30.0, 40.0)),
        ((0.0, 1.0), (99.0, 100.0)),
        ((30.0, 40.0), (0.0, 100.0)),
    ] {
        let path = ZoomPath::new(from, to);
        let ceiling = fit_ceiling(&series, &path, 0.13).unwrap();
        let shared = ceiling.clone();
        for index in 0..=10_000 {
            let t = f64::from(index) / 10_000.0;
            let (_, high) = series.extent(path.at(t)).unwrap();
            assert!(
                ceiling.at(t) + 1e-9 >= high + high.abs() * 0.13,
                "progress {t}"
            );
            assert_eq!(ceiling.at(t), shared.at(t));
        }
        assert_eq!(ceiling.at(-1.0), ceiling.at(0.0));
        assert_eq!(ceiling.at(2.0), ceiling.at(1.0));
        assert!(ceiling.at(f64::NAN).is_nan());
    }
    let path = ZoomPath::new((0.0, 1.0), (99.0, 100.0));
    let ceiling = fit_ceiling(&series, &path, 0.0).unwrap();
    let before_peak =
        (1..1000).map(|i| f64::from(i) / 1000.0).find(|&t| {
            let (_, high) = series.extent(path.at(t)).unwrap();
            high < 80.0 && ceiling.at(t) > 80.0
        });
    assert!(
        before_peak.is_some(),
        "the ceiling should rise before the spike enters"
    );
}

#[test]
fn ceiling_handles_constant_negative_and_absent_data() {
    for value in [-10.0, 0.0, 10.0] {
        let points =
            [Point::new(0.0, value), Point::new(100.0, value)];
        let path = ZoomPath::new((0.0, 100.0), (20.0, 30.0));
        let ceiling =
            fit_ceiling(&Series::new(&points), &path, 0.1).unwrap();
        for t in [0.0, 0.3, 1.0] {
            close(ceiling.at(t), value + value.abs() * 0.1);
        }
    }
    let path = ZoomPath::new((0.0, 100.0), (20.0, 30.0));
    assert!(fit_ceiling(&Series::new(&[]), &path, 0.1).is_none());
    assert!(
        fit_ceiling(
            &Series::new(&[Point::new(1000.0, 1.0)]),
            &path,
            0.1
        )
        .is_none()
    );
    assert!(
        fit_ceiling(
            &Series::new(&[Point::new(0.0, f64::INFINITY)]),
            &path,
            0.1
        )
        .is_none()
    );
}

#[test]
#[should_panic(expected = "positive widths")]
fn a_zero_width_zoom_is_refused() {
    let _ = ZoomPath::new((1.0, 1.0), (0.0, 1.0));
}

#[test]
#[should_panic(expected = "positive widths")]
fn a_reversed_domain_is_refused() {
    let _ = ZoomPath::new((2.0, 1.0), (0.0, 1.0));
}

#[test]
#[should_panic(expected = "finite centres")]
fn a_nonfinite_view_is_refused() {
    let _ = ZoomPath::view(
        ZoomView::new((f64::NAN, 0.0), 1.0),
        ZoomView::new(Point::ORIGIN, 1.0),
    );
}

#[test]
#[should_panic(expected = "headroom must be finite and nonnegative")]
fn negative_headroom_is_refused() {
    let _ = fit_ceiling(
        &Series::new(&[]),
        &ZoomPath::new((0.0, 1.0), (0.0, 2.0)),
        -0.1,
    );
}

// i = d3.interpolateZoom(from, to); i(t).
#[test]
fn zoom_matches_d3() {
    check(
        ((50.0, 0.0), 100.0),
        ((50.0, 0.0), 20.0),
        &[
            ((50.0, 0.0), 117.4618943088019),
            ((50.0, 0.0), 100.0),
            ((50.0, 0.0), 66.8740304976422),
            ((50.0, 0.0), 44.721359549995796),
            ((50.0, 0.0), 29.90697562442441),
            ((50.0, 0.0), 20.0),
            ((50.0, 0.0), 17.026798450415694),
        ],
    );
    check(
        ((50.0, 0.0), 100.0),
        ((205.0, 0.0), 10.0),
        &[
            ((40.608284893372485, 0.0), 66.51448951868736),
            ((50.0, 0.0), 100.00000000000001),
            ((122.42339893024642, 0.0), 171.16121029450343),
            ((190.90909090909096, 0.0), 94.56293544687891),
            ((203.65239924350945, 0.0), 31.848405333319437),
            ((205.00000000000006, 0.0), 10.000000000000005),
            ((205.088602273411, 0.0), 6.275035943077633),
        ],
    );
    check(
        ((5.0, 0.0), 10.0),
        ((25.0, 0.0), 10.0),
        &[
            ((4.49792091940245, 0.0), 7.669767919533232),
            ((4.999999999999999, 0.0), 10.0),
            ((8.090169943749475, 0.0), 17.578879212707143),
            ((14.999999999999998, 0.0), 22.36067977499789),
            ((21.90983005625052, 0.0), 17.57887921270714),
            ((24.999999999999993, 0.0), 9.999999999999996),
            ((25.502079080597543, 0.0), 7.669767919533231),
        ],
    );
    check(
        ((0.0, 0.0), 1.0),
        ((0.0, 0.0), 1.0),
        &[
            ((0.0, 0.0), 1.0),
            ((0.0, 0.0), 1.0),
            ((0.0, 0.0), 1.0),
            ((0.0, 0.0), 1.0),
            ((0.0, 0.0), 1.0),
            ((0.0, 0.0), 1.0),
            ((0.0, 0.0), 1.0),
        ],
    );
    check(
        ((0.0, 0.0), 1.0),
        ((1e-8, 0.0), 2.0),
        &[
            ((-1e-9, 0.0), 0.9330329915368074),
            ((0.0, 0.0), 1.0),
            ((2.5e-9, 0.0), 1.189207115002721),
            ((5e-9, 0.0), std::f64::consts::SQRT_2),
            ((7.500000000000001e-9, 0.0), 1.6817928305074292),
            ((1e-8, 0.0), 2.0),
            ((1.1000000000000001e-8, 0.0), 2.1435469250725867),
        ],
    );
    check(
        ((1050000000000.0, 0.0), 100000000000.0),
        ((1050500000000.0, 0.0), 1000000000.0),
        &[
            ((1049244145970.7614, 0.0), 158466942632.83197),
            ((1050000000000.0, 0.0), 100000000000.00002),
            ((1050450042999.2067, 0.0), 31624832537.93793),
            ((1050495049504.9507, 0.0), 10000490136.013042),
            ((1050499549975.0475, 0.0), 3162356437.4226394),
            ((1050499999999.9999, 0.0), 999999999.9999998),
            ((1050500030095.0393, 0.0), 630951038.4205614),
        ],
    );
    check(
        ((0.0, 0.0), 800.0),
        ((0.0, 300.0), 200.0),
        &[
            ((0.0, -74.16476289239121), 823.0007060108603),
            ((0.0, 0.0), 800.0),
            ((0.0, 151.60174927835268), 653.2887868625113),
            ((0.0, 239.99999999999997), 466.4761515876241),
            ((0.0, 281.9948546224578), 310.3541914778488),
            ((0.0, 300.0), 200.00000000000006),
            ((0.0, 303.76313510868744), 167.03689086191474),
        ],
    );
    check(
        ((-400.0, 50.0), 400.0),
        ((250.0, -100.0), 60.0),
        &[
            (
                (-432.8777944440954, 57.58718333325278),
                270.78085000071474,
            ),
            ((-399.99999999999994, 49.99999999999999), 400.0),
            (
                (-141.69734032077747, -9.60830607982058),
                723.9521036668892,
            ),
            (
                (165.21739130434764, -80.43478260869563),
                475.27924335935575,
            ),
            (
                (240.4966303385611, -97.8069146935141),
                177.56906999116495,
            ),
            (
                (249.99999999999966, -99.99999999999994),
                59.99999999999997,
            ),
            (
                (250.70489800110897, -100.16266876948669),
                38.70350452465768,
            ),
        ],
    );
}

// i = d3.interpolateZoom.rho(rho)(from, to); i(t), from d3-interpolate 3.0.2.
#[test]
fn curvature_matches_d3_rho() {
    let cases = [
        (
            1.0,
            ((50.0, 0.0), 100.0),
            ((205.0, 0.0), 10.0),
            [
                ((141.1206852178761, 0.0), 100.0038028677985),
                ((190.90909090909088, 0.0), 54.64006945532412),
                ((202.82009685174484, 0.0), 23.924162135935244),
            ],
        ),
        (
            1.0,
            ((0.0, 0.0), 10.0),
            ((100.0, 30.0), 40.0),
            [
                (
                    (3.552186654712423, 1.0656559964137269),
                    22.95032663061099,
                ),
                (
                    (20.000000000000036, 6.000000000000011),
                    46.3033476111611,
                ),
                (
                    (62.92148464023034, 18.8764453920691),
                    59.890155079262435,
                ),
            ],
        ),
        (
            0.5,
            ((50.0, 0.0), 100.0),
            ((205.0, 0.0), 10.0),
            [
                ((155.528109609382, 0.0), 59.88413568930006),
                ((190.90909090909082, 0.0), 33.527542027118024),
                ((201.7627602123431, 0.0), 18.370395093821205),
            ],
        ),
        (
            0.5,
            ((0.0, 0.0), 10.0),
            ((100.0, 30.0), 40.0),
            [
                (
                    (6.142312149318783, 1.8426936447956348),
                    15.21213212723652,
                ),
                (
                    (20.000000000000004, 6.000000000000001),
                    22.56102834535697,
                ),
                (
                    (48.84994565090958, 14.654983695272875),
                    31.669726568682595,
                ),
            ],
        ),
    ];
    for (rho, from, to, expected) in cases {
        let path = ZoomPath::view(
            ZoomView::new(from.0, from.1),
            ZoomView::new(to.0, to.1),
        )
        .curvature(rho);
        for (t, (centre, width)) in
            [0.25, 0.5, 0.75].into_iter().zip(expected)
        {
            let view = path.view_at(t);
            close(view.center.x, centre.0);
            close(view.center.y, centre.1);
            close(view.width, width);
        }
    }
}

#[test]
fn without_curvature_the_view_zooms_about_the_point_both_views_share()
{
    // 0..10 to 90..110: the width doubles, and x = -90 sits nine widths
    // left of the view at both ends.
    let path =
        ZoomPath::new((0.0, 10.0), (90.0, 110.0)).curvature(0.0);
    for t in [0.25, 0.5, 0.75] {
        let (left, right) = path.at(t);
        let width = right - left;
        close(width, 10.0 * 2f64.powf(t));
        close((-90.0 - left) / width, -9.0);
    }
}

#[test]
fn a_direct_zoom_into_the_start_keeps_its_left_edge_still() {
    let path =
        ZoomPath::new((0.0, 100.0), (0.0, 20.0)).curvature(0.0);
    let mut previous = 100.0;
    for index in 1..100 {
        let (left, right) = path.at(f64::from(index) / 100.0);
        assert!(left.abs() < 1e-9, "left edge moved to {left}");
        assert!(
            right < previous,
            "right edge turned back at {right}"
        );
        previous = right;
    }
}

#[test]
fn a_zoom_keeps_its_ends_and_a_shared_edge_exactly() {
    // Millisecond timestamps, where a centre and width lose the edge's
    // last bits: 2025-01-01 to 2025-12-01, into the first quarter.
    let (start, end, april) = (
        1_735_689_600_000.0,
        1_764_547_200_000.0,
        1_743_465_600_000.0,
    );
    for path in [
        ZoomPath::new((start, end), (start, april)),
        ZoomPath::new((start, end), (start, april)).curvature(0.0),
    ] {
        assert_eq!(path.at(0.0), (start, end));
        assert_eq!(path.at(1.0), (start, april));
    }
    let direct =
        ZoomPath::new((start, end), (start, april)).curvature(0.0);
    for index in 1..100 {
        assert_eq!(direct.at(f64::from(index) / 100.0).0, start);
    }
}

#[test]
fn a_bounded_zoom_into_the_start_keeps_its_left_edge_still() {
    // Every curved path from 0..100 to 0..20 pulls back past 0.
    let path =
        ZoomPath::new((0.0, 100.0), (0.0, 20.0)).within((0.0, 100.0));
    for index in 1..100 {
        let (left, _) = path.at(f64::from(index) / 100.0);
        assert!(left.abs() < 1e-9, "left edge moved to {left}");
    }
}

/// The smallest left and largest right edge of `path`, sampled.
fn sampled_extent(path: &ZoomPath) -> (f64, f64) {
    (0..=1000)
        .map(|index| path.at(f64::from(index) / 1000.0))
        .fold(
            (f64::INFINITY, f64::NEG_INFINITY),
            |(left, right), (l, r)| (left.min(l), right.max(r)),
        )
}

#[test]
fn a_bounded_pan_keeps_as_much_curvature_as_fits() {
    // Any curvature above about 0.9 pulls back past 0..100.
    let free = ZoomPath::new((0.0, 10.0), (90.0, 100.0));
    let bounded = free.within((0.0, 100.0));
    let (left, right) = sampled_extent(&free);
    assert!(left < -10.0 && right > 110.0);
    let (left, right) = sampled_extent(&bounded);
    assert!(
        left >= -1e-6 && right <= 100.0 + 1e-6,
        "{left}..{right}"
    );
    let width = |path: ZoomPath| {
        let (left, right) = path.at(0.5);
        right - left
    };
    assert!(width(bounded) > width(free.curvature(0.8)));
    assert!(width(bounded) < width(free.curvature(1.0)));
}

#[test]
fn a_zoom_out_from_the_edge_of_its_bounds_moves_directly() {
    // Every arc out of a detail that shares an edge with the data
    // pulls back past that edge, however little it curves.
    let data = (0.0, 365.0);
    let free = ZoomPath::new((0.0, 90.0), data);
    assert!(sampled_extent(&free).0 < -1.0);
    assert_eq!(free.within(data), free.curvature(0.0));
}

#[test]
fn a_zoom_inside_its_bounds_keeps_its_curvature() {
    let path = ZoomPath::new((40.0, 60.0), (45.0, 55.0));
    assert_eq!(path.within((0.0, 100.0)), path);
}

#[test]
#[should_panic(
    expected = "zoom curvature must be finite and nonnegative"
)]
fn a_negative_curvature_is_refused() {
    let _ = ZoomPath::new((0.0, 1.0), (0.0, 2.0)).curvature(-1.0);
}
