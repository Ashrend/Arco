use super::Color;

/// Desktop colors are independent of the chart's Light/Conflict skin.
/// Neutral values follow the Fluent 2 ramp; the accent keeps the purple brand.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub surface: Color,
    pub layer: Color,
    pub control: Color,
    pub acrylic_card: Color,
    pub acrylic_card_stroke: Color,
    pub hover: Color,
    pub pressed: Color,
    pub stroke: Color,
    pub strong: Color,
    pub text: Color,
    pub secondary: Color,
    pub disabled: Color,
    pub accent: Color,
    pub success: Color,
    pub error: Color,
    pub warning: Color,
    pub info: Color,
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
        layer: rgb(0xfafafa),
        control: rgb(0xffffff),
        acrylic_card: [255, 255, 255, 185],
        acrylic_card_stroke: [32, 32, 36, 23],
        hover: rgb(0xeeeeee),
        pressed: rgb(0xe4e4e4),
        stroke: rgb(0xd6d6d6),
        strong: rgb(0x8a8a8a),
        text: rgb(0x242424),
        secondary: rgb(0x5c5c5c),
        disabled: rgb(0xbdbdbd),
        accent: rgb(0x67449b),
        success: rgb(0x107c10),
        error: rgb(0xbc2f32),
        warning: rgb(0x8a5200),
        info: rgb(0x67449b),
        accent_hover: rgb(0x7654a6),
        accent_pressed: rgb(0x573788),
        selected: rgb(0xe9dff8),
        on_accent: rgb(0xffffff),
        focus_inner: rgb(0xffffff),
        shadow_card: shadow(20),
        shadow_flyout: shadow(36),
        shadow_dialog: shadow(61),
    };
    pub const DARK: Self = Self {
        surface: rgb(0x1e1e1e),
        layer: rgb(0x282828),
        control: rgb(0x343434),
        acrylic_card: [255, 255, 255, 13],
        acrylic_card_stroke: [255, 255, 255, 20],
        hover: rgb(0x3e3e3e),
        pressed: rgb(0x454545),
        stroke: rgb(0x4b4b4b),
        strong: rgb(0x9b9b9b),
        text: rgb(0xffffff),
        secondary: rgb(0xc2c2c2),
        disabled: rgb(0x787878),
        accent: rgb(0xd2b2ff),
        success: rgb(0x6ccb5f),
        error: rgb(0xff8d8e),
        warning: rgb(0xfce100),
        info: rgb(0xd2b2ff),
        accent_hover: rgb(0xdec7fb),
        accent_pressed: rgb(0xbc9bdc),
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
    pub const ALL: [Self; 4] = [Self::ZhCn, Self::ZhHk, Self::JaJp, Self::EnUs];
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::ZhHk => "繁體中文",
            Self::JaJp => "日本語",
            Self::EnUs => "English",
        }
    }
    pub const fn tag(self) -> &'static str {
        match self {
            Self::ZhCn => "zh_cn",
            Self::ZhHk => "zh_hk",
            Self::JaJp => "ja_jp",
            Self::EnUs => "en_us",
        }
    }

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
