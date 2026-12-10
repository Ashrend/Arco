use std::{
    ffi::{c_char, c_void},
    ptr::{self, NonNull},
};

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut CFDictionary;
    fn IOServiceGetMatchingServices(
        port: u32,
        matching: *mut CFDictionary,
        iterator: *mut u32,
    ) -> i32;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        key: *const CFString,
        allocator: *const c_void,
        options: u32,
    ) -> *mut CFType;
}

struct IoObject(u32);

impl Drop for IoObject {
    fn drop(&mut self) {
        // SAFETY: This wrapper owns a nonzero IOKit handle from a create or next call.
        unsafe { IOObjectRelease(self.0) };
    }
}

pub(super) fn gpu_usage() -> Option<f32> {
    let mut iterator = 0;
    // SAFETY: The name is NUL-terminated. On success the returned dictionary is owned.
    let matching = NonNull::new(unsafe { IOServiceMatching(c"IOAccelerator".as_ptr()) })?;
    // SAFETY: The default IOKit port is 0. The call consumes the matching dictionary and writes
    // a retained iterator handle on success.
    let result = unsafe { IOServiceGetMatchingServices(0, matching.as_ptr(), &mut iterator) };
    if result != 0 || iterator == 0 {
        return None;
    }
    let iterator = IoObject(iterator);
    let property = CFString::from_str("PerformanceStatistics");
    let keys = [
        CFString::from_str("Device Utilization %"),
        CFString::from_str("GPU Activity(%)"),
    ];
    std::iter::from_fn(|| {
        // SAFETY: The retained iterator remains live and returns an owned service or zero.
        let service = unsafe { IOIteratorNext(iterator.0) };
        (service != 0).then(|| IoObject(service))
    })
    .filter_map(|service| {
        // SAFETY: The service and key are live. The default allocator is null, and a non-null
        // result is a retained Core Foundation object.
        let value =
            unsafe { IORegistryEntryCreateCFProperty(service.0, &*property, ptr::null(), 0) };
        // SAFETY: The Create call transfers one retained reference. CFRetained takes it
        // without retaining again and releases it once on drop.
        let value = unsafe { CFRetained::from_raw(NonNull::new(value)?) };
        let stats = value.downcast_ref::<CFDictionary>()?;
        // SAFETY: IOKit's PerformanceStatistics registry dictionary uses CFString property
        // names as keys and CF objects as values. The individual values are downcast below.
        let stats = unsafe { stats.cast_unchecked::<CFString, CFType>() };
        keys.iter().find_map(|key| {
            let percent = stats.get(key)?.downcast_ref::<CFNumber>()?.as_f32()?;
            (0. ..=100.).contains(&percent).then_some(percent)
        })
    })
    .reduce(f32::max)
}
