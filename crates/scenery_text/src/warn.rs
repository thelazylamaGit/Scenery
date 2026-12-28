//! Saying, in debug builds, when text isn't drawn in the font it asks for.

use std::collections::HashSet;
use std::fmt;
use std::sync::{LazyLock, Mutex};

use parley::fontique::SourceKind;
use parley::{FontFamilyName, FontStyle};

use crate::fonts::NoFontsError;
use crate::{FontFamily, FontSystem, LayoutStyle, Paragraph};

/// Says `message` on stderr, unless one about the same thing, `about`, was
/// said before.
fn once(about: &str, message: &str) {
    static SAID: LazyLock<Mutex<HashSet<String>>> =
        LazyLock::new(Mutex::default);
    let mut said =
        SAID.lock().expect("nothing panics holding the messages");
    if !said.contains(about) {
        eprintln!("{message}");
        said.insert(about.to_owned());
    }
}

/// A weight and slant, as asked for or as a font has.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    italic: bool,
    weight: f32,
}

impl fmt::Display for Face {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let italic = if self.italic { "italic " } else { "" };
        write!(f, "{italic}weight {}", self.weight.round())
    }
}

/// A family without the face asked for.
#[derive(Debug, PartialEq)]
pub(crate) struct MissingFace {
    family: String,
    asked: Face,
    used: Face,
}

impl MissingFace {
    /// The same whatever was asked for, so that animating the weight of a
    /// font of fixed weights doesn't report each one passed.
    fn about(&self) -> String {
        format!("{:?} {}", self.family, self.used)
    }
}

impl fmt::Display for MissingFace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            family,
            asked,
            used,
        } = self;
        write!(
            f,
            "{family:?} has no {asked} registered: using {used} instead"
        )
    }
}

/// Says what keeps `paragraph`, laid out in `style`, from looking as asked.
pub(crate) fn check(
    fonts: &mut FontSystem,
    style: &LayoutStyle,
    paragraph: &Paragraph,
) {
    if !fonts.has_fonts() {
        let message = NoFontsError.to_string();
        once(&message, &message);
        return;
    }
    for asked in [style.family.clone(), fonts.family.clone()] {
        if let Some(message) =
            missing_family(fonts, &asked, paragraph)
        {
            once(&message, &message);
        }
    }
    if let Some(missing) = missing_face(fonts, style, paragraph) {
        once(&missing.about(), &missing.to_string());
    }
}

/// What to say if none of the families in `asked` are available.
pub(crate) fn missing_family(
    fonts: &mut FontSystem,
    asked: &FontFamily,
    paragraph: &Paragraph,
) -> Option<String> {
    let mut names = FontFamilyName::parse_css_list(asked.as_str())
        .map_while(Result::ok)
        .peekable();
    names.peek()?;
    let collection = &mut fonts.fonts.collection;
    if names.any(|name| match name {
        FontFamilyName::Named(name) => {
            collection.family_id(&name).is_some()
        }
        FontFamilyName::Generic(generic) => {
            collection.generic_families(generic).next().is_some()
        }
    }) {
        return None;
    }
    let used = paragraph
        .shaped_runs()
        .find_map(|run| fonts.registered_family(run.font()));
    let used = used.map_or_else(
        || "the default font".to_owned(),
        |name| format!("{name:?}"),
    );
    Some(format!("no font found for {asked}: using {used} instead"))
}

/// The first face `paragraph` asks a registered font for that it lacks.
/// The system's fonts are as the system has them.
pub(crate) fn missing_face(
    fonts: &mut FontSystem,
    style: &LayoutStyle,
    paragraph: &Paragraph,
) -> Option<MissingFace> {
    let asked = Face {
        italic: style.style != FontStyle::Normal,
        weight: style.weight.in_range(),
    };
    paragraph.shaped_runs().find_map(|run| {
        let font = run.font();
        let family = fonts.registered_family(font)?;
        let info = fonts.fonts.collection.family_by_name(&family)?;
        let info = info.fonts().iter().find(|info| {
            info.index() == font.index
                && matches!(
                    info.source().kind(),
                    SourceKind::Memory(file)
                        if file.id() == font.data.id()
                )
        })?;
        let weights =
            info.axes().iter().find(|axis| axis.tag == "wght");
        let slants = info.has_italic_axis() || info.has_slant_axis();
        let used = Face {
            italic: if slants {
                asked.italic
            } else {
                info.style() != FontStyle::Normal
            },
            weight: weights.map_or(info.weight().value(), |axis| {
                asked.weight.clamp(axis.min, axis.max)
            }),
        };
        (used != asked).then_some(MissingFace {
            family,
            asked,
            used,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        FIRA_SANS_BOLD, FIRA_SANS_ITALIC, FIRA_SANS_REGULAR,
        FontWeight,
    };

    fn laid_out(
        fonts: &mut FontSystem,
        family: impl Into<FontFamily>,
        weight: f64,
        slant: FontStyle,
    ) -> (LayoutStyle, Paragraph) {
        let style = LayoutStyle {
            family: family.into(),
            weight: weight.into(),
            style: slant,
            ..LayoutStyle::default()
        };
        let paragraph = fonts.paragraph("Hello", &style);
        (style, paragraph)
    }

    #[test]
    fn only_a_list_with_no_font_in_it_is_reported() {
        let mut fonts = FontSystem::bundled([FIRA_SANS_REGULAR]);
        let mut said = |family: FontFamily| {
            let (style, paragraph) = laid_out(
                &mut fonts,
                family,
                400.0,
                FontStyle::Normal,
            );
            missing_family(&mut fonts, &style.family, &paragraph)
        };
        assert_eq!(said(FontFamily::default()), None);
        assert_eq!(said(["Missing", "Fira Sans"].into()), None);
        let message = said(["Intr", "monospace"].into())
            .expect("neither is there");
        assert!(message.contains("\"Intr\", monospace"), "{message}");
        assert!(message.contains("using \"Fira Sans\""), "{message}");
    }

    /// What is said of `family` in a weight and slant.
    fn said(
        fonts: &mut FontSystem,
        family: &str,
        weight: f64,
        slant: FontStyle,
    ) -> Option<String> {
        let (style, paragraph) =
            laid_out(fonts, family, weight, slant);
        missing_face(fonts, &style, &paragraph)
            .map(|missing| missing.to_string())
    }

    #[test]
    fn a_missing_face_is_named_with_the_one_used() {
        let (upright, italic) =
            (FontStyle::Normal, FontStyle::Italic);
        let mut fonts = FontSystem::bundled([FIRA_SANS_REGULAR]);
        let mut fira = |weight, slant| {
            said(&mut fonts, "Fira Sans", weight, slant)
        };
        assert_eq!(fira(400.0, upright), None);
        for (weight, slant, asked) in [
            (300.0, upright, "no weight 300"),
            (700.0, upright, "no weight 700"),
            (400.0, italic, "no italic weight 400"),
            (700.0, italic, "no italic weight 700"),
        ] {
            let message =
                fira(weight, slant).expect("only regular is there");
            assert!(message.contains(asked), "{message}");
            assert!(
                message.contains("using weight 400"),
                "{message}"
            );
        }

        fonts.register_font(FIRA_SANS_BOLD);
        fonts.register_font(FIRA_SANS_ITALIC);
        let mut fira = |weight, slant| {
            said(&mut fonts, "Fira Sans", weight, slant)
        };
        assert_eq!(fira(700.0, upright), None);
        assert_eq!(fira(400.0, italic), None);
        let heavier = fira(900.0, upright).expect("bold is 700");
        assert!(heavier.contains("using weight 700"), "{heavier}");
    }

    #[test]
    fn a_variable_font_has_every_weight_in_its_range() {
        // From 100 to 900.
        let bars: &[u8] = include_bytes!("../tests/bars.ttf");
        let mut fonts = FontSystem::bundled([bars]);
        let mut bars = |weight| {
            let style = LayoutStyle {
                family: "Bars".into(),
                weight: FontWeight::new(weight),
                ..LayoutStyle::default()
            };
            let paragraph = fonts.paragraph("A", &style);
            missing_face(&mut fonts, &style, &paragraph)
        };
        for weight in [100.0, 412.5, 900.0] {
            assert_eq!(bars(weight), None);
        }
        let past = bars(1000.0).expect("it ends at 900");
        assert_eq!(past.used.weight, 900.0);
    }
}
