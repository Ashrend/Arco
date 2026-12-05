use arcade_chart::{ArcCurve, ArcLineType, CameraEase};

pub(crate) const ARC_CURVES: &[(&str, ArcCurve)] = &[
    ("b", ArcCurve::B),
    ("s", ArcCurve::S),
    ("si", ArcCurve::Si),
    ("so", ArcCurve::So),
    ("sisi", ArcCurve::SiSi),
    ("siso", ArcCurve::SiSo),
    ("sosi", ArcCurve::SoSi),
    ("soso", ArcCurve::SoSo),
];

pub(crate) const ARC_LINES: &[(&str, ArcLineType)] = &[
    ("false", ArcLineType::Normal),
    ("true", ArcLineType::Void),
    ("designant", ArcLineType::Designant),
];

pub(crate) const CAMERA_EASINGS: &[(&str, CameraEase)] = &[
    ("l", CameraEase::Linear),
    ("qi", CameraEase::QuadraticIn),
    ("qo", CameraEase::QuadraticOut),
    ("reset", CameraEase::Reset),
    ("s", CameraEase::Smooth),
    ("linear", CameraEase::Linear),
];

pub(crate) fn spelling<T: PartialEq>(value: &T, words: &[(&'static str, T)]) -> &'static str {
    words
        .iter()
        .find(|(_, candidate)| candidate == value)
        .map(|(word, _)| *word)
        .expect("every chart variant has an AFF spelling")
}

pub(crate) fn is_word(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}
