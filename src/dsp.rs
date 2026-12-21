use std::f32::consts::PI;

pub const FFT_SIZE: usize = 1024;
pub const NUM_BANDS: usize = 48;

#[derive(Clone, Copy)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    const fn zero() -> Self {
        Self { re: 0.0, im: 0.0 }
    }
}

/// In-place radix-2 Cooley-Tukey FFT. `buf.len()` must be a power of two.
fn fft_in_place(buf: &mut [Complex]) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());

    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len / 2;
        let angle = -2.0 * PI / (len as f32);
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();

        let mut start = 0usize;
        while start < n {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u = buf[start + k];
                let v = buf[start + k + half];
                let t_re = w_re * v.re - w_im * v.im;
                let t_im = w_re * v.im + w_im * v.re;

                buf[start + k] = Complex {
                    re: u.re + t_re,
                    im: u.im + t_im,
                };
                buf[start + k + half] = Complex {
                    re: u.re - t_re,
                    im: u.im - t_im,
                };

                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            start += len;
        }
        len <<= 1;
    }
}

#[inline]
fn exp_smooth_factor(speed: f32, dt: f32) -> f32 {
    1.0 - (-speed * dt.max(0.0)).exp()
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct MusicFeatures {
    pub raw_rms: f32,
    pub rel_loudness: f32,
    pub sub_bass_flux: f32,
    pub snare_flux: f32,
    pub hihat_flux: f32,
    pub vocal_energy: f32,
    pub spectral_centroid: f32,
    pub dominant_note: f32,
    pub note_change: f32,
    pub bpm: f32,
    pub beat_phase: f32,
    pub kick_hit: bool,
    pub snare_hit: bool,
    pub onset_density: f32,
    pub intensity: f32,
    pub buildup: f32,
    pub drop_score: f32,
}

impl Default for MusicFeatures {
    fn default() -> Self {
        Self {
            raw_rms: 0.0,
            rel_loudness: 0.0,
            sub_bass_flux: 0.0,
            snare_flux: 0.0,
            hihat_flux: 0.0,
            vocal_energy: 0.0,
            spectral_centroid: 0.35,
            dominant_note: 0.5,
            note_change: 0.0,
            bpm: 118.0,
            beat_phase: 0.0,
            kick_hit: false,
            snare_hit: false,
            onset_density: 0.0,
            intensity: 0.0,
            buildup: 0.0,
            drop_score: 0.0,
        }
    }
}

pub struct SpectrumAnalyzer {
    window: Vec<f32>,
    fft_buf: Vec<Complex>,
    pub bands: [f32; NUM_BANDS],
    pub peaks: [f32; NUM_BANDS],
    peak_vel: [f32; NUM_BANDS],
    peak_hold: [f32; NUM_BANDS],
    pub bass: f32,
    pub energy: f32,
    pub features: MusicFeatures,
    agc_peak: f32,
    phase: f32,
    prev_raw: [f32; NUM_BANDS],
    track_rms_ref: f32,
    avg_kick_flux: f32,
    avg_snare_flux: f32,
    prev_centroid: f32,
    prev_note: f32,
    prev_rel_rms: f32,
    kick_cd: f32,
    snare_cd: f32,
    time_sec: f32,
    kick_times: [f32; 12],
    kick_head: usize,
    kick_count: usize,
    onset_times: [f32; 32],
    onset_head: usize,
    onset_count: usize,
    quiet_memory: f32,
}

impl SpectrumAnalyzer {
    pub fn new() -> Self {
        let mut window = Vec::with_capacity(FFT_SIZE);
        for i in 0..FFT_SIZE {
            let w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos());
            window.push(w);
        }
        Self {
            window,
            fft_buf: vec![Complex::zero(); FFT_SIZE],
            bands: [0.0; NUM_BANDS],
            peaks: [0.0; NUM_BANDS],
            peak_vel: [0.0; NUM_BANDS],
            peak_hold: [0.0; NUM_BANDS],
            bass: 0.0,
            energy: 0.0,
            features: MusicFeatures::default(),
            agc_peak: 0.05,
            phase: 0.0,
            prev_raw: [0.0; NUM_BANDS],
            track_rms_ref: 0.06,
            avg_kick_flux: 0.05,
            avg_snare_flux: 0.05,
            prev_centroid: 0.35,
            prev_note: 0.5,
            prev_rel_rms: 0.0,
            kick_cd: 0.0,
            snare_cd: 0.0,
            time_sec: 0.0,
            kick_times: [0.0; 12],
            kick_head: 0,
            kick_count: 0,
            onset_times: [0.0; 32],
            onset_head: 0,
            onset_count: 0,
            quiet_memory: 0.0,
        }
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

        let mut rms_acc = 0.0f32;
        for (i, &s) in samples[..FFT_SIZE].iter().enumerate() {
            let clamped = s.clamp(-1.0, 1.0);
            rms_acc += clamped * clamped;
            self.fft_buf[i] = Complex {
                re: clamped * self.window[i],
                im: 0.0,
            };
        }
        let rms = (rms_acc / FFT_SIZE as f32).sqrt();

        if rms < 0.0008 {
            self.update_idle(dt);
            return;
        }

        fft_in_place(&mut self.fft_buf);

        let sr = (sample_rate.max(8_000)) as f32;
        let min_freq = 36.0f32;
        let max_freq = (sr * 0.45).min(16_000.0);
        let ratio = (max_freq / min_freq).powf(1.0 / NUM_BANDS as f32);
        let nyquist_bins = FFT_SIZE / 2;

        let mut raw = [0.0f32; NUM_BANDS];
        let mut frame_max = 0.0f32;

        for (b, slot) in raw.iter_mut().enumerate() {
            let f0 = min_freq * ratio.powi(b as i32);
            let f1 = min_freq * ratio.powi(b as i32 + 1);
            let i0 = ((f0 * FFT_SIZE as f32) / sr).floor() as usize;
            let i1 = ((f1 * FFT_SIZE as f32) / sr).ceil() as usize;
            let start = i0.clamp(1, nyquist_bins - 1);
            let end = i1.clamp(start + 1, nyquist_bins);

            let mut max_mag = 0.0f32;
            for c in &self.fft_buf[start..end] {
                let mag = (c.re * c.re + c.im * c.im).sqrt() / (FFT_SIZE as f32 * 0.25);
                if mag > max_mag {
                    max_mag = mag;
                }
            }

            let tilt = 1.0 + (b as f32 / NUM_BANDS as f32) * 1.15;
            let val = max_mag * tilt;
            *slot = val;
            if val > frame_max {
                frame_max = val;
            }
        }

        // Smooth framerate-independent AGC
        let agc_up = exp_smooth_factor(14.0, dt);
        let agc_down = exp_smooth_factor(1.2, dt);
        if frame_max > self.agc_peak {
            self.agc_peak += (frame_max - self.agc_peak) * agc_up;
        } else {
            self.agc_peak += (frame_max.max(0.06) - self.agc_peak) * agc_down;
        }

        let norm = self.agc_peak.max(0.06);
        let mut normalized = [0.0f32; NUM_BANDS];
        for b in 0..NUM_BANDS {
            normalized[b] = (raw[b] / norm).sqrt().clamp(0.0, 1.0);
        }

        // 3-tap spatial smoothing so neighboring bands flow smoothly together
        let mut smoothed = [0.0f32; NUM_BANDS];
        for b in 0..NUM_BANDS {
            let left = normalized[b.saturating_sub(1)];
            let center = normalized[b];
            let right = normalized[(b + 1).min(NUM_BANDS - 1)];
            smoothed[b] = left * 0.18 + center * 0.64 + right * 0.18;
        }

        let attack = exp_smooth_factor(24.0, dt);
        let release = exp_smooth_factor(8.0, dt);
        let mut bass_sum = 0.0f32;
        let mut energy_sum = 0.0f32;

        for b in 0..NUM_BANDS {
            let target = smoothed[b];
            let k = if target > self.bands[b] {
                attack
            } else {
                release
            };
            self.bands[b] += (target - self.bands[b]) * k;
            self.update_peak(b, dt);

            if b < 8 {
                bass_sum += self.bands[b];
            }
            energy_sum += self.bands[b];
        }

        let bass_target = bass_sum / 8.0;
        let bass_k = exp_smooth_factor(if bass_target > self.bass { 20.0 } else { 7.0 }, dt);
        self.bass += (bass_target - self.bass) * bass_k;
        self.energy = energy_sum / NUM_BANDS as f32;

        self.update_music_features(&raw, rms, dt);
    }

    fn push_onset(&mut self) {
        self.onset_times[self.onset_head] = self.time_sec;
        self.onset_head = (self.onset_head + 1) % self.onset_times.len();
        if self.onset_count < self.onset_times.len() {
            self.onset_count += 1;
        }
    }

    fn estimate_bpm(&self) -> Option<f32> {
        if self.kick_count < 4 {
            return None;
        }
        let mut ordered = [0.0f32; 12];
        let start = if self.kick_count == self.kick_times.len() {
            self.kick_head
        } else {
            0
        };
        for (i, slot) in ordered.iter_mut().take(self.kick_count).enumerate() {
            *slot = self.kick_times[(start + i) % self.kick_times.len()];
        }
        let mut cands = [0.0f32; 11];
        let mut n_cands = 0usize;
        for i in 1..self.kick_count {
            let ioi = ordered[i] - ordered[i - 1];
            if !(0.22..=2.2).contains(&ioi) {
                continue;
            }
            let mut bpm = 60.0 / ioi;
            while bpm < 70.0 {
                bpm *= 2.0;
            }
            while bpm > 175.0 {
                bpm *= 0.5;
            }
            cands[n_cands] = bpm;
            n_cands += 1;
        }
        if n_cands < 2 {
            return None;
        }
        let mut best_bpm = cands[0];
        let mut best_score = 0.0f32;
        for &cand in &cands[..n_cands] {
            let mut score = 0.0f32;
            for &other in &cands[..n_cands] {
                let diff = (cand - other).abs();
                if diff < 10.0 {
                    score += 1.0 - diff / 10.0;
                }
            }
            if score > best_score {
                best_score = score;
                best_bpm = cand;
            }
        }
        if best_score >= 1.3 {
            Some(best_bpm.clamp(65.0, 185.0))
        } else {
            None
        }
    }

    fn update_music_features(&mut self, raw: &[f32; NUM_BANDS], raw_rms: f32, dt: f32) {
        self.time_sec += dt;
        self.kick_cd = (self.kick_cd - dt).max(0.0);
        self.snare_cd = (self.snare_cd - dt).max(0.0);

        // Slow-adapting per-track loudness baseline so system volume never skews drop detection.
        let ref_k = if raw_rms > self.track_rms_ref {
            exp_smooth_factor(0.95, dt)
        } else {
            exp_smooth_factor(0.18, dt)
        };
        self.track_rms_ref += (raw_rms.max(0.015) - self.track_rms_ref) * ref_k;
        let rel_loudness = (raw_rms / self.track_rms_ref.max(0.015)).clamp(0.0, 2.6);

        // Multi-band positive spectral flux BEFORE AGC.
        let flux_norm = (self.track_rms_ref * 1.4).max(0.02);
        let band_flux = |lo: usize, hi: usize| -> f32 {
            let mut sum = 0.0f32;
            let mut peak = 0.0f32;
            for b in lo..hi {
                let d = raw[b] - self.prev_raw[b];
                if d > 0.0 {
                    sum += d;
                    if d > peak {
                        peak = d;
                    }
                }
            }
            let mean = sum / ((hi - lo).max(1) as f32);
            ((mean + 0.35 * peak) / flux_norm).clamp(0.0, 3.0)
        };
        let sub_bass_flux = band_flux(0, 7);
        let snare_flux = band_flux(10, 28);
        let hihat_flux = band_flux(34, NUM_BANDS);
        self.prev_raw = *raw;

        // Track kick & snare hits with adaptive flux thresholds.
        let kick_hit = self.kick_cd <= 0.0
            && sub_bass_flux > (self.avg_kick_flux * 1.55 + 0.06)
            && raw_rms > 0.012;
        let snare_hit = self.snare_cd <= 0.0
            && snare_flux > (self.avg_snare_flux * 1.60 + 0.06)
            && raw_rms > 0.012;

        let flux_k = exp_smooth_factor(1.6, dt);
        self.avg_kick_flux += (sub_bass_flux - self.avg_kick_flux) * flux_k;
        self.avg_snare_flux += (snare_flux - self.avg_snare_flux) * flux_k;

        if kick_hit {
            self.kick_cd = 0.16;
            self.kick_times[self.kick_head] = self.time_sec;
            self.kick_head = (self.kick_head + 1) % self.kick_times.len();
            if self.kick_count < self.kick_times.len() {
                self.kick_count += 1;
            }
            self.push_onset();
            if let Some(est) = self.estimate_bpm() {
                let bpm_k = exp_smooth_factor(1.4, dt);
                self.features.bpm += (est - self.features.bpm) * bpm_k;
            }
            // Gently pull PLL beat phase toward 0 on strong kick downbeats.
            if self.features.beat_phase > 0.5 {
                self.features.beat_phase += (1.0 - self.features.beat_phase) * 0.45;
            } else {
                self.features.beat_phase *= 0.55;
            }
        }
        if snare_hit {
            self.snare_cd = 0.14;
            self.push_onset();
        }

        self.features.beat_phase =
            (self.features.beat_phase + dt * (self.features.bpm / 60.0)).rem_euclid(1.0);

        // Spectral centroid (brightness 0..1) and dominant melodic note (bands 8..30).
        let mut wsum = 0.0f32;
        let mut rsum = 0.0f32;
        for (b, &v) in raw.iter().enumerate() {
            wsum += v * (b as f32 / (NUM_BANDS - 1) as f32);
            rsum += v;
        }
        let centroid = if rsum > 1e-4 { wsum / rsum } else { 0.35 };
        let centroid_rise = ((centroid - self.prev_centroid) / dt.max(0.004)).clamp(-1.0, 2.5);
        self.prev_centroid += (centroid - self.prev_centroid) * exp_smooth_factor(3.5, dt);

        let mut best_b = 8usize;
        let mut best_v = 0.0f32;
        for (b, &v) in raw.iter().enumerate().take(30).skip(8) {
            if v > best_v {
                best_v = v;
                best_b = b;
            }
        }
        let refined_b = if best_b > 8 && best_b < 29 {
            let l = raw[best_b - 1];
            let c = raw[best_b];
            let r = raw[best_b + 1];
            let denom = (l - 2.0 * c + r).abs().max(1e-5);
            let off = (0.5 * (l - r) / denom).clamp(-0.5, 0.5);
            best_b as f32 + off
        } else {
            best_b as f32
        };
        let dom_note = ((refined_b - 8.0) / 21.0).clamp(0.0, 1.0);
        let raw_note_jump = if best_v > 0.03 {
            (dom_note - self.prev_note).abs()
        } else {
            0.0
        };
        if raw_note_jump > 0.16 && raw_rms > 0.015 {
            self.push_onset();
        }
        self.prev_note += (dom_note - self.prev_note) * exp_smooth_factor(8.0, dt);
        let note_change =
            self.features.note_change * (-6.0 * dt).exp() + raw_note_jump.min(1.0) * 0.85;

        let vocal_energy: f32 = self.bands[8..28].iter().sum::<f32>() / 20.0;

        // Rolling onset density over the last 2.5 seconds.
        let mut recent = 0usize;
        for &ot in self.onset_times.iter().take(self.onset_count) {
            if self.time_sec - ot <= 2.5 {
                recent += 1;
            }
        }
        let onset_density = recent as f32 / 2.5;

        // Quiet breakdown memory boosts drop punch when a song erupts out of a calm section.
        if rel_loudness < 0.72 || self.features.buildup > 0.35 {
            self.quiet_memory = (self.quiet_memory + dt * 0.95).min(1.0);
        } else {
            self.quiet_memory *= (-0.42 * dt).exp();
        }

        // Buildup / riser tension: rising brightness + snare/hihat activity while bass pulls back.
        let loud_rising = ((rel_loudness - self.prev_rel_rms) / dt.max(0.004)).clamp(0.0, 2.0);
        self.prev_rel_rms += (rel_loudness - self.prev_rel_rms) * exp_smooth_factor(2.5, dt);
        let raw_buildup = if self.bass < 0.50 && (snare_flux > 0.12 || hihat_flux > 0.18 || centroid_rise > 0.15) {
            ((centroid_rise * 0.45 + snare_flux * 0.55 + hihat_flux * 0.35 + loud_rising * 0.25)
                * 0.85)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let buildup_k = if raw_buildup > self.features.buildup {
            exp_smooth_factor(4.0, dt)
        } else {
            exp_smooth_factor(1.8, dt)
        };
        self.features.buildup += (raw_buildup - self.features.buildup) * buildup_k;

        // Intensity stays modest on flat sustained chords, climbs with rhythm + contrast.
        let rhythmic_drive = (onset_density / 4.2).clamp(0.0, 1.0);
        let flux_drive = ((sub_bass_flux * 0.7 + snare_flux * 0.45 + hihat_flux * 0.25) / 1.4).clamp(0.0, 1.0);
        let raw_intensity = (0.34 * rhythmic_drive
            + 0.30 * flux_drive
            + 0.22 * (rel_loudness * 0.58).clamp(0.0, 1.0)
            + 0.14 * self.energy)
            .clamp(0.0, 1.0);
        self.features.intensity += (raw_intensity - self.features.intensity) * exp_smooth_factor(5.0, dt);

        // True drop detection: requires loudness contrast + bass + rhythmic evidence (not flat volume!).
        let punch = (sub_bass_flux * 1.3 + snare_flux * 0.6).min(1.5);
        let rhythmic_gate = ((onset_density - 1.4) / 2.6).clamp(0.0, 1.0);
        let loud_gate = ((rel_loudness - 0.85) / 0.55).clamp(0.0, 1.0);
        let bass_gate = ((self.bass - 0.38) / 0.38).clamp(0.0, 1.0);
        let raw_drop = (loud_gate
            * bass_gate
            * (0.45 * rhythmic_gate + 0.55 * punch.min(1.0))
            * (1.0 + self.quiet_memory * 0.85))
            .clamp(0.0, 1.0);

        let drop_k = if raw_drop > self.features.drop_score {
            exp_smooth_factor(7.0, dt)
        } else if rel_loudness < 0.75 {
            exp_smooth_factor(3.0, dt)
        } else {
            exp_smooth_factor(1.5, dt)
        };
        self.features.drop_score += (raw_drop - self.features.drop_score) * drop_k;

        self.features.raw_rms = raw_rms;
        self.features.rel_loudness = rel_loudness;
        self.features.sub_bass_flux = sub_bass_flux;
        self.features.snare_flux = snare_flux;
        self.features.hihat_flux = hihat_flux;
        self.features.vocal_energy = vocal_energy;
        self.features.spectral_centroid = centroid;
        self.features.dominant_note = dom_note;
        self.features.note_change = note_change.clamp(0.0, 1.0);
        self.features.kick_hit = kick_hit;
        self.features.snare_hit = snare_hit;
        self.features.onset_density = onset_density;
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
            self.update_peak(b, dt);
            sum += self.bands[b];
        }

        self.bass += (0.06 - self.bass) * release;
        self.energy = sum / NUM_BANDS as f32;
        self.features.raw_rms *= (-4.0 * dt).exp();
        self.features.rel_loudness *= (-4.0 * dt).exp();
        self.features.sub_bass_flux *= (-6.0 * dt).exp();
        self.features.snare_flux *= (-6.0 * dt).exp();
        self.features.hihat_flux *= (-6.0 * dt).exp();
        self.features.vocal_energy *= (-4.0 * dt).exp();
        self.features.note_change *= (-5.0 * dt).exp();
        self.features.onset_density *= (-1.5 * dt).exp();
        self.features.intensity *= (-3.5 * dt).exp();
        self.features.buildup *= (-3.0 * dt).exp();
        self.features.drop_score *= (-3.0 * dt).exp();
        self.features.kick_hit = false;
        self.features.snare_hit = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_sine_peak_bin() {
        let mut buf = vec![Complex::zero(); FFT_SIZE];
        let target_bin = 16usize;
        for (i, slot) in buf.iter_mut().enumerate() {
            let angle = 2.0 * PI * (target_bin as f32) * (i as f32) / (FFT_SIZE as f32);
            slot.re = angle.sin();
        }
        fft_in_place(&mut buf);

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

    #[test]
    fn flat_loud_chord_has_low_drop_score_while_rhythmic_drop_scores_high() {
        let sr = 48_000u32;
        let chord: Vec<f32> = (0..FFT_SIZE)
            .map(|i| {
                let t = i as f32 / sr as f32;
                0.45 * (2.0 * PI * 120.0 * t).sin() + 0.35 * (2.0 * PI * 440.0 * t).sin()
            })
            .collect();

        let mut flat = SpectrumAnalyzer::new();
        for _ in 0..80 {
            flat.update(&chord, sr, 0.025, true);
        }
        assert!(flat.features.drop_score < 0.35);

        let quiet: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.06 * (2.0 * PI * 220.0 * i as f32 / sr as f32).sin())
            .collect();
        let kick: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.85 * (2.0 * PI * 68.0 * i as f32 / sr as f32).sin())
            .collect();
        let snare: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.65 * (2.0 * PI * 720.0 * i as f32 / sr as f32).sin())
            .collect();

        let mut drop_sa = SpectrumAnalyzer::new();
        for _ in 0..35 {
            drop_sa.update(&quiet, sr, 0.025, true);
        }
        let mut peak_drop = 0.0f32;
        for step in 0..80 {
            let buf = match step % 10 {
                0..=2 => &kick,
                5..=6 => &snare,
                _ => &quiet,
            };
            drop_sa.update(buf, sr, 0.025, true);
            if drop_sa.features.drop_score > peak_drop {
                peak_drop = drop_sa.features.drop_score;
            }
        }
        assert!(peak_drop > 0.45, "expected peak_drop > 0.45, got {peak_drop}");
    }

    #[test]
    fn dominant_note_tracks_pitch_increase() {
        let sr = 48_000u32;
        let tone = |f: f32| -> Vec<f32> {
            (0..FFT_SIZE)
                .map(|i| 0.5 * (2.0 * PI * f * i as f32 / sr as f32).sin())
                .collect()
        };
        let mut sa = SpectrumAnalyzer::new();
        let low = tone(260.0);
        for _ in 0..10 {
            sa.update(&low, sr, 0.02, true);
        }
        let n_low = sa.features.dominant_note;

        let high = tone(1800.0);
        for _ in 0..10 {
            sa.update(&high, sr, 0.02, true);
        }
        let n_high = sa.features.dominant_note;
        assert!(n_high > n_low + 0.25, "expected {n_high} > {n_low} + 0.25");
    }
}
