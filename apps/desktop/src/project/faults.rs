use std::{fmt::Write, path::PathBuf};

use arco_chart::{Chart, ChartFault, ChartTimeMs, FaultKind, scan_faults};

use super::{Project, ProjectResult, write_atomic};

fn reason(kind: FaultKind) -> &'static str {
    match kind {
        FaultKind::HoldDurationNonPositive => "Hold 持续时间 <= 0ms",
        FaultKind::ArcDegenerate => "Arc 持续时间 <= 0ms 且坐标相同",
        FaultKind::DuplicateTap => "Tap 重叠",
        FaultKind::DuplicateArcTap => "ArcTap 重叠",
        FaultKind::HoldTapOverlap => "Hold 与 Tap 重叠",
        FaultKind::HoldOverlap => "Hold 重叠",
        FaultKind::ArcCrossesTiming => "跨越 Timing",
    }
}

impl Project {
    pub fn write_fault_report(&self, chart: &Chart) -> ProjectResult<(PathBuf, usize)> {
        let faults = scan_faults(chart);
        let (contents, count) = format_report(&faults, chart.audio_offset);
        let path = self.data_dir().join("ChartFault.txt");
        std::fs::create_dir_all(self.data_dir())?;
        write_atomic(&path, contents.as_bytes())?;
        Ok((path, count))
    }
}

fn format_report(faults: &[ChartFault], offset: ChartTimeMs) -> (String, usize) {
    let mut text = String::from(
        "错误报告\r\n\t时间(原始)为aff中定义的Timing，便于在aff中搜索\r\n\t时间(偏移)为偏移后时间，便于在Arcade的时间框中直接跳转定位\r\n\r\n",
    );
    let mut count = 0;
    for kind in FaultKind::ALL {
        let mut group = faults.iter().filter(|fault| fault.kind == kind).peekable();
        if group.peek().is_none() {
            continue;
        }
        let _ = write!(text, "{}\r\n", reason(kind));
        for fault in group {
            // The reference formatter concatenates the offset text here.
            let _ = write!(
                text,
                "\t谱面时间:{}\t音频时间:{}{}\r\n",
                fault.timing.0, fault.timing.0, offset.0
            );
            count += 1;
        }
    }
    (text, count)
}
