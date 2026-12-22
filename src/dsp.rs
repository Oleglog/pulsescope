use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::f32::consts::PI;
use std::sync::Arc;

pub const FFT_SIZE: usize = 1024;
pub const NUM_BANDS: usize = 48;

#[inline]
fn exp_smooth_factor(speed: f32, dt: f32) -> f32 {
    1.0 - (-speed * dt.max(0.0)).exp()
}

pub struct SpectrumAnalyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    fft_buf: Vec<Complex<f32>>,
    fft_scratch: Vec<Complex<f32>>,
    cached_sr: u32,
    band_cfg: [(usize, usize, f32); NUM_BANDS],
    pow068_lut: [f32; 257],
    pub bands: [f32; NUM_BANDS],
    pub peaks: [f32; NUM_BANDS],
    peak_vel: [f32; NUM_BANDS],
    peak_hold: [f32; NUM_BANDS],
    prev_norm: [f32; NUM_BANDS],
    pub bass: f32,
    pub energy: f32,
    agc_peak: f32,
    phase: f32,
}

impl SpectrumAnalyzer {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let scratch_len = fft.get_inplace_scratch_len();
        let mut window = Vec::with_capacity(FFT_SIZE);
        for i in 0..FFT_SIZE {
            let w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos());
            window.push(w);
        }
        let mut pow068_lut = [0.0f32; 257];
        for (i, slot) in pow068_lut.iter_mut().enumerate() {
            *slot = (i as f32 / 256.0).powf(0.68);
        }
        let mut me = Self {
            fft,
            window,
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            fft_scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            cached_sr: 0,
            band_cfg: [(1, 2, 1.0); NUM_BANDS],
            pow068_lut,
            bands: [0.0; NUM_BANDS],
            peaks: [0.0; NUM_BANDS],
            peak_vel: [0.0; NUM_BANDS],
            peak_hold: [0.0; NUM_BANDS],
            prev_norm: [0.0; NUM_BANDS],
            bass: 0.0,
            energy: 0.0,
            agc_peak: 0.05,
            phase: 0.0,
        };
        me.rebuild_band_cfg(48_000);
        me
    }

    fn rebuild_band_cfg(&mut self, sample_rate: u32) {
        let sr_u32 = sample_rate.max(8_000);
        self.cached_sr = sr_u32;
        let sr = sr_u32 as f32;
        let min_freq = 36.0f32;
        let max_freq = (sr * 0.45).min(16_000.0);
        let ratio = (max_freq / min_freq).powf(1.0 / NUM_BANDS as f32);
        let nyquist_bins = FFT_SIZE / 2;
        let inv_mag_scale = 1.0 / (FFT_SIZE as f32 * 0.25);

        for (b, slot) in self.band_cfg.iter_mut().enumerate() {
            let f0 = min_freq * ratio.powi(b as i32);
            let f1 = min_freq * ratio.powi(b as i32 + 1);
            let i0 = ((f0 * FFT_SIZE as f32) / sr).floor() as usize;
            let i1 = ((f1 * FFT_SIZE as f32) / sr).ceil() as usize;
            let start = i0.clamp(1, nyquist_bins - 1);
            let end = i1.clamp(start + 1, nyquist_bins);
            let tilt = 1.0 + (b as f32 / NUM_BANDS as f32).powf(0.85) * 1.45;
            *slot = (start, end, tilt * inv_mag_scale);
        }
    }

    #[inline(always)]
    fn fast_pow068(&self, x: f32) -> f32 {
        let f = x.clamp(0.0, 1.0) * 256.0;
        let idx = (f as usize).min(255);
        let frac = f - idx as f32;
        self.pow068_lut[idx] + (self.pow068_lut[idx + 1] - self.pow068_lut[idx]) * frac
    }

    pub fn phase(&self) -> f32 {
        self.phase
    }

    pub fn update(&mut self, samples: &[f32], sample_rate: u32, dt: f32, active_audio: bool) {
        self.phase += dt * 1.45;

        if !active_audio || samples.len() < FFT_SIZE {
            self.update_idle(dt);
            return;
        }

        let sr_u32 = sample_rate.max(8_000);
        if sr_u32 != self.cached_sr {
            self.rebuild_band_cfg(sr_u32);
        }

        let mut rms_acc = 0.0f32;
        for (i, &s) in samples[..FFT_SIZE].iter().enumerate() {
            let clamped = s.clamp(-1.0, 1.0);
            rms_acc += clamped * clamped;
            self.fft_buf[i] = Complex::new(clamped * self.window[i], 0.0);
        }
        if rms_acc < 0.0008 * 0.0008 * FFT_SIZE as f32 {
            self.update_idle(dt);
            return;
        }

        self.fft
            .process_with_scratch(&mut self.fft_buf, &mut self.fft_scratch);

        let mut raw = [0.0f32; NUM_BANDS];
        let mut frame_max = 0.0f32;

        for (b, slot) in raw.iter_mut().enumerate() {
            let (start, end, scale) = self.band_cfg[b];
            let mut max_mag2 = 0.0f32;
            for c in &self.fft_buf[start..end] {
                let m2 = c.re * c.re + c.im * c.im;
                if m2 > max_mag2 {
                    max_mag2 = m2;
                }
            }
            let val = max_mag2.sqrt() * scale;
            *slot = val;
            if val > frame_max {
                frame_max = val;
            }
        }

        // Smooth framerate-independent AGC tuned to preserve punchy dynamics
        let agc_up = exp_smooth_factor(10.5, dt);
        let agc_down = exp_smooth_factor(2.4, dt);
        if frame_max > self.agc_peak {
            self.agc_peak += (frame_max - self.agc_peak) * agc_up;
        } else {
            self.agc_peak += (frame_max.max(0.045) - self.agc_peak) * agc_down;
        }

        let inv_norm = 1.0 / self.agc_peak.max(0.045);
        let mut normalized = [0.0f32; NUM_BANDS];
        let mut flux = [0.0f32; NUM_BANDS];
        for b in 0..NUM_BANDS {
            let nval = self.fast_pow068(raw[b] * inv_norm);
            flux[b] = (nval - self.prev_norm[b]).max(0.0);
            self.prev_norm[b] = nval;
            normalized[b] = nval;
        }

        // 3-tap spatial smoothing so neighboring bands stay defined yet fluid
        let mut smoothed = [0.0f32; NUM_BANDS];
        for b in 0..NUM_BANDS {
            let left = normalized[b.saturating_sub(1)];
            let center = normalized[b];
            let right = normalized[(b + 1).min(NUM_BANDS - 1)];
            smoothed[b] = (left * 0.16 + center * 0.68 + right * 0.16 + flux[b] * 0.36).clamp(0.0, 1.0);
        }

        let attack_bass = exp_smooth_factor(32.0, dt);
        let release_bass = exp_smooth_factor(9.5, dt);
        let attack_mid = exp_smooth_factor(25.0, dt);
        let release_mid = exp_smooth_factor(8.5, dt);
        let attack_high = exp_smooth_factor(34.0, dt);
        let release_high = exp_smooth_factor(13.0, dt);
        let mut bass_sq_sum = 0.0f32;
        let mut energy_sum = 0.0f32;

        for b in 0..NUM_BANDS {
            let target = smoothed[b];
            let (attack, release) = if b < 10 {
                (attack_bass, release_bass)
            } else if b < 32 {
                (attack_mid, release_mid)
            } else {
                (attack_high, release_high)
            };
            let k = if target > self.bands[b] {
                attack
            } else {
                release
            };
            self.bands[b] += (target - self.bands[b]) * k;
            self.update_peak(b, dt);

            if b < 8 {
                bass_sq_sum += self.bands[b] * self.bands[b];
            }
            energy_sum += self.bands[b];
        }

        let bass_target = (bass_sq_sum / 8.0).sqrt();
        let bass_k = exp_smooth_factor(if bass_target > self.bass { 30.0 } else { 8.5 }, dt);
        self.bass += (bass_target - self.bass) * bass_k;
        self.energy = energy_sum / NUM_BANDS as f32;
    }

    fn update_peak(&mut self, b: usize, dt: f32) {
        if self.bands[b] >= self.peaks[b] {
            self.peaks[b] = self.bands[b];
            self.peak_vel[b] = 0.0;
            self.peak_hold[b] = 0.18;
        } else if self.peak_hold[b] > 0.0 {
            self.peak_hold[b] = (self.peak_hold[b] - dt).max(0.0);
        } else {
            self.peak_vel[b] += 2.2 * dt;
            self.peaks[b] = (self.peaks[b] - self.peak_vel[b] * dt).max(self.bands[b]);
            if self.peaks[b] <= self.bands[b] {
                self.peak_vel[b] = 0.0;
            }
        }
    }

    fn update_idle(&mut self, dt: f32) {
        let release = exp_smooth_factor(4.5, dt);
        let mut sum = 0.0f32;

        for b in 0..NUM_BANDS {
            let x = b as f32 / NUM_BANDS as f32;
            let wave = 0.055
                + 0.04 * (x * 6.5 + self.phase).sin().abs()
                + 0.025 * (x * 11.0 - self.phase * 1.35).cos().abs();
            self.bands[b] += (wave - self.bands[b]) * release;
            self.prev_norm[b] *= (1.0 - release).max(0.0);
            self.update_peak(b, dt);
            sum += self.bands[b];
        }

        self.bass += (0.06 - self.bass) * release;
        self.energy = sum / NUM_BANDS as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_sine_peak_bin() {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let mut buf = vec![Complex::new(0.0, 0.0); FFT_SIZE];
        let target_bin = 16usize;
        for (i, slot) in buf.iter_mut().enumerate() {
            let angle = 2.0 * PI * (target_bin as f32) * (i as f32) / (FFT_SIZE as f32);
            slot.re = angle.sin();
        }
        fft.process(&mut buf);

        let mut best_bin = 0usize;
        let mut best_mag = 0.0f32;
        for (k, c) in buf.iter().take(FFT_SIZE / 2).enumerate() {
            let mag = (c.re * c.re + c.im * c.im).sqrt();
            if mag > best_mag {
                best_mag = mag;
                best_bin = k;
            }
        }
        assert_eq!(best_bin, target_bin);
    }

    #[test]
    fn analyzer_distinguishes_low_and_high_tones() {
        let sr = 48_000u32;
        let make_tone = |freq: f32| -> Vec<f32> {
            (0..FFT_SIZE)
                .map(|i| (2.0 * PI * freq * i as f32 / sr as f32).sin() * 0.6)
                .collect()
        };

        let mut low = SpectrumAnalyzer::new();
        let low_samples = make_tone(120.0);
        for _ in 0..10 {
            low.update(&low_samples, sr, 0.016, true);
        }
        let low_peak_band = low
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;

        let mut high = SpectrumAnalyzer::new();
        let high_samples = make_tone(6_000.0);
        for _ in 0..10 {
            high.update(&high_samples, sr, 0.016, true);
        }
        let high_peak_band = high
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;

        assert!(low_peak_band < high_peak_band);
        assert!(low.bass > high.bass);
    }

    #[test]
    fn peak_holds_then_falls_under_gravity() {
        let mut sa = SpectrumAnalyzer::new();
        sa.peaks[0] = 0.9;
        sa.bands[0] = 0.1;
        sa.peak_hold[0] = 0.15;

        // Still within hold window
        sa.update_peak(0, 0.05);
        assert_eq!(sa.peaks[0], 0.9);

        // Expire hold window
        sa.update_peak(0, 0.12);
        assert_eq!(sa.peaks[0], 0.9);

        // Now gravity pulls peak downward
        sa.update_peak(0, 0.05);
        assert!(sa.peaks[0] < 0.9);
        let first_drop = 0.9 - sa.peaks[0];
        let prev = sa.peaks[0];
        sa.update_peak(0, 0.05);
        let second_drop = prev - sa.peaks[0];
        assert!(second_drop > first_drop);
    }

    #[test]
    fn analyzer_idle_stays_bounded() {
        let mut sa = SpectrumAnalyzer::new();
        for _ in 0..20 {
            sa.update(&[], 48_000, 0.016, false);
        }
        for (&b, &p) in sa.bands.iter().zip(sa.peaks.iter()) {
            assert!((0.0..=1.0).contains(&b));
            assert!(p >= b && p <= 1.0);
        }
    }
}
