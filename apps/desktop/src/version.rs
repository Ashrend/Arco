pub const DISPLAY_VERSION: &str = "1.0.0 Prerelease 1";
pub const BUILD_DATE: &str = env!("ARCO_BUILD_DATE");

pub fn badge_line() -> &'static str {
    static LINE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| format!("{DISPLAY_VERSION} · {BUILD_DATE}"));
    &LINE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_version_and_build_date_match_the_release_format() {
        assert_eq!(env!("CARGO_PKG_VERSION"), "1.0.0-prerelease.1");
        assert_eq!(DISPLAY_VERSION, "1.0.0 Prerelease 1");
        let [year, month, day] = BUILD_DATE
            .split('-')
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!([year.len(), month.len(), day.len()], [4, 2, 2]);
        assert!(
            [year, month, day]
                .into_iter()
                .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
        );
        assert!((1..=12).contains(&month.parse::<u8>().unwrap()));
        assert!((1..=31).contains(&day.parse::<u8>().unwrap()));
    }
}
