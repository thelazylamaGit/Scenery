//! Saying, in debug builds, when text isn't drawn in the font it asks for.

use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};

use parley::{FontFamilyName, FontStyle};

use crate::fonts::NoFontsError;
use crate::{FontFamily, FontSystem, LayoutStyle, Paragraph};

/// Weights from here on are bold, as fonts go.
const BOLD: f64 = 600.0;

/// Says `message` on stderr, once.
fn once(message: String) {
    static SAID: LazyLock<Mutex<HashSet<String>>> =
        LazyLock::new(Mutex::default);
    let mut said =
        SAID.lock().expect("nothing panics holding the messages");
    if !said.contains(&message) {
        eprintln!("{message}");
        said.insert(message);
    }
}

/// Says what keeps `paragraph`, laid out in `style`, from looking as asked.
pub(crate) fn check(
    fonts: &mut FontSystem,
    style: &LayoutStyle,
    paragraph: &Paragraph,
) {
    if !fonts.has_fonts() {
        once(NoFontsError.to_string());
        return;
    }
    for asked in [style.family.clone(), fonts.family.clone()] {
        if let Some(message) =
            missing_family(fonts, &asked, paragraph)
        {
            once(message);
        }
    }
    if let Some(message) = missing_style(fonts, style, paragraph) {
        once(message);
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

/// What to say if a registered font lacks the bold or italic style asked
/// for. The system's fonts are as the system has them.
pub(crate) fn missing_style(
    fonts: &mut FontSystem,
    style: &LayoutStyle,
    paragraph: &Paragraph,
) -> Option<String> {
    let bold = style.weight.value() >= BOLD;
    let italic = style.style != FontStyle::Normal;
    if !bold && !italic {
        return None;
    }
    paragraph.shaped_runs().find_map(|run| {
        // What the font would need added to it to look as asked.
        let lacks = run.synthesis();
        let missing = match (
            bold && lacks.embolden(),
            italic && lacks.skew().is_some(),
        ) {
            (true, true) => "bold italic",
            (true, false) => "bold",
            (false, true) => "italic",
            (false, false) => return None,
        };
        let name = fonts.registered_family(run.font())?;
        Some(format!(
            "{name:?} has no {missing} font registered: drawing text \
             without it"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        FIRA_SANS_BOLD, FIRA_SANS_ITALIC, FIRA_SANS_REGULAR,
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

    #[test]
    fn a_style_is_missing_until_its_file_is_registered() {
        let mut fonts = FontSystem::bundled([FIRA_SANS_REGULAR]);
        let said = |fonts: &mut FontSystem, weight, slant| {
            let (style, paragraph) =
                laid_out(fonts, "Fira Sans", weight, slant);
            missing_style(fonts, &style, &paragraph)
        };
        let (upright, italic) =
            (FontStyle::Normal, FontStyle::Italic);
        assert_eq!(said(&mut fonts, 500.0, upright), None);
        for (weight, slant, lacks) in [
            (700.0, upright, "no bold font"),
            (400.0, italic, "no italic font"),
            (700.0, italic, "no bold italic font"),
        ] {
            let message = said(&mut fonts, weight, slant)
                .expect("only regular is there");
            assert!(message.contains(lacks), "{message}");
        }
        fonts.register_font(FIRA_SANS_BOLD);
        fonts.register_font(FIRA_SANS_ITALIC);
        assert_eq!(said(&mut fonts, 700.0, upright), None);
        assert_eq!(said(&mut fonts, 400.0, italic), None);
    }
}
