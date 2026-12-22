//! PPG-to-IBI pulse detector ported from `hmppg.dll` (`HMppgSpace::HMppg`).

/// Low-pass RC time constant observed in `hmppg.dll` (`0x180001010`), ~2.0 Hz cutoff.
const LP_RC_SECONDS: f32 = 0.0796178;

/// Default high-pass RC time constant for DC removal (~0.3 Hz cutoff).
const DEFAULT_HP_RC_SECONDS: f64 = 0.5;

/// Valid physiological IBI range (ms) used by `emDesktopSensor.dll` (`0x13b..=0x6b2` -> 315..1714 ms).
pub const MIN_VALID_IBI_MS: i32 = 315;
pub const MAX_VALID_IBI_MS: i32 = 1714;

/// A detected heartbeat from the PPG stream.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatEvent {
    /// Number of PPG samples since the previous detected beat.
    pub delta_samples: u64,
    /// Inter-beat interval in milliseconds.
    pub ibi_ms: i32,
    /// Instantaneous heart rate in BPM.
    pub bpm: f64,
    /// True if `ibi_ms` falls outside `[MIN_VALID_IBI_MS, MAX_VALID_IBI_MS]`.
    pub is_artifact: bool,
}

/// Real-time PPG bandpass filter + hysteresis beat detector.
#[derive(Debug, Clone)]
pub struct HmPpg {
    sample_rate: f64,
    invert: bool,
    threshold: i32,
    hysteresis: i32,
    hp_alpha: f64,
    lp_alpha: f64,
    hp_state: f64,
    prev_x: f64,
    lp_state: f64,
    in_peak: bool,
    sample_index: u64,
    last_beat_index: u64,
    initialized: bool,
}

impl HmPpg {
    /// Creates a new detector with the default `emDesktopSensor.dll` parameters:
    /// `sample_rate = 390.0`, `invert = false`, `threshold = 51`, `hysteresis = 4`.
    pub fn default_emwave() -> Self {
        Self::new(390.0, false, 51, 4)
    }

    pub fn new(sample_rate: f64, invert: bool, threshold: i32, hysteresis: i32) -> Self {
        let mut detector = Self {
            sample_rate,
            invert,
            threshold,
            hysteresis,
            hp_alpha: 0.0,
            lp_alpha: 0.0,
            hp_state: 0.0,
            prev_x: 0.0,
            lp_state: 0.0,
            in_peak: true,
            sample_index: 0,
            last_beat_index: 0,
            initialized: false,
        };
        detector.recompute_coefficients();
        detector
    }

    pub fn set_sample_rate(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
        self.recompute_coefficients();
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    fn recompute_coefficients(&mut self) {
        let dt_f32 = (1.0 / self.sample_rate) as f32;
        let dt = 1.0 / self.sample_rate;
        self.lp_alpha = (dt_f32 / (dt_f32 + LP_RC_SECONDS)) as f64;
        self.hp_alpha = DEFAULT_HP_RC_SECONDS / (DEFAULT_HP_RC_SECONDS + dt);
    }

    /// Feeds one raw PPG sample (`0..=255` from USB HID) and returns `Some(BeatEvent)`
    /// whenever a rising threshold crossing is detected.
    pub fn collect_new_ibi(&mut self, raw_sample: i32) -> Option<BeatEvent> {
        let x = raw_sample as f64;
        if !self.initialized {
            self.prev_x = x;
            self.initialized = true;
        }

        self.sample_index += 1;

        // 1st-order high-pass filter (removes DC offset)
        let hp = self.hp_alpha * (self.hp_state + x - self.prev_x);
        self.prev_x = x;
        self.hp_state = hp;

        // 1st-order low-pass filter (~2 Hz)
        self.lp_state = self.lp_state - self.lp_alpha * (self.lp_state - hp);

        let mut filtered = self.lp_state;
        if self.invert {
            filtered = -filtered;
        }

        let val = filtered as i32;

        if !self.in_peak {
            if val > self.threshold + self.hysteresis {
                self.in_peak = true;
                let prev = self.last_beat_index;
                self.last_beat_index = self.sample_index;

                if prev == 0 {
                    return None;
                }

                let delta_samples = self.sample_index - prev;
                let ibi_ms = ((delta_samples as f64 * 1000.0) / self.sample_rate).round() as i32;
                let bpm = if ibi_ms > 0 { 60_000.0 / ibi_ms as f64 } else { 0.0 };
                let is_artifact = !(MIN_VALID_IBI_MS..=MAX_VALID_IBI_MS).contains(&ibi_ms);

                return Some(BeatEvent {
                    delta_samples,
                    ibi_ms,
                    bpm,
                    is_artifact,
                });
            }
        } else if val < self.threshold - self.hysteresis {
            self.in_peak = false;
        }

        None
    }

    /// Returns the most recent filtered PPG value (useful for plotting).
    pub fn filtered_value(&self) -> f64 {
        if self.invert {
            -self.lp_state
        } else {
            self.lp_state
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn detects_synthetic_60bpm_ppg() {
        let sr = 390.0;
        let mut ppg = HmPpg::new(sr, false, 15, 4);
        let mut beats = Vec::new();

        // 5 seconds of 1.0 Hz (60 BPM) synthetic pulse wave centered at 128, amplitude 60
        for i in 0..(sr as usize * 5) {
            let t = i as f64 / sr;
            let sample = (128.0 + 60.0 * (2.0 * PI * 1.0 * t).sin()).round() as i32;
            if let Some(beat) = ppg.collect_new_ibi(sample) {
                beats.push(beat);
            }
        }

        assert!(beats.len() >= 3, "expected at least 3 beats, got {}", beats.len());
        // Skip the very first beat during HPF startup transient; steady-state beats are ~1000 ms
        for b in beats.iter().skip(1) {
            assert!((b.ibi_ms - 1000).abs() <= 15, "expected ~1000ms IBI, got {}", b.ibi_ms);
            assert!(!b.is_artifact);
        }
    }
}
