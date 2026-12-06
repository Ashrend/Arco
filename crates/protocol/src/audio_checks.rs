use arcade_chart::{Chart, ChartTimeMs, EventKind, GroundLane, Tap};
use arcade_editor::ChartOp;
use arcade_playback::{Timeline, spectrum::Spectrum};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::{
    AgentPermissionMode, AudioInfo, AudioProvider, ClipRequest, HeadlessSession, PcmClip,
    decode_rgba_png,
};

const RATE: u32 = 16_000;

struct Synthetic {
    pcm: Vec<f32>,
    spectrum: Spectrum,
}

impl Synthetic {
    fn new() -> Self {
        let mut pcm: Vec<_> = (0..RATE * 2)
            .map(|i| (i as f32 * std::f32::consts::TAU * 125. / RATE as f32).sin() * 0.01)
            .collect();
        // Decaying high-frequency burst at source 1112 ms (= chart 1000 ms).
        for i in 0..96 {
            pcm[17_792 + i] += 0.85 * [1., 0., -1., 0.][i % 4] * (1. - i as f32 / 96.);
        }
        let spectrum = Spectrum::analyze(&pcm, 1, RATE, || false).unwrap();
        Self { pcm, spectrum }
    }
}

impl AudioProvider for Synthetic {
    fn info(&self, chart: &Chart) -> AudioInfo {
        AudioInfo {
            sample_rate: RATE,
            channels: 1,
            duration_ms: 2000,
            source_label: "synthetic.wav".into(),
            audio_offset_ms: chart.audio_offset.0,
            global_offset_ms: 12,
            has_hitsounds: true,
            has_spectrum: true,
        }
    }

    fn clip(
        &self,
        chart: &Chart,
        timeline: &Timeline,
        request: ClipRequest,
    ) -> Result<PcmClip, String> {
        let rate = request.playback_rate()?;
        let offset = self.info(chart).source_offset_ms();
        let frames = rate.frames_until(
            i64::from(request.end_ms - request.start_ms),
            request.sample_rate,
        );
        let channels = if request.mono { 1 } else { 2 };
        let hits = timeline.sounds();
        let mut output = PcmClip {
            sample_rate: request.sample_rate,
            channels,
            samples: Vec::new(),
            mixed_hitsounds: 0,
        };
        for frame in 0..frames {
            let time = i64::from(request.start_ms) + rate.frame_millis(frame, request.sample_rate);
            let source = (time + offset) * i64::from(RATE) / 1000;
            let music = usize::try_from(source)
                .ok()
                .and_then(|index| self.pcm.get(index))
                .copied()
                .unwrap_or(0.);
            output.samples.extend(std::iter::repeat_n(
                music * request.music_gain,
                usize::from(channels),
            ));
        }
        for hit in hits.iter().filter(|hit| {
            request.mix_hitsounds
                && (i64::from(request.start_ms)..i64::from(request.end_ms)).contains(&hit.time.0)
        }) {
            let start = rate.frames_until(
                hit.time.0 - i64::from(request.start_ms),
                request.sample_rate,
            ) as usize
                * usize::from(channels);
            if let Some(tail) = output.samples.get_mut(start..) {
                for sample in tail.iter_mut().take(20) {
                    *sample += request.hitsound_gain;
                }
                output.mixed_hitsounds += 1;
            }
        }
        Ok(output)
    }

    fn spectrum(&self) -> Option<&Spectrum> {
        Some(&self.spectrum)
    }
}

fn session(permission: AgentPermissionMode) -> HeadlessSession {
    let chart = arcade_aff::decode(b"AudioOffset:100\n-\ntiming(0,120,4);\n(1012,1);\n")
        .unwrap()
        .chart;
    HeadlessSession::new(chart, permission).unwrap()
}

fn rpc(session: &mut HeadlessSession, method: &str, params: Value) -> Value {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let response: Value =
        serde_json::from_str(&session.handle_json(&message.to_string()).unwrap()).unwrap();
    response["result"].clone()
}

fn tool(session: &mut HeadlessSession, name: &str, arguments: Value) -> Value {
    rpc(
        session,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
}

fn media(result: &Value, kind: &str, mime: &str) -> Vec<u8> {
    let block = result["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == kind)
        .unwrap();
    assert_eq!(block["mimeType"], mime);
    STANDARD.decode(block["data"].as_str().unwrap()).unwrap()
}

#[test]
fn mcp_audio_metadata_negotiation_wav_and_legacy_png() {
    let mut session = session(AgentPermissionMode::FullEdit);
    let info = tool(&mut session, "audio_info", json!({}));
    assert_eq!(info["isError"], true);
    assert_eq!(info["structuredContent"]["loaded"], false);
    session.audio = Some(Box::new(Synthetic::new()));
    let info = tool(&mut session, "audio_info", json!({}));
    let data = &info["structuredContent"];
    assert_eq!(data["loaded"], true);
    assert_eq!(data["has_spectrum"], true);
    assert_eq!(data["audio_offset_ms"], 100);
    assert_eq!(data["global_offset_ms"], 12);
    assert_eq!(data["duration_ms"], 2000);
    let args = json!({"start_ms": -150, "end_ms": 150, "sample_rate": 22050, "mono": false, "rate": 0.75, "include_spectrogram_png": true});
    for version in ["2024-11-05", "2025-03-26"] {
        let init = rpc(
            &mut session,
            "initialize",
            json!({"protocolVersion": version}),
        );
        assert_eq!(init["protocolVersion"], version);
        let result = tool(&mut session, "audio_clip", args.clone());
        assert!(result.get("isError").is_none(), "{result}");
        let png = media(&result, "image", "image/png");
        let (width, height, _) = decode_rgba_png(&png).unwrap();
        assert_eq!([width, height], [768, 316]);
        if version == "2025-03-26" {
            let wav = media(&result, "audio", "audio/wav");
            assert_eq!(
                (&wav[..4], &wav[8..12], &wav[36..40]),
                (&b"RIFF"[..], &b"WAVE"[..], &b"data"[..])
            );
            assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 2);
            assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
            assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 22050);
            assert_eq!((wav.len() - 44) / 4, 8820);
            assert_eq!(result["structuredContent"]["bytes"], wav.len());
            assert!(wav[44..44 + 4 * 1100].iter().all(|&b| b == 0));
        } else {
            assert_eq!(result["content"].as_array().unwrap().len(), 2);
            assert_eq!(result["structuredContent"]["native_audio"], false);
        }
    }
    for args in [
        json!({"start_ms": 500, "end_ms": 500}),
        json!({"start_ms": 0, "end_ms": 30001}),
        json!({"start_ms": 0, "end_ms": 200, "rate": 0.25}),
        json!({"start_ms": 0, "end_ms": 200, "sample_rate": 96000}),
    ] {
        assert_eq!(tool(&mut session, "audio_clip", args)["isError"], true);
    }
}

#[test]
fn staged_hits_are_audible_and_onsets_use_chart_time() {
    let mut session = session(AgentPermissionMode::ProposeOnly);
    session.audio = Some(Box::new(Synthetic::new()));
    let op = ChartOp::CreateEvent {
        group: None,
        kind: EventKind::Tap(Tap {
            timing: ChartTimeMs(550),
            lane: GroundLane::Number(3),
        }),
    };
    let proposal = tool(&mut session, "transaction_propose", json!({"ops": [op]}));
    assert!(proposal.get("isError").is_none(), "{proposal}");
    let start = 500;
    let end = 600;
    let staged = tool(
        &mut session,
        "audio_clip",
        json!({"start_ms": start, "end_ms": end, "mix_hitsounds": true}),
    );
    let committed = tool(
        &mut session,
        "audio_clip",
        json!({"start_ms": start, "end_ms": end, "mix_hitsounds": true, "include_staging": false}),
    );
    let a = media(&staged, "audio", "audio/wav");
    let b = media(&committed, "audio", "audio/wav");
    let sample = |wav: &[u8], frame: usize| {
        i16::from_le_bytes(wav[44 + frame * 2..46 + frame * 2].try_into().unwrap())
    };
    assert_eq!(sample(&a, 790), sample(&b, 790));
    assert!(sample(&a, 800) > 20_000 && sample(&b, 800).abs() < 1000);
    assert_eq!(staged["structuredContent"]["note_count"], 1);
    assert_eq!(committed["structuredContent"]["note_count"], 0);
    assert!(session.editor.staging().is_some());
    assert_eq!(session.editor.revision(), 0);

    let analysis = tool(
        &mut session,
        "audio_analyze_window",
        json!({"start_ms": 900, "end_ms": 1100, "snap_subdivision": 4}),
    );
    let content = &analysis["structuredContent"];
    let onsets = content["onsets"].as_array().unwrap();
    let onset = onsets
        .iter()
        .max_by(|a, b| {
            a["strength"]
                .as_f64()
                .unwrap()
                .total_cmp(&b["strength"].as_f64().unwrap())
        })
        .unwrap();
    let time = onset["time_ms"].as_i64().unwrap();
    assert!((time - 1000).abs() <= 8, "{onsets:?}");
    assert_eq!(onset["snapped_ms"], 1000);
    assert_eq!(onset["nearest_note_delta_ms"], 1012 - time);
    assert!(onset["band_ratios"]["high"].as_f64().unwrap() > 0.7);
    assert!(content["rms_db"].as_f64().unwrap() > -40.);
}
