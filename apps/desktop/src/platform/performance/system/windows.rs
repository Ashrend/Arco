use std::{mem::MaybeUninit, ptr::null_mut, slice};

use rustc_hash::FxHashMap;
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::{
        Performance::{
            PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
            PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW,
            PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
        },
        Threading::GetSystemTimes,
    },
};

#[derive(Clone, Copy)]
pub(super) struct CpuTimes {
    idle: u64,
    total: u64,
}

impl CpuTimes {
    pub(super) fn read() -> Option<Self> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: All three output pointers address writable FILETIME values.
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
            return None;
        }
        let ticks =
            |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        Some(Self {
            idle: ticks(idle),
            total: ticks(kernel) + ticks(user),
        })
    }

    pub(super) fn usage_since(self, previous: Self) -> Option<f32> {
        let idle = self.idle.checked_sub(previous.idle)?;
        let total = self.total.checked_sub(previous.total)?;
        let busy = total.checked_sub(idle)?;
        (total > 0).then(|| 100. * (busy as f64 / total as f64) as f32)
    }
}

pub(super) struct GpuCounters {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
    buffer: Vec<MaybeUninit<PDH_FMT_COUNTERVALUE_ITEM_W>>,
}

impl GpuCounters {
    pub(super) fn open() -> Option<Self> {
        let mut query = null_mut();
        // SAFETY: A null source selects realtime counters. The output is writable.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut gpu = Self {
            query,
            counter: null_mut(),
            buffer: Vec::new(),
        };
        let path: Vec<_> = r"\GPU Engine(*)\Utilization Percentage"
            .encode_utf16()
            .chain([0])
            .collect();
        // SAFETY: The owned query is live, the path is NUL-terminated, and the output is writable.
        if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut gpu.counter) } != 0 {
            return None;
        }
        Some(gpu)
    }

    pub(super) fn usage(&mut self) -> Option<f32> {
        // SAFETY: The query and its counter remain live for this call.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        let mut bytes = 0;
        let mut count = 0;
        // SAFETY: A null buffer with zero size requests the required size. Both outputs are writable.
        let result = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                null_mut(),
            )
        };
        if result != PDH_MORE_DATA || bytes == 0 {
            return None;
        }
        let item_size = size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        self.buffer
            .resize_with((bytes as usize).div_ceil(item_size), MaybeUninit::uninit);
        let items = self
            .buffer
            .as_mut_ptr()
            .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: The buffer has item alignment and at least the requested byte size.
        // A successful call writes `count` initialized records and their NUL-terminated names
        // within that buffer. Keep the allocation live while reading either.
        if unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                items,
            )
        } != 0
        {
            return None;
        }
        // SAFETY: On success, the returned byte size fits the allocation and includes all
        // `count` initialized records at the aligned start of the buffer.
        let items = unsafe { slice::from_raw_parts(items, count as usize) };
        let mut engines = FxHashMap::<&[u16], f64>::default();
        for item in items {
            if !matches!(
                item.FmtValue.CStatus,
                PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
            ) {
                continue;
            }
            // SAFETY: PDH populated a valid counter value, formatted as PDH_FMT_DOUBLE.
            let value = unsafe { item.FmtValue.Anonymous.doubleValue };
            if !value.is_finite() || value < 0. {
                continue;
            }
            // SAFETY: PDH returns a NUL-terminated UTF-16 instance name in the live output buffer.
            let name = unsafe {
                let len = (0..)
                    .take_while(|&index| *item.szName.add(index) != 0)
                    .count();
                slice::from_raw_parts(item.szName, len)
            };
            // Drop `pid_<id>_` so every process on the same adapter and engine contributes.
            if let Some(engine) = name.splitn(3, |&unit| unit == u16::from(b'_')).nth(2) {
                *engines.entry(engine).or_default() += value;
            }
        }
        engines
            .into_values()
            .reduce(f64::max)
            .map(|busy| busy.min(100.) as f32)
    }
}

impl Drop for GpuCounters {
    fn drop(&mut self) {
        // SAFETY: This object owns the query. Closing it also releases its counter.
        unsafe { PdhCloseQuery(self.query) };
    }
}
