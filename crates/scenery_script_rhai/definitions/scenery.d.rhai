module static;

// What Scenery adds to Rhai, for editors. Made from the list of functions in
// `scenery_script`, so don't edit it: change the list, then run
// `UPDATE_DEFINITIONS=1 cargo test -p scenery_script_rhai --test definitions`.

/// A number, bool, text, point or colour, or a calculation that gives one.
type Value = Number | Bool | Text | Point | Color;

/// A number, or a calculation that gives one.
type Number = int | float | NumberSignal | NumberProperty;

/// `true`, `false` or a comparison.
type Bool = bool | BoolSignal;

/// A text, or what `fmt` gives.
type Text = String | TextSignal | TextProperty;

/// A point, as `[x, y]`, or a calculation that gives one.
type Point = [Number] | PointSignal | PointProperty;

/// A colour, as `rgb(225, 50, 56)`, or a calculation that gives one.
type Color = FixedColor | ColorSignal | ColorProperty;

/// A number that can't follow a signal or a property.
type FixedNumber = int | float;

/// A colour that doesn't follow a signal or a property.
type FixedColor = ...;

/// A number, or a list of them.
type Numbers = Number | [Number];

/// A number to animate with `to`, as `signal(3)`.
type NumberSignal = ...;

/// A bool to change with `to`, as `signal(true)`.
type BoolSignal = ...;

/// A text to change with `to`, as `signal("a")`.
type TextSignal = ...;

/// A point to animate with `to`, as `signal([0, 50])`.
type PointSignal = ...;

/// A colour to animate with `to`, as `signal(RED)`.
type ColorSignal = ...;

/// A number of an object in the scene, to animate with `to`, as `dot.radius`.
type NumberProperty = ...;

/// A text of an object in the scene, to change with `to`, as `label.content`.
type TextProperty = ...;

/// A point of an object in the scene, to animate with `to`, as `dot.position`. So can its `x` and `y` be.
type PointProperty = ...;

/// A colour of an object in the scene, to animate with `to`, as `dot.fill`.
type ColorProperty = ...;

/// A change, or several, as `radius.to(4)` or `chain([..])`.
type Animation = ...;

/// How long something takes, as `s(2)` or `ms(100)`.
type Duration = ...;

/// The curve a change follows, as `ease::linear`.
type Ease = ...;

/// A function of the script, as `|x| x * 2`.
type Function = ...;

/// An object to draw: a circle, line or text.
type Object = Circle | Line | TextObject;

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
type TextObject = ...;

/// What it says. It changes at the end of an animation.
fn get content(object: TextObject) -> TextProperty;

/// The text's size.
fn get font_size(object: TextObject) -> NumberProperty;

/// The text's colour.
fn get fill(object: TextObject) -> ColorProperty;

/// Where the object is, with y up.
fn get position(object: TextObject) -> PointProperty;

/// How large the object is; 1 is its own size.
fn get scale(object: TextObject) -> NumberProperty;

/// How far the object is turned, in radians counterclockwise.
fn get rotation(object: TextObject) -> NumberProperty;

/// How visible the object is, from 0 to 1.
fn get opacity(object: TextObject) -> NumberProperty;

/// The outline's colour.
fn get stroke_color(object: TextObject) -> ColorProperty;

/// The outline's width.
fn get stroke_width(object: TextObject) -> NumberProperty;

/// Settings for texts to share.
type TextStyle = ...;

/// What a line can have at its ends.
type Tip = ...;

/// The x of a point.
fn get x(point: PointProperty) -> NumberProperty;

/// The x of a point.
fn get x(point: Point) -> Number;

/// The y of a point.
fn get y(point: PointProperty) -> NumberProperty;

/// The y of a point.
fn get y(point: Point) -> Number;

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
fn signal(initial: Text) -> TextSignal;

/// A value to animate with `to`, starting at `initial`. What is calculated from it follows it.
fn signal(initial: Bool) -> BoolSignal;

/// What `function` makes of `value`. It is called once, with the expression itself.
fn map(value: Value, function: Function) -> ?;

/// A circle, centred on its position.
fn circle(radius: Number) -> Circle;

/// A straight line between two points. Give it a stroke.
fn line(start: Point, end: Point) -> Line;

/// Text, with its top at its position.
fn text(content: Text) -> TextObject;

/// Settings for texts to share through `style`.
fn text_style() -> TextStyle;

/// An arrowhead for a line's end, `size` long, opening at `angle` radians, with corners rounded by `radius`.
fn rounded_triangle(size: FixedNumber, angle: FixedNumber, radius: FixedNumber) -> Tip;

/// A colour from its red, green and blue, each a whole number from 0 to 255.
fn rgb(red: FixedNumber, green: FixedNumber, blue: FixedNumber) -> Color;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: Circle, name: String) -> ?;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: Line, name: String) -> ?;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: TextObject, name: String) -> ?;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: PointProperty, name: String) -> NumberProperty;

/// The property `name` of an object in the scene, or `x` or `y` of a point. An object's can be animated with `to`, and what is calculated from it follows it.
fn property(of: Point, name: String) -> Number;

/// Set where the object is, with y up.
fn position(object: Circle, position: Point) -> Circle;

/// Set where the object is, with y up.
fn position(object: Line, position: Point) -> Line;

/// Set where the object is, with y up.
fn position(object: TextObject, position: Point) -> TextObject;

/// Set how large the object is; 1 is its own size.
fn scale(object: Circle, scale: Number) -> Circle;

/// Set how large the object is; 1 is its own size.
fn scale(object: Line, scale: Number) -> Line;

/// Set how large the object is; 1 is its own size.
fn scale(object: TextObject, scale: Number) -> TextObject;

/// Set how far the object is turned, in radians counterclockwise.
fn rotation(object: Circle, rotation: Number) -> Circle;

/// Set how far the object is turned, in radians counterclockwise.
fn rotation(object: Line, rotation: Number) -> Line;

/// Set how far the object is turned, in radians counterclockwise.
fn rotation(object: TextObject, rotation: Number) -> TextObject;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: Circle, opacity: Number) -> Circle;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: Line, opacity: Number) -> Line;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: TextObject, opacity: Number) -> TextObject;

/// Set how visible the object is, from 0 to 1.
fn opacity(object: TextStyle, opacity: Number) -> TextStyle;

/// Set the colour inside.
fn fill(object: Circle, fill: Color) -> Circle;

/// Set the colour inside.
fn fill(object: TextObject, fill: Color) -> TextObject;

/// Set the colour inside.
fn fill(object: TextStyle, fill: Color) -> TextStyle;

/// Set how much of a line is drawn, from 0 to 1.
fn reveal(object: Line, reveal: Number) -> Line;

/// Set how far before its end a line stops.
fn end_offset(object: Line, end_offset: Number) -> Line;

/// Set the text's size.
fn font_size(object: TextObject, font_size: Number) -> TextObject;

/// Set the text's size.
fn font_size(object: TextStyle, font_size: Number) -> TextStyle;

/// Set whether every digit is as wide, so that changing numbers don't shake.
fn tabular_numbers(object: TextObject, tabular_numbers: Bool) -> TextObject;

/// Set whether every digit is as wide, so that changing numbers don't shake.
fn tabular_numbers(object: TextStyle, tabular_numbers: Bool) -> TextStyle;

/// Set the outline's colour and width.
fn stroke(object: Circle, color: Color, width: Number) -> Circle;

/// Set the outline's colour and width.
fn stroke(object: Line, color: Color, width: Number) -> Line;

/// Set the outline's colour and width.
fn stroke(object: TextObject, color: Color, width: Number) -> TextObject;

/// Set the lengths of the dashes and gaps, in turn.
fn line_dash(object: Line, lengths: [FixedNumber]) -> Line;

/// Draw a tip at the line's start.
fn start_tip(object: Line, tip: Tip) -> Line;

/// Draw a tip at the line's end.
fn end_tip(object: Line, tip: Tip) -> Line;

/// Set which side of the text its position is on: "left", "center" or "right".
fn align(object: TextObject, side: String) -> TextObject;

/// Set which side of the text its position is on: "left", "center" or "right".
fn align(object: TextStyle, side: String) -> TextStyle;

/// Set everything set on a style. What is set later wins.
fn style(object: TextObject, style: TextStyle) -> TextObject;

/// This many seconds.
fn s(seconds: FixedNumber) -> Duration;

/// This many milliseconds.
fn ms(milliseconds: FixedNumber) -> Duration;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: NumberSignal, value: Number) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: PointSignal, value: Point) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: ColorSignal, value: Color) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: TextSignal, value: Text) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: BoolSignal, value: Bool) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: NumberProperty, value: Number) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: PointProperty, value: Point) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: ColorProperty, value: Color) -> Animation;

/// Change a signal, or a property of an object in the scene, to a value over time.
fn to(target: TextProperty, value: Text) -> Animation;

/// Set how long an animation takes; for a group, how long each change inside takes unless it sets its own.
fn over(animation: Animation, duration: Duration) -> Animation;

/// Set the curve an animation follows.
fn ease(animation: Animation, ease: Ease) -> Animation;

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

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, object: Circle) -> Circle;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, object: Line) -> Line;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, object: TextObject) -> TextObject;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(scene: Scene, objects: [Object]) -> [Object];

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(a: Number, b: Number) -> Number;

/// Add an object or a list of them to the scene, giving back the same, or two numbers or points together.
fn add(a: Point, b: Point) -> Point;

/// `a - b`.
fn sub(a: Number, b: Number) -> Number;

/// `a - b`.
fn sub(a: Point, b: Point) -> Point;

/// `a * b`; a point can be scaled.
fn mul(a: Number, b: Number) -> Number;

/// `a * b`; a point can be scaled.
fn mul(a: Point, b: Number) -> Point;

/// `a * b`; a point can be scaled.
fn mul(a: Number, b: Point) -> Point;

/// `a / b`.
fn div(a: Number, b: Number) -> Number;

/// `a / b`.
fn div(a: Point, b: Number) -> Point;

/// `-a`.
fn neg(a: Number) -> Number;

/// `-a`.
fn neg(a: Point) -> Point;

/// The sine of an angle in radians.
fn sin(angle: Number) -> Number;

/// The cosine of an angle in radians.
fn cos(angle: Number) -> Number;

/// Whether `a < b`.
fn lt(a: Number, b: Number) -> Bool;

/// Whether `a <= b`.
fn le(a: Number, b: Number) -> Bool;

/// Whether `a > b`.
fn gt(a: Number, b: Number) -> Bool;

/// Whether `a >= b`.
fn ge(a: Number, b: Number) -> Bool;

/// Whether two numbers or bools are equal.
fn eq(a: Number, b: Number) -> Bool;

/// Whether two numbers or bools are equal.
fn eq(a: Bool, b: Bool) -> Bool;

/// Whether two numbers or bools differ.
fn ne(a: Number, b: Number) -> Bool;

/// Whether two numbers or bools differ.
fn ne(a: Bool, b: Bool) -> Bool;

/// Whether both are true.
fn and(a: Bool, b: Bool) -> Bool;

/// Whether either is true.
fn or(a: Bool, b: Bool) -> Bool;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: Bool, a: Number, b: Number) -> Number;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: Bool, a: Point, b: Point) -> Point;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: Bool, a: Color, b: Color) -> Color;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: Bool, a: Text, b: Text) -> Text;

/// `a` while `condition` is true, otherwise `b`: an `if` that is asked again on every frame.
fn select(condition: Bool, a: Bool, b: Bool) -> Bool;

/// The number, point or colour `t` of the way from `a` to `b`.
fn lerp(a: Number, b: Number, t: Number) -> Number;

/// The number, point or colour `t` of the way from `a` to `b`.
fn lerp(a: Point, b: Point, t: Number) -> Point;

/// The number, point or colour `t` of the way from `a` to `b`.
fn lerp(a: Color, b: Color, t: Number) -> Color;

/// A text with each number in place of a `{}`, or of a `{:.2}` for two decimals. Several numbers go in a list.
fn fmt(template: String, numbers: Numbers) -> Text;

/// Half a turn in radians, 3.14159...
fn PI() -> float;

/// The base of natural logarithms, 2.71828...
fn E() -> float;

/// Print a value to the terminal. One that changes is an error.
fn print(value: ?) -> ();

/// Print a value to the terminal as code would write it.
fn debug(value: ?) -> ();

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
}

op +(Number, Number) -> Number;

op +(Point, Point) -> Point;

op -(Number, Number) -> Number;

op -(Point, Point) -> Point;

op *(Number, Number) -> Number;

op *(Point, Number) -> Point;

op *(Number, Point) -> Point;

op /(Number, Number) -> Number;

op /(Point, Number) -> Point;

op -(Number) -> Number;

op -(Point) -> Point;

op <(Number, Number) -> Bool;

op <=(Number, Number) -> Bool;

op >(Number, Number) -> Bool;

op >=(Number, Number) -> Bool;

op ==(Number, Number) -> Bool;

op ==(Bool, Bool) -> Bool;

op !=(Number, Number) -> Bool;

op !=(Bool, Bool) -> Bool;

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
