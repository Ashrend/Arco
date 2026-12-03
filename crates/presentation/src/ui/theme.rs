use super::Color;

/// Desktop colors are independent of the chart's Light/Conflict skin.
/// Neutral values follow the Fluent 2 ramp; the accent keeps the purple brand.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub surface: Color,
    pub layer: Color,
    pub control: Color,
    pub hover: Color,
    pub pressed: Color,
    pub stroke: Color,
    pub strong: Color,
    pub text: Color,
    pub secondary: Color,
    pub disabled: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub selected: Color,
    pub on_accent: Color,
    pub focus_inner: Color,
    pub shadow_card: Color,
    pub shadow_flyout: Color,
    pub shadow_dialog: Color,
}

const fn rgb(hex: u32) -> Color {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

const fn shadow(alpha: u8) -> Color {
    [0, 0, 0, alpha]
}

impl Palette {
    pub const LIGHT: Self = Self {
        surface: rgb(0xf3f3f3),
        layer: rgb(0xfbfbfb),
        control: rgb(0xffffff),
        hover: rgb(0xf5f5f5),
        pressed: rgb(0xe0e0e0),
        stroke: rgb(0xd1d1d1),
        strong: rgb(0x8a8a8a),
        text: rgb(0x242424),
        secondary: rgb(0x616161),
        disabled: rgb(0xbdbdbd),
        accent: rgb(0x67449b),
        accent_hover: rgb(0x7a57b0),
        accent_pressed: rgb(0x8c6cc2),
        selected: rgb(0xe9dff8),
        on_accent: rgb(0xffffff),
        focus_inner: rgb(0xffffff),
        shadow_card: shadow(20),
        shadow_flyout: shadow(36),
        shadow_dialog: shadow(61),
    };
    pub const DARK: Self = Self {
        surface: rgb(0x202020),
        layer: rgb(0x2c2c2c),
        control: rgb(0x393939),
        hover: rgb(0x3f3f3f),
        pressed: rgb(0x454545),
        stroke: rgb(0x3d3d3d),
        strong: rgb(0x9a9a9a),
        text: rgb(0xffffff),
        secondary: rgb(0xc5c5c5),
        disabled: rgb(0x787878),
        accent: rgb(0xd2b2ff),
        accent_hover: rgb(0xc29cf2),
        accent_pressed: rgb(0xb38ae6),
        selected: rgb(0x50405f),
        on_accent: rgb(0x29183b),
        focus_inner: rgb(0x1b1b1b),
        shadow_card: shadow(66),
        shadow_flyout: shadow(92),
        shadow_dialog: shadow(122),
    };
}
impl Default for Palette {
    fn default() -> Self {
        Self::LIGHT
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontLocale {
    #[default]
    ZhCn,
    ZhHk,
    JaJp,
    EnUs,
}
impl FontLocale {
    pub fn from_tag(tag: &str) -> Self {
        if tag.eq_ignore_ascii_case("zh_hk") || tag.eq_ignore_ascii_case("zh-HK") {
            Self::ZhHk
        } else if tag.eq_ignore_ascii_case("ja_jp") || tag.eq_ignore_ascii_case("ja-JP") {
            Self::JaJp
        } else if tag.eq_ignore_ascii_case("en_us") || tag.eq_ignore_ascii_case("en-US") {
            Self::EnUs
        } else {
            Self::ZhCn
        }
    }
}
