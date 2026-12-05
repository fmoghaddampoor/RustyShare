//! Open typefaces shared by the application UI and exported annotations.

use super::model::FontFamilyChoice;
use ab_glyph::{FontArc, FontRef, VariableFont};
use std::sync::OnceLock;

pub(crate) const INTER: &[u8] = include_bytes!("../../assets/fonts/Inter.ttf");
pub(crate) const ROBOTO_MONO: &[u8] = include_bytes!("../../assets/fonts/RobotoMono.ttf");

pub(super) fn annotation_font(
    family: FontFamilyChoice,
    bold: bool,
    italic: bool,
) -> Option<&'static FontArc> {
    static FONTS: [[OnceLock<Option<FontArc>>; 4]; 3] =
        [const { [const { OnceLock::new() }; 4] }; 3];
    let (index, regular, italic_face): (_, &[u8], &[u8]) = match family {
        FontFamilyChoice::Inter => (
            0,
            INTER,
            include_bytes!("../../assets/fonts/Inter-Italic.ttf"),
        ),
        FontFamilyChoice::RobotoMono => (
            1,
            ROBOTO_MONO,
            include_bytes!("../../assets/fonts/RobotoMono-Italic.ttf"),
        ),
        FontFamilyChoice::SourceSerif4 => (
            2,
            include_bytes!("../../assets/fonts/SourceSerif4.ttf"),
            include_bytes!("../../assets/fonts/SourceSerif4-Italic.ttf"),
        ),
    };
    let style = usize::from(bold) * 2 + usize::from(italic);
    FONTS[index][style]
        .get_or_init(|| {
            let mut font = FontRef::try_from_slice(if italic { italic_face } else { regular }).ok()?;
            font.set_variation(b"wght", if bold { 700.0 } else { 400.0 });
            Some(FontArc::new(font))
        })
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::Font;

    #[test]
    fn bundled_families_have_renderable_regular_bold_and_italic_faces() {
        for &family in FontFamilyChoice::all() {
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let font = annotation_font(family, bold, italic).unwrap();
                let glyph = font.glyph_id('A');
                assert_ne!(glyph.0, 0, "{} is missing A", family.label());
                assert!(font.outline(glyph).is_some());
            }
        }
    }
}
