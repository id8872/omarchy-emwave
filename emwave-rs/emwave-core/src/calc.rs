//! HRV 500 ms resampler, 128-point Hann-windowed FFT/PSD, and HeartMath coherence scoring
//! ported from `hmcalc.dll` (`HeartMath::HMCalc`).

use std::collections::VecDeque;
use std::f64::consts::PI;

/// Number of 500 ms (2 Hz) samples in the sliding FFT window (64 seconds).
pub const WINDOW_SAMPLES: usize = 128;

/// Number of one-sided PSD bins (`WINDOW_SAMPLES / 2 + 1` = 65 bins, 0.0 ..= 1.0 Hz).
pub const SPECTRUM_BINS: usize = WINDOW_SAMPLES / 2 + 1;

/// Frequency resolution per FFT bin: `2.0 Hz / 128 = 0.015625 Hz`.
pub const BIN_HZ: f64 = 2.0 / WINDOW_SAMPLES as f64;

/// Valid IBI clamp range in ms (`get500MSResample`, `ev_1131c378`).
const MIN_IBI_MS: f64 = 333.0;
const MAX_IBI_MS: f64 = 2000.0;

/// HeartMath Challenge Levels (1..=4) with exact thresholds from `hmcalc.dll` (`0x18001c040`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChallengeLevel {
    Low = 1,
    Medium = 2,
    High = 3,
    Highest = 4,
}

impl ChallengeLevel {
    /// Returns `(blue_threshold, green_threshold)` for the raw coherence ratio.
    pub fn thresholds(self) -> (f64, f64) {
        match self {
            ChallengeLevel::Low => (0.599609375, 1.5),
            ChallengeLevel::Medium => (0.900390625, 7.0),
            ChallengeLevel::High => (5.0, 55.0),
            ChallengeLevel::Highest => (55.0, 400.0),
        }
    }

    pub fn from_u8(level: u8) -> Option<Self> {
        match level {
            1 => Some(ChallengeLevel::Low),
            2 => Some(ChallengeLevel::Medium),
            3 => Some(ChallengeLevel::High),
            4 => Some(ChallengeLevel::Highest),
            _ => None,
        }
    }
}

/// Coherence zone corresponding to HeartMath Red / Blue / Green feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoherenceZone {
    Red = 0,
    Blue = 1,
    Green = 2,
}

/// A single IBI measurement with timestamp.
#[derive(Debug, Clone, Copy)]
pub struct IbiSample {
    pub time_sec: f64,
    pub ibi_ms: f64,
    pub is_artifact: bool,
}

/// Coherence score snapshot emitted every 5.0 seconds (10 resampled points).
#[derive(Debug, Clone)]
pub struct CoherenceScore {
    /// Raw coherence ratio (Entrainment Parameter), quantized to 1/1024.
    pub ratio: f64,
    /// Instantaneous Coherence Score: `ln(ratio + 1.0)`.
    pub score: f32,
    /// Cumulative Achievement Score across the session.
    pub achievement_score: f64,
    /// Current Red / Blue / Green zone for the selected `ChallengeLevel`.
    pub zone: CoherenceZone,
    /// Running zone accumulator (Red: -1 floor 0, Blue: +1, Green: +2).
    pub accum_zone_score: i32,
    /// Peak frequency (Hz) found in `[0.03125, 0.265625]` Hz.
    pub peak_hz: f64,
    /// One-sided 65-bin Power Spectral Density (0.0 ..= 1.0 Hz).
    pub psd: [f64; SPECTRUM_BINS],
}

/// Real-time HRV resampler and HeartMath coherence calculator.
#[derive(Debug, Clone)]
pub struct HmCalc {
    level: ChallengeLevel,
    /// Minimum warmup seconds before first score (default 20.0s = 40 samples).
    start_score_sec: f64,
    /// Elapsed beat-time accumulator (seconds).
    elapsed_sec: f64,
    /// Next 500 ms grid timestamp (seconds).
    next_grid_sec: f64,
    /// Previous IBI sample for linear interpolation.
    prev_sample: Option<(f64, f64)>,
    /// Sliding 128-sample (64s) window of 500 ms resampled IBIs.
    window: VecDeque<f64>,
    /// Total 500 ms resampled points produced.
    total_resampled: usize,
    /// Cumulative achievement score.
    achievement_score: f64,
    /// Running zone score accumulator.
    accum_zone_score: i32,
}

impl HmCalc {
    pub fn new(level: ChallengeLevel) -> Self {
        Self {
            level,
            start_score_sec: 20.0,
            elapsed_sec: 0.0,
            next_grid_sec: 0.5,
            prev_sample: None,
            window: VecDeque::with_capacity(WINDOW_SAMPLES),
            total_resampled: 0,
            achievement_score: 0.0,
            accum_zone_score: 0,
        }
    }

    pub fn set_challenge_level(&mut self, level: ChallengeLevel) {
        self.level = level;
    }

    pub fn set_start_score_sec(&mut self, sec: f64) {
        self.start_score_sec = sec;
    }

    /// Feeds one live IBI (in ms) into the 500 ms resampler and returns a new
    /// `CoherenceScore` whenever a 5-second scoring boundary is crossed.
    pub fn push_live_ibi(&mut self, ibi_ms: f64, is_artifact: bool) -> Option<CoherenceScore> {
        let clamped_ibi = if is_artifact || !(MIN_IBI_MS..=MAX_IBI_MS).contains(&ibi_ms) {
            self.prev_sample.map(|(_, v)| v).unwrap_or(800.0)
        } else {
            ibi_ms
        };

        self.elapsed_sec += clamped_ibi / 1000.0;
        let curr = (self.elapsed_sec, clamped_ibi);

        let mut latest_score = None;

        if let Some((t0, v0)) = self.prev_sample {
            let (t1, v1) = curr;
            let dt = (t1 - t0).max(1e-6);

            while self.next_grid_sec <= t1 {
                let frac = ((self.next_grid_sec - t0) / dt).clamp(0.0, 1.0);
                let interp = v0 + frac * (v1 - v0);
                self.next_grid_sec += 0.5;

                if let Some(score) = self.push_resampled_500ms(interp) {
                    latest_score = Some(score);
                }
            }
        } else {
            self.next_grid_sec = (self.elapsed_sec * 2.0).ceil() / 2.0;
        }

        self.prev_sample = Some(curr);
        latest_score
    }

    /// Directly pushes one 500 ms resampled IBI value (ms) into the 64-second sliding window.
    pub fn push_resampled_500ms(&mut self, ibi_ms: f64) -> Option<CoherenceScore> {
        if self.window.len() == WINDOW_SAMPLES {
            self.window.pop_front();
        }
        self.window.push_back(ibi_ms);
        self.total_resampled += 1;

        let warmup_samples = (self.start_score_sec * 2.0).round() as usize;
        if self.total_resampled >= warmup_samples
            && (self.total_resampled - warmup_samples) % 10 == 0
        {
            return Some(self.compute_score());
        }
        None
    }

    /// Computes PSD and HeartMath Coherence Score on the current sliding window
    /// (`FUN_180006b50` + `FUN_1800060d0` + `FUN_180005dd0`).
    pub fn compute_score(&mut self) -> CoherenceScore {
        let psd = compute_window_psd(&self.window);

        // Find local peak in [0.03125 Hz, 0.265625 Hz] -> bins 2..=17
        let min_bin = (0.03125 / BIN_HZ) as usize; // 2
        let max_bin = (0.265625 / BIN_HZ) as usize; // 17

        let mut peak_bin = 0usize;
        let mut peak_val = 0.0f64;
        for i in min_bin..=max_bin.min(SPECTRUM_BINS - 2) {
            if psd[i] > psd[i - 1] && psd[i] > psd[i + 1] && psd[i] > peak_val {
                peak_val = psd[i];
                peak_bin = i;
            }
        }

        let max_04_bin = ((0.4 / BIN_HZ).round() as usize).saturating_sub(1).min(SPECTRUM_BINS - 1);

        let ratio = if peak_bin >= 1 && peak_bin + 1 < SPECTRUM_BINS {
            let peak_power = psd[peak_bin - 1] + psd[peak_bin] + psd[peak_bin + 1];

            let lower_ratio = if peak_bin < 3 {
                1.0
            } else {
                let lower_end = (peak_bin - 2).min(max_04_bin);
                let lower_sum: f64 = psd[1..=lower_end].iter().sum();
                peak_power / lower_sum.max(1.0)
            };

            let upper_start = peak_bin + 2;
            let upper_sum: f64 = if upper_start <= max_04_bin {
                psd[upper_start..=max_04_bin].iter().sum()
            } else {
                0.0
            };
            let upper_ratio = peak_power / upper_sum.max(1.0);

            // Exact quantization from FUN_1800060d0: (int)(val * 1024.0) * 0.0009765625
            let raw = upper_ratio * lower_ratio;
            ((raw * 1024.0) as i32 as f64) / 1024.0
        } else {
            0.0
        };

        let (blue_thresh, green_thresh) = self.level.thresholds();
        let zone = if ratio >= green_thresh {
            self.accum_zone_score += 2;
            CoherenceZone::Green
        } else if ratio >= blue_thresh {
            self.accum_zone_score += 1;
            CoherenceZone::Blue
        } else {
            if self.accum_zone_score > 0 {
                self.accum_zone_score -= 1;
            }
            CoherenceZone::Red
        };

        let score = (ratio + 1.0).ln() as f32;
        self.achievement_score += score as f64;

        CoherenceScore {
            ratio,
            score,
            achievement_score: self.achievement_score,
            zone,
            accum_zone_score: self.accum_zone_score,
            peak_hz: peak_bin as f64 * BIN_HZ,
            psd,
        }
    }
}

/// Applies mean-removal, Hann windowing, center zero-padding to 128 samples, and
/// computes the one-sided 65-bin Power Spectral Density (`FUN_180006910` + `FUN_180005920`).
pub fn compute_window_psd(samples: &VecDeque<f64>) -> [f64; SPECTRUM_BINS] {
    let n = samples.len();
    if n < 2 {
        return [0.0; SPECTRUM_BINS];
    }

    // Subtract mean so DC doesn't leak through Hann window
    let mean = samples.iter().sum::<f64>() / n as f64;

    // Hann window: 0.5 * (1 - cos(2*pi*i / (n - 1)))
    let mut windowed = Vec::with_capacity(n);
    for (i, &v) in samples.iter().enumerate() {
        let w = 0.5 * (1.0 - (2.0 * PI * i as f64 / (n - 1) as f64).cos());
        windowed.push((v - mean) * w);
    }

    // Center zero-pad to 128 samples (FUN_180006580)
    let mut re = [0.0f64; WINDOW_SAMPLES];
    let mut im = [0.0f64; WINDOW_SAMPLES];
    let offset = (WINDOW_SAMPLES - n) / 2;
    for (i, &val) in windowed.iter().enumerate() {
        re[offset + i] = val;
    }

    fft_128(&mut re, &mut im);

    let norm = (WINDOW_SAMPLES as f64) * (WINDOW_SAMPLES as f64 * 0.5);
    let mut psd = [0.0f64; SPECTRUM_BINS];
    for k in 1..SPECTRUM_BINS {
        psd[k] = (re[k] * re[k] + im[k] * im[k]) / norm;
    }
    psd[0] = 0.0; // Explicitly zeroed in FUN_180006b50
    psd
}

/// In-place 128-point radix-2 Cooley-Tukey FFT.
fn fft_128(re: &mut [f64; WINDOW_SAMPLES], im: &mut [f64; WINDOW_SAMPLES]) {
    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..WINDOW_SAMPLES {
        let mut bit = WINDOW_SAMPLES >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2;
    while len <= WINDOW_SAMPLES {
        let half = len / 2;
        let angle = -2.0 * PI / len as f64;
        let w_re = angle.cos();
        let w_im = angle.sin();

        let mut start = 0;
        while start < WINDOW_SAMPLES {
            let mut cur_re = 1.0;
            let mut cur_im = 0.0;
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let t_re = cur_re * re[start + k + half] - cur_im * im[start + k + half];
                let t_im = cur_re * im[start + k + half] + cur_im * re[start + k + half];

                re[start + k] = u_re + t_re;
                im[start + k] = u_im + t_im;
                re[start + k + half] = u_re - t_re;
                im[start + k + half] = u_im - t_im;

                let next_re = cur_re * w_re - cur_im * w_im;
                cur_im = cur_re * w_im + cur_im * w_re;
                cur_re = next_re;
            }
            start += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_01hz_sine_yields_high_green_coherence() {
        let mut calc = HmCalc::new(ChallengeLevel::Medium);
        let mut last = None;

        // 64 seconds (128 samples at 2 Hz) of clean 0.1 Hz coherent HRV wave
        for i in 0..128 {
            let t = i as f64 * 0.5;
            let ibi = 850.0 + 100.0 * (2.0 * PI * 0.1 * t).sin();
            if let Some(s) = calc.push_resampled_500ms(ibi) {
                last = Some(s);
            }
        }

        let score = last.expect("expected coherence score after warmup");
        assert_eq!(score.zone, CoherenceZone::Green);
        assert!(score.ratio > 7.0, "expected high coherence ratio, got {}", score.ratio);
        assert!(
            (score.peak_hz - 0.1).abs() <= 0.02,
            "expected peak near 0.1 Hz, got {} Hz",
            score.peak_hz
        );
    }
}
