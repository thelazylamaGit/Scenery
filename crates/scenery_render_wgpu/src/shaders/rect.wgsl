// A box with one corner radius: rectangles, and circles and segments as
// boxes (see `instance.rs`). Geometry: `[x0, y0, x1, y1]`.

fn quad_rect(s: Shape) -> Quad {
    let half_stroke = s.stroke_width * 0.5;
    let low = min(s.geometry.xy, s.geometry.zw) - vec2(half_stroke);
    let high = max(s.geometry.xy, s.geometry.zw) + vec2(half_stroke);
    return Quad(low, vec2(high.x - low.x, 0.0), vec2(0.0, high.y - low.y));
}

// The distance to a box of `half` size with corners of `radius`, centred at
// the origin (negative inside), and the outline's normal nearest `p` (its
// sign doesn't matter to coverage).
struct BoxEdge {
    distance: f32,
    normal: vec2<f32>,
}

fn rounded_box(p: vec2<f32>, half: vec2<f32>, radius: f32) -> BoxEdge {
    let q = abs(p) - half + vec2(radius);
    let distance = length(max(q, vec2(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    var normal: vec2<f32>;
    if q.x > 0.0 && q.y > 0.0 {
        normal = normalize(q);
    } else if q.x > q.y {
        normal = vec2(1.0, 0.0);
    } else {
        normal = vec2(0.0, 1.0);
    }
    return BoxEdge(distance, normal);
}

fn coverage_rect(p: vec2<f32>, s: Shape, f: Footprint) -> Coverage {
    let centre = (s.geometry.xy + s.geometry.zw) * 0.5;
    let half = abs(s.geometry.zw - s.geometry.xy) * 0.5;
    let local = p - centre;
    let half_stroke = s.stroke_width * 0.5;
    // kurbo limits a radius to half the shorter side.
    let radius = min(s.radius, min(half.x, half.y));
    let x = vec2(1.0, 0.0);
    let y = vec2(0.0, 1.0);
    if radius > 0.0 {
        let outline = rounded_box(local, half, radius);
        let d = outline.distance;
        let n = outline.normal;
        // The band between the outline offset outwards and inwards.
        return Coverage(edge(d, n, f), edge(d - half_stroke, n, f) - edge(d + half_stroke, n, f));
    }
    let fill = box_coverage(local, half, f, x, y);
    let inner = box_coverage(local, half - vec2(half_stroke), f, x, y);
    var outer: f32;
    if s.corner == CORNER_ROUND {
        // A round join: the outline's offset has rounded corners.
        let offset = rounded_box(local, half + vec2(half_stroke), half_stroke);
        outer = edge(offset.distance, offset.normal, f);
    } else {
        outer = box_coverage(local, half + vec2(half_stroke), f, x, y);
    }
    return Coverage(fill, outer - inner);
}
