use arcade_chart::{ArcLineType, Chart, ChartTimeMs, EventKind};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HitSound {
    Tap,
    Arc,
    ArcTap,
    Custom(String),
}

#[derive(Clone, Debug)]
pub struct SoundCue {
    pub time: ChartTimeMs,
    pub sound: HitSound,
}

pub(super) fn schedule(chart: &Chart) -> Arc<[SoundCue]> {
    let mut cues = Vec::new();
    for (location, event) in chart.entries() {
        if location
            .group
            .and_then(|g| chart.timing_group(g))
            .is_some_and(|g| g.attributes.no_input())
        {
            continue;
        }
        let mut add = |time, sound| cues.push(SoundCue { time, sound });
        match &event.kind {
            EventKind::Tap(t) => add(t.timing, HitSound::Tap),
            EventKind::Hold(t) => add(t.timing, HitSound::Tap),
            EventKind::Arc(a) => {
                let arc_tap = || {
                    if a.spec.effect.ends_with("_wav") {
                        HitSound::Custom(a.spec.effect.clone())
                    } else {
                        HitSound::ArcTap
                    }
                };
                if a.spec.is_sized_tap() {
                    add(a.spec.timing, arc_tap());
                } else if a.spec.line_type == ArcLineType::Normal
                    && a.spec.timing < a.spec.end_timing
                {
                    add(a.spec.timing, HitSound::Arc);
                }
                for tap in a.taps() {
                    add(tap.timing, arc_tap());
                }
            }
            _ => {}
        }
    }
    cues.sort_by_key(|cue| cue.time);
    cues.into()
}
