fn main() {
    const ICON: &str = "icons/arco.ico";
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    let build_date = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.parse().ok())
        .and_then(utc_date)
        .unwrap_or_else(|| {
            let seconds = std::time::SystemTime::UNIX_EPOCH
                .elapsed()
                .expect("system clock after Unix epoch")
                .as_secs() as i64;
            utc_date(seconds).expect("system date in four-digit year range")
        });
    println!("cargo:rustc-env=ARCO_BUILD_DATE={build_date}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set("ProductName", "Arco")
            .set("FileDescription", "Arco 谱面编辑器")
            .set("OriginalFilename", "Arco.exe")
            .set_icon(ICON)
            .compile()
            .expect("embed Arco executable icon");
    }
}

fn utc_date(seconds: i64) -> Option<String> {
    // Split days since the civil epoch into Gregorian 400-year cycles.
    let days = seconds.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 {
        march_month + 3
    } else {
        march_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (0..=9999)
        .contains(&year)
        .then(|| format!("{year:04}-{month:02}-{day:02}"))
}
