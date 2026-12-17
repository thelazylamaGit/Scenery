//! A tiny 5x7 pixel font drawn as vector squares, for the preview controls
//! and the low-level examples. Letters show in uppercase; characters it
//! doesn't have show as `?`. Scene `Text` uses real fonts instead.

use kurbo::{Affine, BezPath, Point, Rect, Shape, Size};
use peniko::Color;
use scenery_render::{Paint, Sink};

/// Each byte is a row of five pixels, most significant visible bit first.
fn glyph(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [31, 4, 4, 4, 4, 4, 31],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' | '0' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        ',' => [0, 0, 0, 0, 0, 4, 8],
        '.' => [0, 0, 0, 0, 0, 0, 4],
        ' ' => [0; 7],
        ':' => [0, 4, 4, 0, 4, 4, 0],
        _ => [14, 17, 1, 2, 4, 0, 4],
    }
}

/// Draw `text` into a Vello scene with its top-left corner at `origin`,
/// each pixel `size` units square, in `ink`, transformed by `xf`.
#[cfg(feature = "vello")]
pub fn draw(
    scene: &mut vello::Scene,
    xf: Affine,
    origin: Point,
    text: &str,
    ink: Color,
    size: f64,
) {
    paint(
        &mut scenery_render_vello::Recorder::new(scene),
        xf,
        origin,
        text,
        ink,
        size,
    );
}

/// Paint `text` into any [`Sink`], with its top-left corner at `origin`,
/// each pixel `size` units square, in `ink`, transformed by `xf`.
pub fn paint(
    sink: &mut impl Sink,
    xf: Affine,
    origin: Point,
    text: &str,
    ink: Color,
    size: f64,
) {
    let (path, _) = layout(text);
    sink.outline(
        xf * Affine::translate(origin.to_vec2())
            * Affine::scale(size),
        path.elements(),
        Paint {
            fill: Some(ink.into()),
            stroke: None,
        },
    );
}

/// The text's pixels as a path in unit cells, and the size it covers.
/// Size and position are applied when drawing, so the path can be reused.
pub(crate) fn layout(text: &str) -> (BezPath, Size) {
    let mut path = BezPath::new();
    let mut column_index = 0;
    let mut line = 0;
    let mut width = 0.0_f64;
    for c in text.chars() {
        if c == '\n' {
            line += 1;
            column_index = 0;
            continue;
        }
        for (row, bits) in
            glyph(c.to_ascii_uppercase()).into_iter().enumerate()
        {
            for column in 0..5 {
                if bits & (1 << (4 - column)) != 0 {
                    let x = (column_index * 6 + column) as f64;
                    let y = (line * 9 + row) as f64;
                    path.extend(
                        Rect::new(x, y, x + 1.0, y + 1.0)
                            .path_elements(0.1),
                    );
                }
            }
        }
        column_index += 1;
        width = width.max((column_index * 6 - 1) as f64);
    }
    (
        path,
        Size::new(
            width,
            if text.is_empty() {
                0.0
            } else {
                (line * 9 + 7) as f64
            },
        ),
    )
}
