use std::path::Path;

use crate::project::ProjectResult;

/// Opens an existing local file or directory with the system default application.
pub(super) fn open_path(path: &Path) -> ProjectResult<()> {
    let local_path = dunce::canonicalize(path)?;
    opener::open(local_path)?;
    Ok(())
}

#[cfg(windows)]
pub(super) fn wait_for_frame(deadline: std::time::Instant) {
    use std::{
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::null,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SYNCHRONIZATION_SYNCHRONIZE,
        SetWaitableTimer, TIMER_MODIFY_STATE, WaitForSingleObject,
    };

    thread_local! {
        static TIMER: Option<OwnedHandle> = {
            // SAFETY: Null attributes and name create a private, non-inheritable timer.
            let handle = unsafe {
                CreateWaitableTimerExW(
                    null(), null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                    TIMER_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE,
                )
            };
            // SAFETY: A non-null result is a newly owned kernel handle.
            (!handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
        };
    }

    TIMER.with(|timer| {
        let sleep = deadline
            .saturating_duration_since(Instant::now())
            .saturating_sub(Duration::from_micros(400));
        if let Some(timer) = timer
            && !sleep.is_zero()
        {
            let relative = -(sleep.as_nanos().div_ceil(100) as i64);
            let handle = timer.as_raw_handle();
            // SAFETY: The owned timer stays live, the relative time is in 100 ns units,
            // and the one-shot timer has no completion callback.
            unsafe {
                if SetWaitableTimer(handle, &relative, 0, None, null(), 0) != 0 {
                    WaitForSingleObject(handle, 2);
                }
            }
        }
    });
    while Instant::now() < deadline {
        std::hint::spin_loop();
    }
}
