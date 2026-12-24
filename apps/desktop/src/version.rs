pub const DISPLAY_VERSION: &str = "1.0.0 Prerelease 5";
pub const BUILD_DATE: &str = env!("ARCO_BUILD_DATE");

pub fn badge_line() -> &'static str {
    static LINE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| format!("{DISPLAY_VERSION} · {BUILD_DATE}"));
    &LINE
}
