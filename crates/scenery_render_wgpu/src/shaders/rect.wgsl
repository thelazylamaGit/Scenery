// A box with one corner radius: rectangles, and circles and segments as
// boxes (see `instance.rs`). Geometry: `[x0, y0, x1, y1]`.

fn quad_rect(s: Shape) -> Quad {
    let half_stroke = s.stroke_width * 0.5;
    let low = min(s.geometry.xy, s.geometry.zw) - vec2(half_stroke);
    let high = max(s.geometry.xy, s.geometry.zw) + vec2(half_stroke);
    return Quad(low, vec2(high.x - low.x, 0.0), vec2(0.0, high.y - low.y));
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
