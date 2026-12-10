#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod graphics;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod platform;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod project;
#[cfg(any(windows, target_os = "linux", target_os = "macos", test))]
mod version;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn main() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--mcp") {
        return match platform::run_headless_mcp(&args) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("Arco MCP 启动失败。{error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    match platform::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            let message = format!("Arco 无法运行。{error}");
            #[cfg(all(windows, not(debug_assertions)))]
            rfd::MessageDialog::new()
                .set_title("Arco 启动或运行出错")
                .set_level(rfd::MessageLevel::Error)
                .set_description(&message)
                .show();
            #[cfg(not(all(windows, not(debug_assertions))))]
            eprintln!("{message}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn main() -> std::process::ExitCode {
    eprintln!("Arco 视口支持 Windows、Linux 和 macOS。");
    std::process::ExitCode::FAILURE
}
