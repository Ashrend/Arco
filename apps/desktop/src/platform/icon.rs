use std::error::Error;
use winit::window::WindowAttributes;

#[cfg(windows)]
pub(super) fn window_attributes() -> Result<WindowAttributes, Box<dyn Error>> {
    use winit::{
        dpi::PhysicalSize,
        platform::windows::{IconExtWindows, WindowAttributesExtWindows},
        window::Icon,
    };

    // winresource registers the application's icon group as resource 1.
    let small = Icon::from_resource(1, Some(PhysicalSize::new(16, 16)))?;
    let large = Icon::from_resource(1, Some(PhysicalSize::new(48, 48)))?;
    Ok(WindowAttributes::default()
        .with_window_icon(Some(small))
        .with_taskbar_icon(Some(large)))
}

#[cfg(target_os = "linux")]
pub(super) fn window_attributes() -> Result<WindowAttributes, Box<dyn Error>> {
    use winit::{platform::wayland::WindowAttributesExtWayland, window::Icon};

    let rgba = image::load_from_memory(include_bytes!("../../icons/arcade-go.png"))?.into_rgba8();
    let (width, height) = rgba.dimensions();
    let icon = Icon::from_rgba(rgba.into_raw(), width, height)?;
    // The shared application name also identifies the bundled desktop entry on Wayland.
    Ok(WindowAttributes::default()
        .with_name("arcade-go", "arcade-go")
        .with_window_icon(Some(icon)))
}

#[cfg(target_os = "macos")]
pub(super) fn window_attributes() -> Result<WindowAttributes, Box<dyn Error>> {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let main = MainThreadMarker::new().ok_or("application icon requires the main thread")?;
    let data = NSData::with_bytes(include_bytes!("../../icons/arcade-go.icns"));
    let image = NSImage::initWithData(NSImage::alloc(), &data).ok_or("invalid application icon")?;
    // SAFETY: a valid, non-nil NSImage is passed on the AppKit main thread.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(Some(&image)) };
    Ok(WindowAttributes::default())
}
