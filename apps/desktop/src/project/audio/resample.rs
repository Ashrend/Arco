use rodio::{ChannelCount, SampleRate, Source, source::UniformSourceIterator};
use std::{collections::VecDeque, f64::consts::PI, time::Duration};

const RADIUS: usize = 32;
const TAPS: usize = 2 * RADIUS;
const PHASES: usize = 256;

pub(super) fn convert(
    source: impl Source<Item = f32> + Send + 'static,
    channels: u16,
    to: u32,
) -> Box<dyn Iterator<Item = f32> + Send> {
    let rate = source.sample_rate();
    let from = rate.get();
    // Use Rodio for channel mapping. Its sample-rate converter bypasses matching rates.
    let input =
        UniformSourceIterator::new(DecoderSpans(source), channels.try_into().unwrap(), rate);
    if from == to {
        Box::new(input)
    } else {
        Box::new(Sinc::new(input, usize::from(channels), from, to))
    }
}

struct DecoderSpans<S>(S);

impl<S: Source> Iterator for DecoderSpans<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        self.0.next()
    }
}

impl<S: Source> Source for DecoderSpans<S> {
    fn current_span_len(&self) -> Option<usize> {
        match self.0.current_span_len() {
            // Vorbis can start with an empty decoded packet. Let Rodio pull one frame so the
            // decoder advances to the first PCM packet before Rodio reads the next span length.
            Some(0) => Some(usize::from(self.channels().get())),
            other => other,
        }
    }

    fn channels(&self) -> ChannelCount {
        self.0.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.0.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.0.total_duration()
    }
}

/// Windowed-sinc conversion with a shared phase for all channels. Future samples are read
/// while preparing PCM, so the filter is centred on each output timestamp.
struct Sinc<I> {
    input: I,
    samples: VecDeque<f32>,
    coefficients: Vec<[f32; TAPS]>,
    output: Vec<f32>,
    channel: usize,
    from: u64,
    to: u64,
    phase: u64,
    position: u64,
    read_frames: u64,
    end: Option<u64>,
}

impl<I: Iterator<Item = f32>> Sinc<I> {
    fn new(input: I, channels: usize, from: u32, to: u32) -> Self {
        let cutoff = (f64::from(to) / f64::from(from)).min(1.0) * 0.94;
        let coefficients = (0..PHASES)
            .map(|phase| {
                let fraction = phase as f64 / PHASES as f64;
                let weights: [f64; TAPS] = std::array::from_fn(|tap| {
                    let distance = tap as f64 - (RADIUS - 1) as f64 - fraction;
                    let angle = PI * distance / RADIUS as f64;
                    let window = 0.42 + 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos();
                    let x = PI * distance * cutoff;
                    cutoff * window * if x == 0.0 { 1.0 } else { x.sin() / x }
                });
                let gain: f64 = weights.iter().sum();
                weights.map(|weight| (weight / gain) as f32)
            })
            .collect();
        let mut converter = Self {
            input,
            samples: VecDeque::with_capacity(TAPS * channels),
            coefficients,
            output: vec![0.0; channels],
            channel: channels,
            from: u64::from(from),
            to: u64::from(to),
            phase: 0,
            position: 0,
            read_frames: 0,
            end: None,
        };
        converter.samples.resize((RADIUS - 1) * channels, 0.0);
        for _ in 0..=RADIUS {
            converter.read_frame();
        }
        converter
    }

    fn read_frame(&mut self) {
        if self.end.is_some() {
            self.samples
                .extend(std::iter::repeat_n(0.0, self.output.len()));
        } else if let Some(first) = self.input.next() {
            self.samples.push_back(first);
            for _ in 1..self.output.len() {
                self.samples
                    .push_back(self.input.next().unwrap_or_default());
            }
            self.read_frames += 1;
        } else {
            self.end = Some(self.read_frames);
            self.samples
                .extend(std::iter::repeat_n(0.0, self.output.len()));
        }
    }

    fn render_frame(&mut self) {
        let phase = (self.phase * PHASES as u64 / self.to) as usize;
        let weights = &self.coefficients[phase];
        let channels = self.output.len();
        let (first, second) = self.samples.as_slices();
        for (channel, output) in self.output.iter_mut().enumerate() {
            let rest = (channel + channels - first.len() % channels) % channels;
            let samples = first
                .iter()
                .skip(channel)
                .step_by(channels)
                .chain(second.iter().skip(rest).step_by(channels));
            *output = weights
                .iter()
                .zip(samples)
                .map(|(weight, sample)| weight * sample)
                .sum();
        }
        self.phase += self.from;
        let whole = self.phase / self.to;
        self.phase %= self.to;
        self.position += whole;
        for _ in 0..whole {
            self.samples.drain(..channels);
            self.read_frame();
        }
        self.channel = 0;
    }
}

impl<I: Iterator<Item = f32>> Iterator for Sinc<I> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.channel == self.output.len() {
            if self.end.is_some_and(|end| self.position >= end) {
                return None;
            }
            self.render_frame();
        }
        let sample = self.output[self.channel];
        self.channel += 1;
        Some(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_first_frame_after_an_empty_vorbis_packet() {
        struct EmptyFirstSpan {
            samples: std::array::IntoIter<f32, 4>,
            started: bool,
        }

        impl Iterator for EmptyFirstSpan {
            type Item = f32;

            fn next(&mut self) -> Option<f32> {
                self.started = true;
                self.samples.next()
            }
        }

        impl Source for EmptyFirstSpan {
            fn current_span_len(&self) -> Option<usize> {
                Some(if self.started { self.samples.len() } else { 0 })
            }

            fn channels(&self) -> ChannelCount {
                ChannelCount::new(2).unwrap()
            }

            fn sample_rate(&self) -> SampleRate {
                SampleRate::new(48_000).unwrap()
            }

            fn total_duration(&self) -> Option<Duration> {
                None
            }
        }

        let samples = [0.25, -0.25, 0.5, -0.5];
        let source = || EmptyFirstSpan {
            samples: samples.into_iter(),
            started: false,
        };
        assert_eq!(convert(source(), 2, 48_000).collect::<Vec<_>>(), samples);
        let reference =
            rodio::buffer::SamplesBuffer::new(source().channels(), source().sample_rate(), samples);
        assert_eq!(
            convert(source(), 2, 96_000).collect::<Vec<_>>(),
            convert(reference, 2, 96_000).collect::<Vec<_>>()
        );
    }

    #[test]
    fn downsampling_preserves_passband_and_rejects_aliases() {
        let tone = |hz: f64| {
            let input =
                (0..9600).map(move |frame| (2.0 * PI * hz * frame as f64 / 96_000.0).sin() as f32);
            let samples: Vec<_> = Sinc::new(input, 1, 96_000, 48_000).collect();
            assert_eq!(samples.len(), 4800);
            let steady = &samples[128..samples.len() - 128];
            (steady.iter().map(|&sample| sample * sample).sum::<f32>() / steady.len() as f32).sqrt()
        };
        assert!((tone(12_000.0) - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.005);
        assert!(tone(30_000.0) < 0.005);
    }

    #[test]
    fn fractional_conversion_keeps_stereo_phase_and_frame_count() {
        let input = (0..441).flat_map(|frame| {
            let sample = (frame as f32 * 0.21).sin();
            [sample, -sample]
        });
        let samples: Vec<_> = Sinc::new(input, 2, 44_100, 48_000).collect();
        assert_eq!(samples.len(), 480 * 2);
        assert!(samples.chunks_exact(2).all(|frame| frame[0] == -frame[1]));
    }
}
