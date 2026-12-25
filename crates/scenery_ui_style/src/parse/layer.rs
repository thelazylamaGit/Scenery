//! `@layer`: which layers a sheet has, and which go over which.

use cssparser::{Parser, ToCss, Token};

use super::Failure;

/// A layer's name, from the outermost: `theme.base` is two.
pub(super) type LayerName = Vec<String>;

/// The layers of a sheet, in the order they were first named.
#[derive(Debug, Default)]
pub(super) struct Layers(Vec<Layer>);

#[derive(Debug)]
struct Layer {
    /// The one it is in.
    within: Option<usize>,
    /// None where it was written without, and is no other's.
    name: Option<String>,
}

impl Layers {
    /// The layer called `name` in the layer `within`, new or not; one of
    /// its own if `name` is empty.
    pub(super) fn get(
        &mut self,
        mut within: Option<usize>,
        name: &LayerName,
    ) -> Option<usize> {
        if name.is_empty() {
            return Some(self.add(within, None));
        }
        for name in name {
            let held = self.0.iter().position(|layer| {
                layer.within == within
                    && layer.name.as_ref() == Some(name)
            });
            within = Some(held.unwrap_or_else(|| {
                self.add(within, Some(name.clone()))
            }));
        }
        within
    }

    fn add(
        &mut self,
        within: Option<usize>,
        name: Option<String>,
    ) -> usize {
        self.0.push(Layer { within, name });
        self.0.len() - 1
    }

    /// The place of each, those that go over others later. What is in a
    /// layer but in none of those in it goes over them, as what is in no
    /// layer does over all.
    pub(super) fn places(&self) -> Vec<u16> {
        let mut places = vec![0; self.0.len()];
        let mut next = 0;
        self.place(None, &mut places, &mut next);
        places
    }

    fn place(
        &self,
        within: Option<usize>,
        places: &mut [u16],
        next: &mut u16,
    ) {
        for (at, layer) in self.0.iter().enumerate() {
            if layer.within == within {
                self.place(Some(at), places, next);
                places[at] = *next;
                *next = next
                    .checked_add(1)
                    .expect("no stylesheet has 65535 layers");
            }
        }
    }

    /// `css` as it is written in `layer`.
    pub(super) fn around(
        &self,
        mut layer: Option<usize>,
        mut css: String,
    ) -> String {
        while let Some(at) = layer {
            let Layer { within, name } = &self.0[at];
            let name = name.iter().map(|n| format!("{n} "));
            let name: String = name.collect();
            css = format!("@layer {name}{{\n{css}}}\n");
            layer = *within;
        }
        css
    }
}

/// Reads the names in `@layer base, theme.dark`; none if it has none.
pub(super) fn names<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<Vec<LayerName>, Failure<'i>> {
    if input.is_exhausted() {
        return Ok(Vec::new());
    }
    input.parse_comma_separated(name)
}

fn name<'i>(
    input: &mut Parser<'i, '_>,
) -> Result<LayerName, Failure<'i>> {
    /// Kept by CSS for what they mean elsewhere.
    const KEPT: [&str; 6] = [
        "initial",
        "inherit",
        "unset",
        "revert",
        "revert-layer",
        "revert-rule",
    ];
    input.skip_whitespace();
    let mut names = Vec::new();
    loop {
        let at = input.current_source_location();
        match input.next_including_whitespace()?.clone() {
            Token::Ident(name) => {
                if KEPT.iter().any(|k| name.eq_ignore_ascii_case(k)) {
                    return Err(at.new_custom_error(format!(
                        "a layer can't be called `{name}`"
                    )));
                }
                names.push(name.as_ref().into());
            }
            token => {
                return Err(at.new_custom_error(format!(
                    "a layer's name is expected here, not `{}`",
                    token.to_css_string()
                )));
            }
        }
        let before = input.state();
        if input.next_including_whitespace() != Ok(&Token::Delim('.'))
        {
            input.reset(&before);
            return Ok(names);
        }
    }
}
