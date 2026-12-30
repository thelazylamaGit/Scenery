// A row of dots becomes a ring around a sun, and a moon starts to orbit it.
//
// Each dot moves by itself, so its own properties are animated. The moon
// follows a signal, as a circular path is calculated from an angle.

const WHITE = rgb(240, 240, 245);
const RED = rgb(225, 50, 56);
const BLUE = rgb(40, 110, 220);
const COUNT = 12;
const RING = 330;

let scene = scene();

// Once an object is in the scene, its properties can be animated and followed.
let sun = circle(0).fill(RED);
scene.add(sun);
let label = scene.add(
    text(fmt("{:.0}", sun.radius))
        .font_size(48)
        .align("center")
        .tabular_numbers(true)
        .position([0, 28])
        .fill(WHITE)
        .opacity(0)
);

let dots = [];
for i in 0..COUNT {
    let part = i / (COUNT - 1.0);
    dots.push(
        circle(22)
            .position([(part - 0.5) * 900, 0])
            .fill(lerp(BLUE, RED, part))
            .scale(0)
    );
}
scene.add(dots);

// The moon keeps its distance as the sun grows: it follows the sun's radius.
let turn = signal(0);
let distance = sun.radius + 70;
let moon = scene.add(
    circle(16)
        .position([cos(turn) * distance, sin(turn) * distance])
        .fill(WHITE)
        .opacity(0)
);

const POP = Spring::physical(1000).bounce(0.5);

// Functions build animations from any object.
fn hop(dot, height) {
    flow(ms(100),[
        dot.position.y.to(height).spring(global::POP),
        dot.position.y.to(-height).spring(global::POP).interrupt(),
        dot.position.y.to(0).spring(global::POP).interrupt(),
    ])
}

// The dots' places on the ring, clockwise from the left.
fn ring(i, count, radius) {
    let angle = PI() - 2 * PI() * i / count;
    [cos(angle) * radius, sin(angle) * radius]
}

let appear = dots.map(|dot| dot.scale.to(1).spring(Spring::physical(500).bounce(0.5)));
let wave = dots.map(|dot| hop(dot, 90));
let gather = [];
for i in 0..COUNT {
    gather.push(dots[i].position.to(ring(i, COUNT, RING)).spring(Spring::physical(150).bounce(0.6)));
}
let vanish = dots.map(|dot| dot.scale.to(0).over(ms(300)));

scene.defaults(ms(700), ease::cubic::ease_in_out);
scene.compile([
    flow(ms(50), appear),
    flow(ms(60), wave),
    // The sun starts to grow 800 ms in, while the last dots still move.
    any([flow(ms(20), gather), wait(ms(800))]),
    all([
        sun.radius.to(150).over(s(1)).ease(ease::back::ease_out),
        label.opacity.to(1),
        moon.opacity.to(1),
        turn.to(4 * PI()).over(s(5)).ease(ease::linear),
        chain([wait(s(2)), sun.radius.to(210), sun.radius.to(150)]),
    ]),
    all([
        flow(ms(30), vanish),
        moon.opacity.to(0),
        label.opacity.to(0),
        sun.radius.to(0).ease(ease::back::ease_in),
    ]),
    wait(ms(500)),
]);
