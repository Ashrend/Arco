use std::{ffi::c_void, ptr};

use libloading::Library;

type Device = *mut c_void;
type Lifecycle = unsafe extern "C" fn() -> i32;
type DeviceCount = unsafe extern "C" fn(*mut u32) -> i32;
type GetDevice = unsafe extern "C" fn(u32, *mut Device) -> i32;
type GetUtilization = unsafe extern "C" fn(Device, *mut Utilization) -> i32;

#[derive(Default)]
#[repr(C)]
struct Utilization {
    gpu: u32,
    memory: u32,
}

pub(super) struct Nvml {
    _library: Library,
    shutdown: Lifecycle,
    device_count: DeviceCount,
    get_device: GetDevice,
    get_utilization: GetUtilization,
}

impl Nvml {
    pub(super) fn open() -> Option<Self> {
        let library = load_library()?;
        // SAFETY: These exported entry points use the signatures from nvml.h, and the loaded
        // driver is retained for the lifetime of the pointers copied into Nvml.
        unsafe {
            let init = *library.get::<Lifecycle>(b"nvmlInit_v2\0").ok()?;
            let shutdown = *library.get(b"nvmlShutdown\0").ok()?;
            let device_count = *library.get(b"nvmlDeviceGetCount_v2\0").ok()?;
            let get_device = *library.get(b"nvmlDeviceGetHandleByIndex_v2\0").ok()?;
            let get_utilization = *library.get(b"nvmlDeviceGetUtilizationRates\0").ok()?;
            if init() != 0 {
                return None;
            }
            Some(Self {
                _library: library,
                shutdown,
                device_count,
                get_device,
                get_utilization,
            })
        }
    }

    pub(super) fn usage(&self) -> Option<f32> {
        let mut count = 0;
        // SAFETY: NVML is initialized while self is live. The output pointer is writable.
        if unsafe { (self.device_count)(&mut count) } != 0 {
            return None;
        }
        (0..count)
            .filter_map(|index| {
                let mut device = ptr::null_mut();
                let mut usage = Utilization::default();
                // SAFETY: The index comes from NVML's device count. Both output values are
                // writable and the device is only used after a successful lookup.
                let success = unsafe {
                    (self.get_device)(index, &mut device) == 0
                        && !device.is_null()
                        && (self.get_utilization)(device, &mut usage) == 0
                };
                (success && usage.gpu <= 100).then_some(usage.gpu)
            })
            .max()
            .map(|usage| usage as f32)
    }
}

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: Each instance owns a successful initialization and still holds the library.
        unsafe { (self.shutdown)() };
    }
}

#[cfg(windows)]
fn load_library() -> Option<Library> {
    use libloading::os::windows::{
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library as WindowsLibrary,
    };

    // SAFETY: Search the system driver location, then NVIDIA's documented legacy driver location.
    unsafe {
        WindowsLibrary::load_with_flags("nvml.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)
            .or_else(|error| {
                let program_files = std::env::var_os("ProgramW6432").ok_or(error)?;
                let path = std::path::PathBuf::from(program_files)
                    .join("NVIDIA Corporation/NVSMI/nvml.dll");
                WindowsLibrary::load_with_flags(
                    path,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            })
            .ok()
            .map(Library::from)
    }
}

#[cfg(target_os = "linux")]
fn load_library() -> Option<Library> {
    // SAFETY: Load the NVIDIA driver's stable NVML soname from the system linker search path.
    unsafe { Library::new("libnvidia-ml.so.1").ok() }
}
