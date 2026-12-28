// Motion Canvas's radius/area signal example, as `radius_area.rs`.
// Only radius is animated: what is calculated from it follows it.

const SCALE = 100;
const RED = rgb(225, 50, 56);
const INK = rgb(36, 36, 36);
// Rust's FRAC_PI_3. PI() / 3 rounds to one step below it.
const TIP_ANGLE = 1.0471975511965979;

let scene = scene();
let radius = signal(3);
let area = PI() * radius * radius;
// Tabular figures keep changing digits from jittering their neighbours.
let label = text_style().font_size(32).align("center").tabular_numbers(true);

scene.add(circle(radius * SCALE).fill(RED));

let tip = rounded_triangle(24, TIP_ANGLE, 2);
scene.add(
    line([0, 0], [radius * SCALE, 0])
        .line_dash([20, 20])
        .start_tip(tip)
        .end_tip(tip)
        .end_offset(8)
        .stroke(INK, 8)
);

// Labels are top-anchored with a 20px inset. Negative y moves downward.
scene.add(
    text(fmt("r = {:.2}", radius))
        .style(label)
        .position([radius * SCALE / 2, -20])
        .fill(INK)
);
scene.add(
    text(fmt("A = {:.2}", area))
        .style(label)
        .position([0, -radius * SCALE - 20])
        .fill(RED)
);

// Motion Canvas's default signal tween easing is cubic in/out.
scene.defaults(s(2), ease::cubic::ease_in_out);
scene.compile([radius.to(4), wait(ms(100)), radius.to(3), wait(s(1))]);
