module static;

// What Scenery adds to Rhai, for editors. Made from the list of functions in
// `scenery_script`, so don't edit it: change the list, then run
// `UPDATE_DEFINITIONS=1 cargo test -p scenery_script_rhai --test definitions`.

/// A number.
type Number = int | float;

/// A point, as `[x, y]`.
type Point = [Number];

/// A colour, as `rgb(225, 50, 56)`.
type Color = ...;

/// A number, a signal or property that is one, or a calculation from them, as `radius * 2`.
type NumberExpr = Number | NumberSignal | NumberProperty;

/// A point, a signal or property that is one, or a calculation from them, as `[radius, 0]`.
type PointExpr = [NumberExpr] | PointSignal | PointProperty;

/// A colour, a signal or property that is one, or a calculation from them, as `lerp(RED, BLUE, t)`.
type ColorExpr = Color | ColorSignal | ColorProperty;

/// A text, a signal or property that is one, or what `fmt` gives.
type StringExpr = String | StringSignal | StringProperty;

/// `true` or `false`, a signal that is one, or a comparison, as `radius > 4`.
type BoolExpr = bool | BoolSignal;

/// A value of any type, a signal or property, or a calculation from them.
type Expr = NumberExpr | PointExpr | ColorExpr | StringExpr | BoolExpr;

/// What can be printed: not a signal, a property or a calculation from them, as those change.
type Printable = Number | bool | String | [?];

/// A number to animate with `to`, as `signal(3)`.
type NumberSignal = ...;

/// A point to animate with `to`, as `signal([0, 50])`.
type PointSignal = ...;

/// A colour to animate with `to`, as `signal(RED)`.
type ColorSignal = ...;

/// A text to change with `to`, as `signal("a")`.
type StringSignal = ...;

/// A bool to change with `to`, as `signal(true)`.
type BoolSignal = ...;

/// A number of an object in the scene, to animate with `to`, as `dot.radius`.
type NumberProperty = ...;

/// A point of an object in the scene, to animate with `to`, as `dot.position`. So can its `x` and `y` be.
type PointProperty = ...;

/// A colour of an object in the scene, to animate with `to`, as `dot.fill`.
type ColorProperty = ...;

/// A text of an object in the scene, to change with `to`, as `label.content`.
type StringProperty = ...;

/// A change, or several, as `radius.to(4)` or `chain([..])`.
type Animation = ...;

/// How long something takes, as `s(2)` or `ms(100)`.
type Duration = ...;

/// The curve a change follows, as `ease::linear`.
type Ease = ...;

/// The spring a change follows, as `Spring::timed(ms(500))` or `presets::SNAPPY`.
type Spring = ...;

/// A function of the script, as `|x| x * 2`.
type Function = ...;

/// An object to draw: a circle, line or text.
type Object = Circle | Line | Text;

/// The scene, to add objects to.
type Scene = ...;

/// A circle.
type Circle = ...;

/// The distance from its centre to its edge.
fn get radius(object: Circle) -> NumberProperty;

/// The colour inside.
fn get fill(object: Circle) -> ColorProperty;

/// Where the object is, with y up.
fn get position(object: Circle) -> PointProperty;

/// How large the object is; 1 is its own size.
fn get scale(object: Circle) -> NumberProperty;

/// How far the object is turned, in radians counterclockwise.
fn get rotation(object: Circle) -> NumberProperty;

/// How visible the object is, from 0 to 1.
fn get opacity(object: Circle) -> NumberProperty;

/// The outline's colour.
fn get stroke_color(object: Circle) -> ColorProperty;

/// The outline's width.
fn get stroke_width(object: Circle) -> NumberProperty;

/// A straight line.
type Line = ...;

/// Where the line starts, from its position.
fn get start(object: Line) -> PointProperty;

/// Where the line ends, from its position.
fn get end(object: Line) -> PointProperty;

/// How far before its end the line stops.
fn get end_offset(object: Line) -> NumberProperty;

/// How much of the line is drawn, from 0 to 1.
fn get reveal(object: Line) -> NumberProperty;

/// Where the object is, with y up.
fn get position(object: Line) -> PointProperty;

/// How large the object is; 1 is its own size.
fn get scale(object: Line) -> NumberProperty;

/// How far the object is turned, in radians counterclockwise.
fn get rotation(object: Line) -> NumberProperty;

/// How visible the object is, from 0 to 1.
fn get opacity(object: Line) -> NumberProperty;

/// The outline's colour.
fn get stroke_color(object: Line) -> ColorProperty;

/// The outline's width.
fn get stroke_width(object: Line) -> NumberProperty;

/// A text that is drawn.
type Text = ...;

/// What it says. It changes at the end of an animation.
fn get content(object: Text) -> StringProperty;

/// The text's size.
fn get font_size(object: Text) -> NumberProperty;

/// The text's colour.
fn get fill(object: Text) -> ColorProperty;

/// Where the object is, with y up.
fn get position(object: Text) -> PointProperty;

/// How large the object is; 1 is its own size.
fn get scale(object: Text) -> NumberProperty;

/// How far the object is turned, in radians counterclockwise.
fn get rotation(object: Text) -> NumberProperty;

/// How visible the object is, from 0 to 1.
fn get opacity(object: Text) -> NumberProperty;

/// The outline's colour.
fn get stroke_color(object: Text) -> ColorProperty;

/// The outline's width.
fn get stroke_width(object: Text) -> NumberProperty;

/// Settings for texts to share.
type TextStyle = ...;

/// What a line can have at its ends.
type Tip = ...;

/// The x of a point.
fn get x(point: PointProperty) -> NumberProperty;

/// The x of a point.
fn get x(point: PointExpr) -> NumberExpr;

/// The y of a point.
fn get y(point: PointProperty) -> NumberProperty;

/// The y of a point.
fn get y(point: PointExpr) -> NumberExpr;

/// The scene to add objects to. A script makes one.
fn scene() -> Scene;

/// Set the duration and ease of every change that doesn't set its own.
fn defaults(scene: Scene, duration: Duration, ease: Ease) -> ();

/// Finish the scene with its animations, which run one after another. The last thing a script does.
fn compile(scene: Scene, animations: [Animation]) -> ();

/// A value to animate with `to`, starting at `initial`. What is calculated from it follows it.
fn signal(initial: Number) -> NumberSignal;

/// A value to animate with `to`, starting at `initial`. What is calculated from it follows it.
fn signal(initial: Point) -> PointSignal;

/// A value to animate with `to`, starting at `initial`. What is calculated from it follows it.
fn signal(initial: Color) -> ColorSignal;

/// A value to animate with `to`, starting at `initial`. What is calculated from it follows it.
fn signal(initial: String) -> StringSignal;

/// A value to animate with `to`, starting at `initial`. What is calculated from it follows it.
fn signal(initial: bool) -> BoolSignal;

/// What `function` makes of `value`. It is called once, with the expression itself.
fn map(value: Expr, function: Function) -> ?;

/// A circle, centred on its position.
fn circle(radius: NumberExpr) -> Circle;

/// A straight line between two points. Give it a stroke.
fn line(start: PointExpr, end: PointExpr) -> Line;

/// Text, with its top at its position.
fn text(content: StringExpr) -> Text;

/// Settings for texts to share through `style`.
fn text_style() -> TextStyle;

/// An arrowhead for a line's end, `size` long, opening at `angle` radians, with corners rounded by `radius`.
fn rounded_triangle(size: Number, angle: Number, radius: Number) -> Tip;

/// A colour from its red, green and blue, each a whole number from 0 to 255.
fn rgb(red: Number, green: Number, blue: Number) -> Color;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: Circle, name: String) -> ?;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: Line, name: String) -> ?;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: Text, name: String) -> ?;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: PointProperty, name: String) -> NumberProperty;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: PointExpr, name: String) -> NumberExpr;

/// Set where the object is, with y up.
fn position(object: Circle, position: PointExpr) -> Circle;

/// Set where the object is, with y up.
fn position(object: Line, position: PointExpr) -> Line;

/// Set where the object is, with y up.
fn position(object: Text, position: PointExpr) -> Text;

/// Set how large the object is; 1 is its own size.
fn scale(object: Circle, scale: NumberExpr) -> Circle;

/// Set how large the object is; 1 is its own size.
fn scale(object: Line, scale: NumberExpr) -> Line;

/// Set how large the object is; 1 is its own size.
fn scale(object: Text, scale: NumberExpr) -> Text;

/// Set how far the object is turned, in radians counterclockwise.
fn rotation(object: Circle, rotation: NumberExpr) -> Circle;

/// Set how far the object is turned, in radians counterclockwise.
fn rotation(object: Line, rotation: NumberExpr) -> Line;

/// Set how far the object is turned, in radians counterclockwise.
fn rotation(object: Text, rotation: NumberExpr) -> Text;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: Circle, opacity: NumberExpr) -> Circle;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: Line, opacity: NumberExpr) -> Line;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: Text, opacity: NumberExpr) -> Text;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: TextStyle, opacity: NumberExpr) -> TextStyle;

/// Set the colour inside.
fn fill(object: Circle, fill: ColorExpr) -> Circle;

/// Set the colour inside.
fn fill(object: Text, fill: ColorExpr) -> Text;

/// Set the colour inside.
fn fill(object: TextStyle, fill: ColorExpr) -> TextStyle;

/// Set how much of a line is drawn, from 0 to 1.
fn reveal(object: Line, reveal: NumberExpr) -> Line;

/// Set how far before its end a line stops.
fn end_offset(object: Line, end_offset: NumberExpr) -> Line;

/// Set the text's size.
fn font_size(object: Text, font_size: NumberExpr) -> Text;

/// Set the text's size.
fn font_size(object: TextStyle, font_size: NumberExpr) -> TextStyle;

/// Set whether every digit is as wide, so that changing numbers don't shake.
fn tabular_numbers(object: Text, tabular_numbers: BoolExpr) -> Text;

/// Set whether every digit is as wide, so that changing numbers don't shake.
fn tabular_numbers(object: TextStyle, tabular_numbers: BoolExpr) -> TextStyle;

/// Set the outline's colour and width.
fn stroke(object: Circle, color: ColorExpr, width: NumberExpr) -> Circle;

/// Set the outline's colour and width.
fn stroke(object: Line, color: ColorExpr, width: NumberExpr) -> Line;

/// Set the outline's colour and width.
fn stroke(object: Text, color: ColorExpr, width: NumberExpr) -> Text;

/// Set the lengths of the dashes and gaps, in turn.
fn line_dash(object: Line, lengths: [Number]) -> Line;

/// Draw a tip at the line's start.
fn start_tip(object: Line, tip: Tip) -> Line;

/// Draw a tip at the line's end.
fn end_tip(object: Line, tip: Tip) -> Line;

/// Set which side of the text its position is on: "left", "center" or "right".
fn align(object: Text, side: String) -> Text;

/// Set which side of the text its position is on: "left", "center" or "right".
fn align(object: TextStyle, side: String) -> TextStyle;

/// Set everything set on a style. What is set later wins.
fn style(object: Text, style: TextStyle) -> Text;

/// This many seconds.
fn s(seconds: Number) -> Duration;

/// This many milliseconds.
fn ms(milliseconds: Number) -> Duration;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: NumberSignal, value: Number) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: PointSignal, value: Point) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: ColorSignal, value: Color) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: StringSignal, value: String) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: BoolSignal, value: bool) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: NumberProperty, value: Number) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: PointProperty, value: Point) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: ColorProperty, value: Color) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: StringProperty, value: String) -> Animation;

/// Set how long an animation takes; for a group, how long each change inside takes unless it sets its own.
fn over(animation: Animation, duration: Duration) -> Animation;

/// Set the curve an animation follows.
fn ease(animation: Animation, ease: Ease) -> Animation;

/// Let an animation, or each change in a group, take over from an earlier one of the same signal or property that is still running, starting from the value it has reached.
fn interrupt(animation: Animation) -> Animation;

/// After an animation, return all it changes to how it was. Timing set after this is for the return.
fn back(animation: Animation) -> Animation;

/// Start an animation this much later.
fn delay(animation: Animation, duration: Duration) -> Animation;

/// A pause.
fn wait(duration: Duration) -> Animation;

/// Run animations one after another.
fn chain(animations: [Animation]) -> Animation;

/// Start animations together.
fn all(animations: [Animation]) -> Animation;

/// Start animations together. What comes next starts when the shortest ends, while the others finish.
fn any(animations: [Animation]) -> Animation;

/// Start animations `interval` apart.
fn flow(interval: Duration, animations: [Animation]) -> Animation;

/// Move with a spring, which decides how long an animation takes and the curve it follows.
fn spring(animation: Animation, spring: Spring) -> Animation;

/// Set how much a spring overshoots, from 0 for not at all to 1 for the most. Below 0, down to -1, it settles more slowly.
fn bounce(spring: Spring, bounce: Number) -> Spring;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, object: Circle) -> Circle;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, object: Line) -> Line;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, object: Text) -> Text;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, objects: [Object]) -> [Object];

/// The sine of an angle in radians.
fn sin(angle: NumberExpr) -> NumberExpr;

/// The cosine of an angle in radians.
fn cos(angle: NumberExpr) -> NumberExpr;

/// Whether both are true.
fn and(a: BoolExpr, b: BoolExpr) -> BoolExpr;

/// Whether either is true.
fn or(a: BoolExpr, b: BoolExpr) -> BoolExpr;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: BoolExpr, a: NumberExpr, b: NumberExpr) -> NumberExpr;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: BoolExpr, a: PointExpr, b: PointExpr) -> PointExpr;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: BoolExpr, a: ColorExpr, b: ColorExpr) -> ColorExpr;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: BoolExpr, a: StringExpr, b: StringExpr) -> StringExpr;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: BoolExpr, a: BoolExpr, b: BoolExpr) -> BoolExpr;

/// The number, point or colour `t` of the way from `a` to `b`.
fn lerp(a: NumberExpr, b: NumberExpr, t: NumberExpr) -> NumberExpr;

/// The number, point or colour `t` of the way from `a` to `b`.
fn lerp(a: PointExpr, b: PointExpr, t: NumberExpr) -> PointExpr;

/// The number, point or colour `t` of the way from `a` to `b`.
fn lerp(a: ColorExpr, b: ColorExpr, t: NumberExpr) -> ColorExpr;

/// A text with each number in place of a `{}`, or of a `{:.2}` for two decimals. Several numbers go in a list.
fn fmt(template: String, numbers: NumberExpr | [NumberExpr]) -> StringExpr;

/// Half a turn in radians, 3.14159...
fn PI() -> float;

/// The base of natural logarithms, 2.71828...
fn E() -> float;

/// Print a value to the terminal. One that changes is an error.
fn print(value: Printable) -> ();

/// Print a value to the terminal as code would write it.
fn debug(value: Printable) -> ();

/// The curves an animation can follow.
module ease {
    const linear: Ease;
    module sine {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module quad {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module cubic {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module quart {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module quint {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module expo {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module circ {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module back {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module elastic {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
    module bounce {
        const ease_in: Ease;
        const ease_out: Ease;
        const ease_in_out: Ease;
    }
}

/// Ready-made springs.
module presets {
    /// Doesn't overshoot.
    const SMOOTH: Spring;
    /// Overshoots slightly.
    const SNAPPY: Spring;
    /// Overshoots visibly.
    const BOUNCY: Spring;
}

/// Springs to move with.
module Spring {
    /// A spring that settles in exactly this long. It overshoots a little unless `bounce` is set.
    fn timed(duration: Duration) -> Spring;
    /// A spring as fast as its stiffness makes it, such as 158 to swing in half a second. It overshoots a little unless `bounce` is set.
    fn physical(stiffness: Number) -> Spring;
}

op +(NumberExpr, NumberExpr) -> NumberExpr;

op +(PointExpr, PointExpr) -> PointExpr;

op -(NumberExpr, NumberExpr) -> NumberExpr;

op -(PointExpr, PointExpr) -> PointExpr;

op *(NumberExpr, NumberExpr) -> NumberExpr;

op *(PointExpr, NumberExpr) -> PointExpr;

op *(NumberExpr, PointExpr) -> PointExpr;

op /(NumberExpr, NumberExpr) -> NumberExpr;

op /(PointExpr, NumberExpr) -> PointExpr;

op -(NumberExpr) -> NumberExpr;

op -(PointExpr) -> PointExpr;

op <(NumberExpr, NumberExpr) -> BoolExpr;

op <=(NumberExpr, NumberExpr) -> BoolExpr;

op >(NumberExpr, NumberExpr) -> BoolExpr;

op >=(NumberExpr, NumberExpr) -> BoolExpr;

op ==(NumberExpr, NumberExpr) -> BoolExpr;

op ==(BoolExpr, BoolExpr) -> BoolExpr;

op !=(NumberExpr, NumberExpr) -> BoolExpr;

op !=(BoolExpr, BoolExpr) -> BoolExpr;

op -(int) -> int;

op -(float) -> float;

op +(int, int) -> int;

op +(int, float) -> float;

op +(float, int) -> float;

op +(float, float) -> float;

op -(int, int) -> int;

op -(int, float) -> float;

op -(float, int) -> float;

op -(float, float) -> float;

op *(int, int) -> int;

op *(int, float) -> float;

op *(float, int) -> float;

op *(float, float) -> float;

op /(int, int) -> int;

op /(int, float) -> float;

op /(float, int) -> float;

op /(float, float) -> float;

op %(int, int) -> int;

op %(int, float) -> float;

op %(float, int) -> float;

op %(float, float) -> float;
