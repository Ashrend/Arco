#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod graphics;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod platform;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod project;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    match platform::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Arcade-Go 无法运行。{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn main() -> std::process::ExitCode {
    eprintln!("Arcade-Go 视口支持 Windows、Linux 和 macOS。");
    std::process::ExitCode::FAILURE
}
