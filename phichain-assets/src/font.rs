//! Fonts shared by the editor ui (egui) and the game (bevy text).
//!
//! Han characters take regional glyph forms, so CJK fonts are ordered by [`CjkRegion`].

use bevy::prelude::*;
use bevy::text::FontSource;

/// The regional glyph forms Han characters take
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CjkRegion {
    #[default]
    SimplifiedChinese,
    TraditionalChinese,
    Japanese,
}

impl CjkRegion {
    pub fn from_language(language: &str) -> Self {
        match language {
            "zh_tw" => Self::TraditionalChinese,
            "ja_jp" => Self::Japanese,
            _ => Self::SimplifiedChinese,
        }
    }

    /// A regional subset first, then the full Simplified Chinese font for everything it lacks, including Hangul
    fn cjk_fonts(self) -> &'static [CjkFont] {
        match self {
            Self::SimplifiedChinese => &[SIMPLIFIED_CHINESE],
            Self::TraditionalChinese => &[TRADITIONAL_CHINESE, SIMPLIFIED_CHINESE],
            Self::Japanese => &[JAPANESE, SIMPLIFIED_CHINESE],
        }
    }

    /// Keep the game font first, then fall back to bundled regional and symbol fonts.
    pub fn game_font(self, primary: Handle<Font>, asset_server: &AssetServer) -> FontSource {
        let fallbacks = self
            .cjk_fonts()
            .iter()
            .map(|font| font.regular)
            .chain(SYMBOL_FONTS);
        let handles = fallbacks.map(|file| asset_server.load::<Font>(format!("font/{file}")));
        FontSource::list(std::iter::once(primary).chain(handles))
    }
}

struct CjkFont {
    regular: &'static str,
    #[cfg(feature = "egui")]
    medium: &'static str,
}

const SIMPLIFIED_CHINESE: CjkFont = CjkFont {
    regular: "NotoSansCJKsc-Regular.otf",
    #[cfg(feature = "egui")]
    medium: "NotoSansCJKsc-Medium.otf",
};

const TRADITIONAL_CHINESE: CjkFont = CjkFont {
    regular: "NotoSansTC-Regular.otf",
    #[cfg(feature = "egui")]
    medium: "NotoSansTC-Medium.otf",
};

const JAPANESE: CjkFont = CjkFont {
    regular: "NotoSansJP-Regular.otf",
    #[cfg(feature = "egui")]
    medium: "NotoSansJP-Medium.otf",
};

/// Fonts covering characters the CJK fonts lack, such as `ł`, `≒` and `✗`.
const SYMBOL_FONTS: [&str; 4] = [
    "NotoSans-Regular.ttf",
    "NotoSansMath-Regular.ttf",
    "NotoSansSymbols-Regular.ttf",
    "NotoSansSymbols2-Regular.ttf",
];

#[cfg(feature = "egui")]
pub mod egui_fonts {
    use super::{CjkRegion, SYMBOL_FONTS};
    use crate::abort_broken_install;
    use bevy_egui::egui::{FontData, FontDefinitions, FontFamily};
    use std::collections::HashMap;
    use std::env;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, OnceLock};

    fn read_font(file: &str) -> Vec<u8> {
        let root =
            env::var("BEVY_ASSET_ROOT").expect("BEVY_ASSET_ROOT should be set by setup_assets()");
        std::fs::read(PathBuf::from(root).join("assets/font").join(file))
            .unwrap_or_else(|err| abort_broken_install(&format!("font {file}"), err.into()))
    }

    fn font_bytes(file: &'static str) -> &'static [u8] {
        static FONTS: OnceLock<Mutex<HashMap<&'static str, &'static [u8]>>> = OnceLock::new();
        let mut fonts = FONTS.get_or_init(Default::default).lock().unwrap();
        fonts
            .entry(file)
            .or_insert_with(|| Box::leak(read_font(file).into_boxed_slice()))
    }

    /// Headings, in the medium weight
    pub const BOLD: &str = "bold";
    /// Numbers, in a monospace font so digits keep their width while dragging
    pub const NUMBER: &str = "number";

    const NUMBER_FONT: &str = "JetBrainsMono-Regular.ttf";

    /// Line metrics egui uses for Noto Sans CJK, in font units of 1000 per em.
    /// The font's own 1160 / -288 makes text edits taller than a 20 pt control at 13 pt.
    /// The line box is centered on the ideographs, so CJK text sits in the middle of buttons.
    const CJK_ASCENDER: i16 = 1000;
    const CJK_DESCENDER: i16 = -230;

    /// egui reads the line height from the `hhea` table, since these fonts do not set `USE_TYPO_METRICS`
    fn with_cjk_line_metrics(mut bytes: Vec<u8>) -> Vec<u8> {
        let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
        let hhea = (0..num_tables)
            .map(|i| 12 + i * 16)
            .find(|&record| &bytes[record..record + 4] == b"hhea")
            .map(|record| u32::from_be_bytes(bytes[record + 8..record + 12].try_into().unwrap()))
            .expect("CJK fonts have an hhea table") as usize;
        bytes[hhea + 4..hhea + 6].copy_from_slice(&CJK_ASCENDER.to_be_bytes());
        bytes[hhea + 6..hhea + 8].copy_from_slice(&CJK_DESCENDER.to_be_bytes());
        bytes[hhea + 8..hhea + 10].copy_from_slice(&0i16.to_be_bytes());
        bytes
    }

    fn add(fonts: &mut FontDefinitions, file: &'static str, cjk: bool) -> String {
        let data = if cjk {
            FontData::from_owned(with_cjk_line_metrics(read_font(file)))
        } else {
            FontData::from_static(font_bytes(file))
        };
        fonts.font_data.insert(file.to_owned(), Arc::new(data));
        file.to_owned()
    }

    /// The proportional family plus [`BOLD`] and [`NUMBER`], which fall back to it.
    ///
    /// Icon fonts are added by the caller and must stay out of [`NUMBER`].
    /// JetBrains Mono has Powerline glyphs where icon fonts place their icons.
    pub fn definitions(region: CjkRegion) -> FontDefinitions {
        let mut fonts = FontDefinitions::default();

        let mut proportional = Vec::new();
        for font in region.cjk_fonts() {
            proportional.push(add(&mut fonts, font.regular, true));
        }
        for file in SYMBOL_FONTS {
            proportional.push(add(&mut fonts, file, false));
        }
        proportional.extend(fonts.families[&FontFamily::Proportional].iter().cloned());

        let mut bold = Vec::new();
        for font in region.cjk_fonts() {
            bold.push(add(&mut fonts, font.medium, true));
        }
        bold.extend(proportional.iter().cloned());

        let mut number = vec![add(&mut fonts, NUMBER_FONT, false)];
        number.extend(proportional.iter().cloned());

        fonts
            .families
            .insert(FontFamily::Proportional, proportional);
        fonts.families.insert(FontFamily::Name(BOLD.into()), bold);
        fonts
            .families
            .insert(FontFamily::Name(NUMBER.into()), number);
        fonts
    }
}
