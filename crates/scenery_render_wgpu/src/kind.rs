//! Shape kinds as data, and the shape pipeline's shader composed from them.
//!
//! A kind contributes two WGSL functions: `quad_<name>`, the parallelogram
//! covering it, and `coverage_<name>`, how much of a pixel its fill and
//! stroke cover. The shared prelude does everything else (transform, the
//! pixel footprint and coverage helpers, paint), and
//! the dispatch that picks a kind by an instance's tag is generated here, so
//! a new kind needs no change to the renderer.

use std::fmt::Write as _;

use crate::instance::Kind;

/// One kind of shape the shape pipeline draws.
#[derive(Debug)]
pub(crate) struct ShapeKind {
    /// The suffix of its WGSL functions.
    pub name: &'static str,
    /// Its `quad_<name>` and `coverage_<name>` functions.
    pub wgsl: &'static str,
}

const RECT: ShapeKind = ShapeKind {
    name: "rect",
    wgsl: include_str!("shaders/rect.wgsl"),
};

const SHADOW: ShapeKind = ShapeKind {
    name: "shadow",
    wgsl: include_str!("shaders/shadow.wgsl"),
};

/// The built-in kinds, indexed by their [`Kind`] tag.
pub(crate) const BUILT_IN: [&ShapeKind; 2] = [&RECT, &SHADOW];

const _: () = assert!(Kind::Box as usize == 0);
const _: () = assert!(Kind::Shadow as usize == 1);

/// The shared prelude.
const PRELUDE: &str = include_str!("shaders/shape.wgsl");

/// The shape pipeline's WGSL for `kinds`: the prelude, each kind's
/// functions, and the dispatch from an instance's tag (its index in
/// `kinds`) to them.
///
/// # Panics
///
/// If `kinds` is empty.
pub(crate) fn shader(kinds: &[&ShapeKind]) -> String {
    let (last, rest) = kinds.split_last().expect("at least one kind");
    let mut wgsl = String::from(PRELUDE);
    for kind in kinds {
        wgsl.push('\n');
        wgsl.push_str(kind.wgsl);
    }
    // WGSL needs a `default` case: the last kind takes it.
    for (function, arguments, result) in [
        ("quad", "s: Shape", "Quad"),
        (
            "coverage",
            "p: vec2<f32>, s: Shape, f: Footprint",
            "Coverage",
        ),
    ] {
        let call = if function == "quad" { "s" } else { "p, s, f" };
        let _ = writeln!(
            wgsl,
            "\nfn {function}({arguments}) -> {result} {{\n    switch s.kind {{"
        );
        for (tag, kind) in rest.iter().enumerate() {
            let _ = writeln!(
                wgsl,
                "        case {tag}u: {{ return {function}_{}({call}); }}",
                kind.name
            );
        }
        let _ = writeln!(
            wgsl,
            "        default: {{ return {function}_{}({call}); }}\n    }}\n}}",
            last.name
        );
    }
    wgsl
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The composed shader parses and validates, without a GPU.
    #[test]
    fn the_built_in_shader_is_valid_wgsl() {
        let source = shader(&BUILT_IN);
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|error| {
                panic!("{}", error.emit_to_string(&source))
            });
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|error| {
            panic!("{}", error.emit_to_string(&source))
        });
    }

    #[test]
    fn dispatch_falls_back_to_the_last_kind() {
        let source = shader(&BUILT_IN);
        assert!(
            source.contains("default: { return quad_shadow(s); }")
        );
        assert!(source.contains(
            "default: { return coverage_shadow(p, s, f); }"
        ));
    }

    #[test]
    fn the_composite_shader_is_valid_wgsl() {
        let source = include_str!("shaders/composite.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|error| {
                panic!("{}", error.emit_to_string(source))
            });
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|error| {
            panic!("{}", error.emit_to_string(source))
        });
    }
}
