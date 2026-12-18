//! Reproduce playback seeks through the same slider, transport and draw code
//! as the window. The fixture feeds a real output device with silent PCM.
use super::*;
use arco_presentation::ui::Action;
use winit::platform::windows::EventLoopBuilderExtWindows;

#[test]
#[ignore = "Windows Vulkan, audio output and packaging/media/fixtures.py --editor"]
fn playing_seek_bar() {
    let mut harness = Harness::default();
    EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap()
        .run_app(&mut harness)
        .unwrap();
    assert!(harness.finished);
    assert!(
        harness.stalls.is_empty(),
        "playback stalls: {:?}",
        harness.stalls
    );
}

#[derive(Default)]
struct Harness {
    finished: bool,
    stalls: Vec<(usize, String)>,
}
impl ApplicationHandler for Harness {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let dir = PathBuf::from(std::env::var_os("ARCO_VIDEO_FIXTURES").unwrap());
        let mut v = ViewportWindow::open_in(
            event_loop,
            Some(dir.join("playing")),
            dir.join("probe-config"),
        )
        .unwrap();
        assert!(v.chart.document.as_ref().unwrap().project.is_some());
        v.messages.clear();
        v.preferences.vsync = false;
        let _ = v
            .window
            .request_inner_size(winit::dpi::PhysicalSize::new(1280, 720));
        let start = Instant::now();
        while v.video_player.current_frame().is_none() {
            v.draw().unwrap();
            v.chart.poll_analysis();
            std::thread::sleep(Duration::from_millis(2));
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{:?}",
                v.video_player.status()
            );
        }
        let layout = v.ui_layout(Instant::now()).unwrap();
        let rect = v.ui_hit_frame(&layout).control_rect(Action::Seek).unwrap();
        let (a, b) = v.chart.seek_bar_range();
        let point = |t: i64| {
            let fraction = (t - a) as f32 / (b - a) as f32;
            let x = rect.x + rect.width * fraction;
            [x, rect.center()[1]].map(|p| (p * layout.scale) as f64)
        };
        v.chart.play(Instant::now());
        let mut rows = String::from("gesture,phase,wall_us,source_ms,pts_us,preview,draw_us\n");
        let mut stalls = Vec::new();
        let mut measure = |v: &mut ViewportWindow,
                           gesture: usize,
                           phase: &str,
                           n: i64,
                           drag: Option<(i64, i64)>| {
            let started = Instant::now();
            let mut last = started;
            let mut prev = v.video_player.current_frame().unwrap().pts_us;
            let mut updates = 0;
            let mut gaps = Vec::new();
            let mut errors = Vec::new();
            let mut draws = Vec::new();
            let mut precise = None;
            let source = v.chart.source_time().0;
            let mut last_source = source;
            let mut frozen_ms = 0;
            let mut rewind_us = 0;
            for i in 1..=n {
                let begin = Instant::now();
                if let Some((from, to)) = drag {
                    v.pointer = Some(point(from + (to - from) * i / n));
                    v.ui_motion();
                }
                v.chart.poll_analysis();
                v.draw().unwrap();
                let elapsed = begin.elapsed().as_micros();
                draws.push(elapsed);
                assert!(v.chart.is_playing());
                let t = v.chart.source_time().0;
                let f = v
                    .video_player
                    .current_frame()
                    .unwrap_or_else(|| panic!("{:?}", v.video_player.status()));
                let error = f.pts_us.abs_diff(t * 1000);
                errors.push(error);
                if f.pts_us != prev {
                    // A backwards seek itself can move the image earlier.
                    // Once near the playhead, returning to an old GOP is a bug.
                    if drag.is_none() && prev <= t * 1000 + 150_000 {
                        rewind_us = rewind_us.max(prev - f.pts_us);
                    }
                    gaps.push(last.elapsed().as_micros());
                    last = Instant::now();
                    prev = f.pts_us;
                    last_source = t;
                    updates += 1;
                } else if drag.is_none() {
                    frozen_ms = frozen_ms.max(t - last_source);
                }
                if !f.preview && error <= 50_000 {
                    precise.get_or_insert(started.elapsed().as_millis());
                }
                use std::fmt::Write;
                writeln!(
                    rows,
                    "{gesture},{phase},{},{t},{},{},{elapsed}",
                    started.elapsed().as_micros(),
                    f.pts_us,
                    f.preview
                )
                .unwrap();
                std::thread::sleep(
                    (started + Duration::from_secs_f64(i as f64 / 120.))
                        .saturating_duration_since(Instant::now()),
                );
            }
            gaps.push(last.elapsed().as_micros());
            let end_error = *errors.last().unwrap();
            draws.sort_unstable();
            errors.sort_unstable();
            let gap = *gaps.iter().max().unwrap() / 1000;
            let end = v.chart.source_time().0;
            eprintln!(
                "#{gesture} {phase} chart {source}->{end} updates={updates}/{n} gap={gap}ms frozen={frozen_ms}ms rewind={rewind_us}us p95_error={}ms first_full={precise:?} draw_p95={}us",
                errors[errors.len() * 95 / 100] / 1000,
                draws[draws.len() * 95 / 100]
            );
            if matches!(phase, "release" | "hold")
                && (end - source < n * 4
                    || updates < n / 4
                    || precise.is_none()
                    || gap > 150
                    || frozen_ms > 90
                    || rewind_us > 16_667
                    || end_error > 50_000
                    || matches!(gesture, 3..=6) && errors[errors.len() * 95 / 100] > 160_000)
            {
                stalls.push((gesture, phase.to_owned()));
            }
        };
        measure(&mut v, 0, "playing", 120, None);
        let status = v.chart.audio_status().expect("an active audio device");
        eprintln!(
            "audio={} rate={} latency={:?}",
            status.api, status.sample_rate, status.output_latency
        );
        for (idx, (from, to, n, hold)) in [
            (1000, 3900, 100, 0),
            (3900, 1810, 90, 0),
            (1810, 18900, 30, 0),
            (18900, 8890, 26, 60),
            (8890, 36900, 1, 0),
            (36900, 11850, 45, 0),
            (11850, 19700, 90, 0),
            (20600, 19990, 30, 0),
            (20900, 48300, 1, 0),
            (49200, 31600, 50, 0),
            (32500, 31900, 20, 60),
        ]
        .into_iter()
        .enumerate()
        {
            if idx == 10 {
                v.preferences.audio_sync_mode = crate::project::AudioSyncMode::FollowAudio;
                v.chart.configure(&v.preferences);
            }
            v.pointer = Some(point(from));
            assert!(v.ui_left(true));
            assert!(v.dragging_seek_bar());
            measure(&mut v, idx + 1, "drag", n, Some((from, to)));
            if hold > 0 {
                measure(&mut v, idx + 1, "hold", hold, None);
            }
            v.ui_pointer_released();
            v.ui_left(false);
            assert!(!v.dragging_seek_bar());
            measure(&mut v, idx + 1, "release", 120, None);
        }
        eprintln!("underruns={}", v.chart.audio_status().unwrap().underruns);
        v.chart.pause(Instant::now());
        std::fs::write(dir.join("playing-window.csv"), rows).unwrap();
        self.stalls = stalls;
        self.finished = true;
        event_loop.exit();
    }
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}
