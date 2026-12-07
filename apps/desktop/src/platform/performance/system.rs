#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, target_os = "linux"))]
mod nvml;
#[cfg(windows)]
mod windows;

use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

#[derive(Default)]
pub(super) struct ResourceSample {
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
    pub ram: Option<u64>,
}

pub(super) struct ResourceSampler {
    samples: Receiver<ResourceSample>,
    _stop: Sender<()>,
}

impl ResourceSampler {
    pub(super) fn start() -> Self {
        let (publish, samples) = mpsc::sync_channel(1);
        let (stop, running) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("performance-sampler".into())
            .spawn(move || {
                let mut system = System::new();
                let pid = Pid::from_u32(std::process::id());
                #[cfg(not(windows))]
                let mut cpu_ready = false;
                #[cfg(windows)]
                let mut previous_cpu = None;
                #[cfg(windows)]
                let mut gpu = windows::GpuCounters::open();
                #[cfg(any(windows, target_os = "linux"))]
                let nvidia = nvml::Nvml::open();
                loop {
                    #[cfg(windows)]
                    let cpu = windows::CpuTimes::read().and_then(|times| {
                        previous_cpu
                            .replace(times)
                            .and_then(|previous| times.usage_since(previous))
                    });
                    #[cfg(not(windows))]
                    let cpu = {
                        system.refresh_cpu_usage();
                        let usage = cpu_ready.then(|| system.global_cpu_usage());
                        cpu_ready = true;
                        usage
                    };
                    system.refresh_processes_specifics(
                        ProcessesToUpdate::Some(&[pid]),
                        true,
                        ProcessRefreshKind::nothing().with_memory().without_tasks(),
                    );
                    #[cfg(windows)]
                    let gpu_usage = gpu
                        .as_mut()
                        .and_then(windows::GpuCounters::usage)
                        .or_else(|| nvidia.as_ref().and_then(nvml::Nvml::usage));
                    #[cfg(target_os = "linux")]
                    let gpu_usage = linux_gpu_usage()
                        .into_iter()
                        .chain(nvidia.as_ref().and_then(nvml::Nvml::usage))
                        .reduce(f32::max);
                    #[cfg(target_os = "macos")]
                    let gpu_usage = macos::gpu_usage();
                    let _ = publish.try_send(ResourceSample {
                        cpu,
                        gpu: gpu_usage,
                        ram: system.process(pid).map(sysinfo::Process::memory),
                    });
                    // Dropping the monitor disconnects the sender and wakes the sampler.
                    if running.recv_timeout(Duration::from_secs(1))
                        != Err(mpsc::RecvTimeoutError::Timeout)
                    {
                        break;
                    }
                }
            });
        Self {
            samples,
            _stop: stop,
        }
    }

    pub(super) fn latest(&self) -> Option<ResourceSample> {
        self.samples.try_iter().last()
    }
}

#[cfg(target_os = "linux")]
fn linux_gpu_usage() -> Option<f32> {
    std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let index = name.to_str()?.strip_prefix("card")?;
            index.parse::<u32>().ok()?;
            let text =
                std::fs::read_to_string(entry.path().join("device/gpu_busy_percent")).ok()?;
            let percent = text.trim().parse::<u8>().ok()?;
            (percent <= 100).then_some(percent)
        })
        .max()
        .map(f32::from)
}
