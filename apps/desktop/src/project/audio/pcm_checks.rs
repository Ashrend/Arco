use super::*;
use arcade_playback::Timeline;

fn fixture() -> PlaybackRequest {
    let chart = arcade_aff::decode(b"-\ntiming(0,120,4);(0,1);hold(0,100,2);hold(25,100,3);\narc(0,100,0,1,s,0,1,0,none,true)[arctap(9),arctap(10)];\narc(9,100,1,1,s,0,0,1,none,false);arc(10,100,0,0,s,0,0,0,none,false);\narc(0,100,0,0,s,0,0,0,chime_wav,true)[arctap(11)];\ntiminggroup(noinput){(30,1);};").unwrap().chart;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/skins/Arcade-Go/Sound/Tap.wav");
    let music = AudioFile::open(path).unwrap();
    PlaybackRequest {
        music: music.clone(),
        analyzed: None,
        source_ms: 0,
        chart_ms: 0,
        end_ms: 35,
        rate: PlaybackRate::Full,
        cues: Timeline::for_aff(&chart).sounds(),
        sounds: SkinSounds::default(),
        effects: BTreeMap::from([("chime_wav".into(), music)]),
        include_start: true,
    }
}

#[test]
fn dense_judgments_and_seeks_mix_at_expected_pcm_frames() {
    let cache = ClipCache::default();
    for (sound, amplitude) in [
        (HitSound::Tap, 0.125),
        (HitSound::Arc, 0.375),
        (HitSound::Custom("chime_wav".into()), 0.625),
    ] {
        cache
            .0
            .lock()
            .unwrap()
            .insert((8000, 1, sound), Arc::from([amplitude]));
    }
    let mut request = fixture();
    for (seek, include_start, rate, expected) in [
        (
            0,
            true,
            PlaybackRate::Full,
            vec![
                (0, 0.125),
                (72, 0.375),
                (80, 0.375),
                (88, 0.625),
                (200, 0.125),
            ],
        ),
        (
            0,
            true,
            PlaybackRate::Half,
            vec![
                (0, 0.125),
                (144, 0.375),
                (160, 0.375),
                (176, 0.625),
                (400, 0.125),
            ],
        ),
        (
            9,
            true,
            PlaybackRate::Full,
            vec![(0, 0.75), (16, 0.625), (128, 0.125)],
        ),
        (
            9,
            false,
            PlaybackRate::Full,
            vec![(8, 0.75), (16, 0.625), (128, 0.125)],
        ),
    ] {
        request.chart_ms = seek;
        request.source_ms = seek;
        request.include_start = include_start;
        request.rate = rate;
        let mut mixer = PcmMixer::open(request.clone(), 8000, 1, &cache, || false).unwrap();
        let mut pcm = vec![Mix::default(); 600];
        for block in pcm.chunks_mut(37) {
            mixer.fill(block);
        }
        let hits: Vec<_> = pcm
            .iter()
            .enumerate()
            .filter(|(_, sample)| sample.effect != 0.)
            .map(|(index, sample)| (index, sample.effect))
            .collect();
        assert_eq!(hits, expected);
    }
}

#[test]
fn analyzed_pcm_seeks_by_source_frame_with_no_music_file() {
    let mut request = fixture();
    request.music.path = request.music.path.join("inaccessible.wav");
    request.cues = Arc::from([]);
    let pcm: Vec<_> = (0..500)
        .flat_map(|i| [i as f32 / 512., -i as f32 / 512.])
        .collect();
    let spectrum = arcade_playback::spectrum::Spectrum::analyze(&pcm, 2, 44_100, || false).unwrap();
    request.analyzed = Some(Arc::new(AnalyzedAudio {
        generation: 1,
        spectrum: Arc::new(spectrum),
        pcm,
        channels: 2,
        sample_rate: 44_100,
        source_label: String::new(),
    }));
    let cache = ClipCache::default();
    let render = |request, hz, channels| {
        let mut mix = PcmMixer::open(request, hz, channels, &cache, || false).unwrap();
        let mut block = [Mix::default(); 96];
        assert_eq!(mix.fill(&mut block), block.len());
        block.map(|sample| sample.music)
    };

    request.source_ms = 3;
    let normal = render(request.clone(), 44_100, 2);
    assert_eq!(normal, request.analyzed.as_ref().unwrap().pcm[264..360]);
    let resampled = render(request.clone(), 48_000, 2);
    assert!(resampled[0] > 0.2);
    assert!(resampled.chunks_exact(2).all(|frame| frame[0] == -frame[1]));
    assert_eq!(
        render(request.clone(), 44_100, 1),
        std::array::from_fn(|i| (i + 132) as f32 / 512.)
    );
    request.source_ms = -1;
    let lead_in = render(request.clone(), 44_100, 2);
    assert_eq!(&lead_in[..90], &[0.; 90]);
    assert_eq!(&lead_in[90..94], &[0., 0., 1. / 512., -1. / 512.]);
    request.source_ms = i64::MAX;
    assert_eq!(render(request, 44_100, 2), [0.; 96]);
}

#[test]
fn arctap_and_missing_named_sound_use_arc_skin() {
    let mut request = fixture();
    request.sounds.arc = Some(request.music.clone());
    let sample = |sound| load_sound(sound, &request.sounds, &request.effects, 8000, 1).unwrap();
    let arc_tap = sample(&HitSound::ArcTap);
    assert!(arc_tap.iter().any(|&value| value != 0.));
    assert_eq!(arc_tap, sample(&HitSound::Arc));
    let missing = HitSound::Custom("missing_wav".into());
    assert_eq!(sample(&missing), arc_tap);
}
