//! The Native logo in front of the name of every player who plays from
//! Native, on name tags and in the tab list: the port of native-mod's
//! `NameTags`. The logo is a glyph, as in the Java mod: U+10FFFD (Native) or
//! U+10FFFC (Native+), added to the default and uniform fonts from the mod's
//! own bitmaps (`native_logo.png`, `native_logo_plus.png`, embedded here), so
//! it draws like any other character.
//!
//! This crate is below the one that holds the skin directory
//! (`horizon_client::native_skins`), so the directory registers its lookup
//! with [`set_lookup`] when it starts. Until then no name is marked.

use crate::text::{Span, Style, Text};
use std::sync::OnceLock;

/// U+10FFFD: the last code point of the last private-use plane. Server
/// resource packs put rank icons at U+E000 and up, which this never meets.
pub const GLYPH: char = '\u{10FFFD}';
/// U+10FFFC: the Native+ mark (the N with a gold plus).
pub const GLYPH_PLUS: char = '\u{10FFFC}';

const LOGO: &[u8] = include_bytes!("native_logo.png");
const LOGO_PLUS: &[u8] = include_bytes!("native_logo_plus.png");

/// Whether a player plays from Native: `None` when not, `Some(plus)` when
/// they do (`plus`: a Native+ member).
pub type Lookup = fn(&str, Option<u128>) -> Option<bool>;

static LOOKUP: OnceLock<Lookup> = OnceLock::new();
type StyleLookup = fn(&str, Option<u128>) -> Option<NameStyle>;
static STYLE_LOOKUP: OnceLock<StyleLookup> = OnceLock::new();

/// The same name options accepted by the Java mod, from a verified directory row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameStyle {
    nickname: Option<String>,
    icon: Option<char>,
    color: Option<u32>,
}

impl NameStyle {
    pub fn read(value: &serde_json::Value) -> Option<Self> {
        let nickname = value["nickname"].as_str().filter(|s| {
            !s.trim().is_empty() && s.chars().count() <= 24
                && s.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '.' | '\'' | '-' | '\u{0300}'..='\u{036f}'))
        }).map(str::to_owned);
        let icon = match value["icon"].as_str().unwrap_or_default() {
            "star" => Some('★'),
            "sparkle" => Some('✦'),
            "heart" => Some('♥'),
            "diamond" => Some('◇'),
            "music" => Some('♪'),
            "club" => Some('♣'),
            _ => None,
        };
        let color = match value["color"].as_str().unwrap_or_default() {
            "#FFFFFF" => Some(0xFFFFFF),
            "#FF5555" => Some(0xFF5555),
            "#FFAA00" => Some(0xFFAA00),
            "#FFFF55" => Some(0xFFFF55),
            "#55FF55" => Some(0x55FF55),
            "#55FFFF" => Some(0x55FFFF),
            "#5555FF" => Some(0x5555FF),
            "#FF55FF" => Some(0xFF55FF),
            _ => None,
        };
        (nickname.is_some() || icon.is_some() || color.is_some()).then_some(Self { nickname, icon, color })
    }

    pub fn label(&self, name: &str) -> String {
        let name = self.nickname.as_deref().unwrap_or(name);
        self.icon.map_or_else(|| name.into(), |icon| format!("{icon} {name}"))
    }

    pub fn color(&self) -> Option<u32> {
        self.color
    }

    fn apply(&self, shown: Text, name: &str) -> Text {
        let name_lower = name.to_ascii_lowercase();
        let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
        let mut spans = shown.into_spans();
        let found = spans.iter().enumerate().find_map(|(i, span)| {
            span.text.to_ascii_lowercase().match_indices(&name_lower).find_map(|(start, _)| {
                let end = start + name.len();
                let whole = (start == 0 || !word(span.text.as_bytes()[start - 1]))
                    && (end == span.text.len() || !word(span.text.as_bytes()[end]));
                whole.then_some((i, start, end))
            })
        });
        if let Some((i, start, end)) = found {
            let span = &spans[i];
            let mut styled = span.with_text(self.label(&span.text[start..end]));
            styled.style.color = self.color.or(styled.style.color);
            let mut replacement = Vec::new();
            if start != 0 {
                replacement.push(span.with_text(&span.text[..start]));
            }
            replacement.push(styled);
            if end != span.text.len() {
                replacement.push(span.with_text(&span.text[end..]));
            }
            spans.splice(i..=i, replacement);
        } else {
            spans.push(Span::new(format!(" {}", self.label(name)), Style { color: self.color, ..Style::default() }));
        }
        Text::from_spans(spans)
    }
}

/// Called once by the skin directory.
pub fn set_lookup(lookup: Lookup) {
    let _ = LOOKUP.set(lookup);
}

pub fn set_style_lookup(lookup: StyleLookup) {
    let _ = STYLE_LOOKUP.set(lookup);
}

/// The mark for a player, if they play from Native.
pub fn mark(name: &str, id: Option<u128>) -> Option<char> {
    let lookup = LOOKUP.get()?;
    lookup(name, id).map(|plus| if plus { GLYPH_PLUS } else { GLYPH })
}

/// `NameTags.decorate`: the logo and a space, then the name as shown.
pub fn marked(shown: Text, name: &str, id: Option<u128>) -> Text {
    match mark(name, id) {
        Some(GLYPH_PLUS) => {
            let shown = match STYLE_LOOKUP.get().and_then(|lookup| lookup(name, id)) {
                Some(style) => style.apply(shown, name),
                None => shown,
            };
            Text::literal(format!("{GLYPH_PLUS} ")).append(shown)
        }
        Some(glyph) => Text::literal(format!("{glyph} ")).append(shown),
        None => shown,
    }
}

/// The mod's `assets/minecraft/font/default.json` (and `uniform.json`)
/// providers, put first in those fonts: they only name these two glyphs.
pub fn font_providers() -> Vec<serde_json::Value> {
    [("native:font/logo.png", GLYPH), ("native:font/logo_plus.png", GLYPH_PLUS)]
        .into_iter()
        .map(|(file, glyph)| {
            serde_json::json!({
                "type": "bitmap",
                "file": file,
                "ascent": 7,
                "height": 8,
                "chars": [glyph.to_string()],
            })
        })
        .collect()
}

/// The pixels of a sheet named by [`font_providers`], or `None` for any other file.
pub fn sheet(file: &str) -> Option<crate::Result<(u32, u32, Vec<u8>)>> {
    match file {
        "native:font/logo.png" => Some(crate::hud::decode_bytes(LOGO)),
        "native:font/logo_plus.png" => Some(crate::hud::decode_bytes(LOGO_PLUS)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_logos_decode_as_square_sheets() {
        for file in ["native:font/logo.png", "native:font/logo_plus.png"] {
            let (w, h, rgba) = sheet(file).unwrap().unwrap();
            assert_eq!(w, h);
            assert_eq!(rgba.len(), (w * h * 4) as usize);
        }
        assert!(sheet("minecraft:font/ascii.png").is_none());
    }

    #[test]
    fn providers_name_one_glyph_each() {
        let providers = font_providers();
        assert_eq!(providers.len(), 2);
        assert_eq!(providers[0]["chars"][0], GLYPH.to_string());
        assert_eq!(providers[1]["chars"][0], GLYPH_PLUS.to_string());
    }

    #[test]
    fn native_plus_styles_the_username_without_replacing_the_server_rank() {
        let shown = Text::colored("[VIP] ", 0x55FF55).append(Text::literal("Player ♦"));
        let input = serde_json::json!({ "nickname": "New Name", "icon": "star", "color": "#55FFFF" });
        let styled = NameStyle::read(&input).unwrap().apply(shown, "Player");
        let spans = styled.into_spans();
        assert_eq!(spans.iter().map(|span| span.text.as_str()).collect::<String>(), "[VIP] ★ New Name ♦");
        assert_eq!(spans[0].style.color, Some(0x55FF55));
        assert_eq!(spans.iter().find(|span| span.text == "★ New Name").unwrap().style.color, Some(0x55FFFF));
        assert!(NameStyle::read(&serde_json::json!({"nickname": "§cName", "color": "#123456", "icon": "made-up"})).is_none());
    }
}
