use super::*;
use arcade_playback::Timeline;

fn fixture() -> PlaybackRequest {
    let chart = arcade_aff::decode(b"-\ntiming(0,120,4);(0,1);hold(0,100,2);hold(25,100,3);\narc(0,100,0,1,s,0,1,0,none,true)[arctap(9),arctap(10)];\narc(9,100,1,1,s,0,0,1,none,false);arc(10,100,0,0,s,0,0,0,none,false);\narc(0,100,0,0,s,0,0,0,chime_wav,true)[arctap(11)];\ntiminggroup(noinput){(30,1);};").unwrap().chart;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/skins/Arcade-Go/Sound/Tap.wav");
    let music = AudioFile::open(path).unwrap();
    PlaybackRequest {
        music: music.clone(),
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
        let mut mixer =
            PcmMixer::open(request.clone(), 8000, 1, &cache, &AtomicBool::new(false)).unwrap();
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
fn arctap_and_missing_named_sound_use_arc_skin() {
    let mut request = fixture();
    request.sounds.arc = Some(request.music.clone());
    let arc_tap = load_sound(&HitSound::ArcTap, &request, 8000, 1).unwrap();
    assert!(arc_tap.iter().any(|&value| value != 0.));
    assert_eq!(
        arc_tap,
        load_sound(&HitSound::Arc, &request, 8000, 1).unwrap()
    );
    let missing = HitSound::Custom("missing_wav".into());
    assert_eq!(load_sound(&missing, &request, 8000, 1).unwrap(), arc_tap);
}
