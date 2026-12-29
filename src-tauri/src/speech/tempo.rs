//! Speech that is played faster at its own pitch.
//!
//! Based on `src-tauri/src/speech/tempo.rs` of ChessRiddle Studio, Copyright (C) 2026 Felix Beck, GPL-3.0. Changed on
//! 2026-12-29: only the words of the comments and names.
//!
//! The voice follows a speed of its own only loosely, so it always speaks at its usual one. Here its samples are shortened, by
//! overlapping windows that are taken where they continue the one before best (WSOLA).

use std::ops::Range;

/// One window: long enough for two periods of a low voice.
const WINDOW_MS: usize = 30;
/// How far from its even place a window may be taken: a period of a low voice.
const SEARCH_MS: usize = 12;

/// `samples` (mono, at `sample_rate`) in `1 / speed` of their time, at the same pitch. A `speed`
/// of 1.0 or less, and speech shorter than a window, comes back as it is.
pub(super) fn shorten(samples: Vec<f32>, sample_rate: u32, speed: f32) -> Vec<f32> {
    let rate = sample_rate as usize;
    let hop = rate * WINDOW_MS / 1000 / 2;
    let window = hop * 2;
    let search = rate * SEARCH_MS / 1000;
    // Written so that a NaN is no speed to shorten by.
    let is_faster = speed > 1.0;
    if !is_faster || hop == 0 || samples.len() <= window + search {
        return samples;
    }
    let length = (samples.len() as f64 / f64::from(speed)) as usize;
    let fade: Vec<f32> = (0..hop)
        .map(|i| (0.5 - 0.5 * (std::f64::consts::PI * i as f64 / hop as f64).cos()) as f32)
        .collect();
    let last_start = samples.len() - window;
    let mut out = Vec::with_capacity(length + window);
    out.extend_from_slice(&samples[..hop]);
    // Where the window before was taken; its second half fades into the next one's first.
    let mut taken = 0;
    while out.len() < length {
        let ideal = ((out.len() as f64 * f64::from(speed)) as usize).min(last_start);
        let candidates = ideal.saturating_sub(search)..(ideal + search).min(last_start) + 1;
        let tail = &samples[taken + hop..taken + window];
        let next = best_continuation(&samples, tail, candidates);
        let head = &samples[next..next + hop];
        out.extend(
            tail.iter()
                .zip(head)
                .zip(&fade)
                .map(|((old, new), rise)| old * (1.0 - rise) + new * rise),
        );
        taken = next;
    }
    out.truncate(length);
    out
}

/// The start among `candidates` whose samples are most like `tail`, by normalized correlation.
fn best_continuation(samples: &[f32], tail: &[f32], candidates: Range<usize>) -> usize {
    let mut best = (f32::NEG_INFINITY, candidates.start);
    for start in candidates {
        let (product, energy) = tail
            .iter()
            .zip(&samples[start..start + tail.len()])
            .fold((0.0f32, 0.0f32), |(product, energy), (a, b)| {
                (product + a * b, energy + b * b)
            });
        let likeness = product / (energy + 1e-9).sqrt();
        if likeness > best.0 {
            best = (likeness, start);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 22_050;

    fn tone(hertz: f32, seconds: f32) -> Vec<f32> {
        (0..(RATE as f32 * seconds) as usize)
            .map(|i| (std::f32::consts::TAU * hertz * i as f32 / RATE as f32).sin())
            .collect()
    }

    /// How often the signal rises through zero in a second: a tone's pitch.
    fn pitch(samples: &[f32]) -> f32 {
        let rises = samples
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        rises as f32 * RATE as f32 / samples.len() as f32
    }

    #[test]
    fn speech_takes_its_share_of_the_time_at_the_same_pitch_and_level() {
        let voice = tone(180.0, 2.0);
        for speed in [1.25, 2.0, 3.0] {
            let fast = shorten(voice.clone(), RATE, speed);
            let expected = voice.len() as f32 / speed;
            assert!(
                (fast.len() as f32 - expected).abs() <= 1.0,
                "{speed}: {} samples",
                fast.len()
            );
            assert!(
                (pitch(&fast) - 180.0).abs() < 4.0,
                "{speed}: {} Hz",
                pitch(&fast)
            );
            // Windows that did not continue each other would cancel out in places.
            for part in fast.as_chunks::<{ RATE as usize / 50 }>().0 {
                let peak = part
                    .iter()
                    .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
                assert!((0.9..=1.05).contains(&peak), "{speed}: peak {peak}");
            }
        }
    }

    #[test]
    fn the_end_of_the_speech_is_kept() {
        // Silence, then a tone in the last quarter: it must still be there, as a quarter.
        let mut voice = vec![0.0; RATE as usize * 3 / 2];
        voice.extend(tone(180.0, 0.5));
        let fast = shorten(voice, RATE, 3.0);
        let loud = fast.iter().rposition(|sample| sample.abs() > 0.5).unwrap();
        assert!(fast.len() - loud < RATE as usize / 100);
        let first = fast.iter().position(|sample| sample.abs() > 0.5).unwrap();
        assert!((first as f32 / fast.len() as f32 - 0.75).abs() < 0.04);
    }

    #[test]
    fn normal_and_slower_speech_and_scraps_stay_as_they_are() {
        let voice = tone(180.0, 0.5);
        for speed in [0.5, 1.0, f32::NAN] {
            assert_eq!(shorten(voice.clone(), RATE, speed), voice);
        }
        for scrap in [Vec::new(), vec![0.3; 100]] {
            assert_eq!(shorten(scrap.clone(), RATE, 3.0), scrap);
        }
    }
}
