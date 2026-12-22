use crate::theme::MusicAiConfig;
use crate::track_intel::{TrackGuidance, TrackSample};
use rustfft::{num_complex::Complex, Fft, FftPlanner};
use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;

pub const MIR_FFT_SIZE: usize = 2048;
pub const MIR_HOP_SIZE: usize = 512;
const LOG_BINS: usize = 72;
const MIN_FREQ: f32 = 28.0;
const MAX_FREQ: f32 = 16_000.0;
const ODF_RING_LEN: usize = 512;
const STAT_WIN: usize = 32;
const MEM_CAP: usize = 300;
const MEM_STRIDE: usize = 18;
const LUFS_LONG_HOPS: usize = 281;
const LUFS_MOM_HOPS: usize = 38;
const HPSS_T: usize = 9;
const NOVELTY_CAP: usize = 40;
const MAX_PENDING_SAMPLES: usize = 24_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MusicMood {
    #[default]
    Calm,
    Groove,
    Buildup,
    Drop,
}

#[derive(Debug, Clone, Copy)]
pub struct MusicTelemetry {
    pub mood: MusicMood,
    pub music_confidence: f32,
    pub drop_intensity: f32,
    pub drop_erupted: bool,
    pub buildup_charge: f32,
    pub pre_drop_armed: bool,
    pub is_silent: bool,
    pub energy: f32,
    pub bpm: f32,
    pub beat_phase: f32,
    pub bar_phase: f32,
    pub bar_count: u32,
    pub pulse_clarity: f32,
    pub beat_tick: bool,
    pub is_downbeat: bool,
    pub phrase_change: bool,
    pub structure_novelty: f32,
    pub brightness: f32,
    pub sub_sustain: f32,
    pub kick_hit: bool,
    pub kick_strength: f32,
    pub snare_hit: bool,
    pub snare_strength: f32,
    pub hihat_hit: bool,
    pub hihat_roll: f32,
    pub crash_hit: bool,
    pub melody_pitch: f32,
    pub melody_note_onset: f32,
    pub melody_delta: f32,
    pub chord_change: f32,
    pub motion_scale: f32,
    pub lufs_db: f32,
    pub side_ratio: f32,
    pub is_speech_gated: bool,
    pub silero_speech_prob: f32,
    pub drop_eta_sec: Option<f32>,
    pub drop_eta_confident: bool,
    pub in_chorus: bool,
    pub chorus_eta_sec: Option<f32>,
    pub in_instrumental: bool,
    pub instrumental_eta_sec: Option<f32>,
    pub energy_class_hint: u8,
}

impl Default for MusicTelemetry {
    fn default() -> Self {
        Self {
            mood: MusicMood::Calm,
            music_confidence: 0.0,
            drop_intensity: 0.0,
            drop_erupted: false,
            buildup_charge: 0.0,
            pre_drop_armed: false,
            is_silent: false,
            energy: 0.0,
            bpm: 120.0,
            beat_phase: 0.0,
            bar_phase: 0.0,
            bar_count: 0,
            pulse_clarity: 0.0,
            beat_tick: false,
            is_downbeat: false,
            phrase_change: false,
            structure_novelty: 0.0,
            brightness: 0.35,
            sub_sustain: 0.0,
            kick_hit: false,
            kick_strength: 0.0,
            snare_hit: false,
            snare_strength: 0.0,
            hihat_hit: false,
            hihat_roll: 0.0,
            crash_hit: false,
            melody_pitch: 0.5,
            melody_note_onset: 0.0,
            melody_delta: 0.0,
            chord_change: 0.0,
            motion_scale: 1.0,
            lufs_db: -60.0,
            side_ratio: 0.0,
            is_speech_gated: false,
            silero_speech_prob: 0.0,
            drop_eta_sec: None,
            drop_eta_confident: false,
            in_chorus: false,
            chorus_eta_sec: None,
            in_instrumental: false,
            instrumental_eta_sec: None,
            energy_class_hint: 1,
        }
    }
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// ITU-R BS.1770-4 K-weighting two-stage biquad filter for perceptual LUFS loudness.
#[derive(Clone, Copy)]
struct KWeightFilter {
    sample_rate: u32,
    stage1: Biquad,
    stage2: Biquad,
}

impl KWeightFilter {
    fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f64;
        // Stage 1: high-shelf pre-filter (+4 dB @ 1681.974 Hz, Q = 0.707175)
        let db = 3.999_843_9_f64;
        let f0_1 = 1_681.974_5_f64;
        let q1 = 0.707_175_2_f64;
        let k1 = (std::f64::consts::PI * f0_1 / sr).tan();
        let vh = 10.0_f64.powf(db / 20.0);
        let vb = vh.powf(0.499_666_77);
        let a0_1 = 1.0 + k1 / q1 + k1 * k1;
        let stage1 = Biquad {
            b0: (vh + vb * k1 / q1 + k1 * k1) / a0_1,
            b1: 2.0 * (k1 * k1 - vh) / a0_1,
            b2: (vh - vb * k1 / q1 + k1 * k1) / a0_1,
            a1: 2.0 * (k1 * k1 - 1.0) / a0_1,
            a2: (1.0 - k1 / q1 + k1 * k1) / a0_1,
            z1: 0.0,
            z2: 0.0,
        };

        // Stage 2: RLB high-pass (38.135 Hz, Q = 0.500327)
        let f0_2 = 38.135_471_f64;
        let q2 = 0.500_327_f64;
        let k2 = (std::f64::consts::PI * f0_2 / sr).tan();
        let a0_2 = 1.0 + k2 / q2 + k2 * k2;
        let stage2 = Biquad {
            b0: 1.0 / a0_2,
            b1: -2.0 / a0_2,
            b2: 1.0 / a0_2,
            a1: 2.0 * (k2 * k2 - 1.0) / a0_2,
            a2: (1.0 - k2 / q2 + k2 * k2) / a0_2,
            z1: 0.0,
            z2: 0.0,
        };

        Self {
            sample_rate,
            stage1,
            stage2,
        }
    }

    fn reset(&mut self) {
        self.stage1.reset();
        self.stage2.reset();
    }

    fn process_energy(&mut self, samples: impl Iterator<Item = f32>) -> f32 {
        let mut acc = 0.0f64;
        let mut n = 0usize;
        for s in samples {
            let y1 = self.stage1.process(s as f64);
            let y2 = self.stage2.process(y1);
            acc += y2 * y2;
            n += 1;
        }
        if n == 0 {
            0.0
        } else {
            (acc / n as f64) as f32
        }
    }
}

#[derive(Clone)]
struct LogFilterbank {
    sample_rate: u32,
    weights: Vec<Vec<(usize, f32)>>,
    sub_end: usize,
    kick_start: usize,
    low_end: usize,
    high_start: usize,
    chroma_bins: Vec<(usize, usize, f32)>,
}

impl LogFilterbank {
    fn build(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let df = sr / MIR_FFT_SIZE as f32;
        let nyquist = MIR_FFT_SIZE / 2;
        let ratio = (MAX_FREQ / MIN_FREQ).powf(1.0 / LOG_BINS as f32);

        let mut weights = Vec::with_capacity(LOG_BINS);
        let mut sub_end = 1usize;
        let mut kick_start = 0usize;
        let mut kick_start_set = false;
        let mut low_end = 2usize;
        let mut high_start = LOG_BINS / 2;
        let mut high_start_set = false;

        for k in 0..LOG_BINS {
            let f_lo = MIN_FREQ * ratio.powi(k as i32);
            let f_hi = MIN_FREQ * ratio.powi(k as i32 + 1);
            let fc = (f_lo * f_hi).sqrt();

            if fc < 92.0 {
                sub_end = k + 1;
            }
            if !kick_start_set && fc >= 58.0 {
                kick_start = k;
                kick_start_set = true;
            }
            if fc < 210.0 {
                low_end = k + 1;
            }
            if !high_start_set && fc >= 3400.0 {
                high_start = k;
                high_start_set = true;
            }

            let mut bin_w = Vec::new();
            if f_hi - f_lo < df || fc >= sr * 0.48 {
                let pos = (fc / df).clamp(1.0, (nyquist.saturating_sub(2)) as f32);
                let i0 = pos.floor() as usize;
                let frac = pos - i0 as f32;
                bin_w.push((i0, 1.0 - frac));
                bin_w.push(((i0 + 1).min(nyquist - 1), frac));
            } else {
                let i_lo = ((f_lo / df).floor() as usize).clamp(1, nyquist - 1);
                let i_hi = ((f_hi / df).ceil() as usize).clamp(i_lo, nyquist - 1);
                let half = ((f_hi - f_lo) * 0.5).max(df * 0.5);
                let mut sum = 0.0f32;
                for i in i_lo..=i_hi {
                    let freq = i as f32 * df;
                    let d = (freq - fc).abs() / half;
                    let w = (1.0 - d).max(0.0);
                    if w > 0.0 {
                        bin_w.push((i, w));
                        sum += w;
                    }
                }
                if sum > 1e-6 {
                    for (_, w) in &mut bin_w {
                        *w /= sum;
                    }
                } else {
                    bin_w.clear();
                    let pos = (fc / df).clamp(1.0, (nyquist.saturating_sub(2)) as f32);
                    let i0 = pos.floor() as usize;
                    let frac = pos - i0 as f32;
                    bin_w.push((i0, 1.0 - frac));
                    bin_w.push(((i0 + 1).min(nyquist - 1), frac));
                }
            }
            weights.push(bin_w);
        }

        let mut chroma_bins = Vec::new();
        let i_min = ((110.0 / df).ceil() as usize).max(1);
        let i_max = ((3520.0 / df).floor() as usize).min(nyquist - 1);
        for i in i_min..=i_max {
            let freq = i as f32 * df;
            let midi = 69.0 + 12.0 * (freq / 440.0).log2();
            let nearest = midi.round();
            let dev = (midi - nearest).abs();
            let w = (dev * PI).cos().max(0.0);
            if w > 0.05 {
                let pc = (nearest as i32).rem_euclid(12) as usize;
                chroma_bins.push((i, pc, w));
            }
        }

        Self {
            sample_rate,
            weights,
            sub_end: sub_end.clamp(1, LOG_BINS),
            kick_start: kick_start.min(low_end.saturating_sub(1)),
            low_end: low_end.clamp(2, LOG_BINS.saturating_sub(1)),
            high_start: high_start.clamp(3, LOG_BINS.saturating_sub(1)),
            chroma_bins,
        }
    }
}

#[derive(Clone)]
struct StatRing {
    buf: [f32; STAT_WIN],
    head: usize,
    count: usize,
}

impl StatRing {
    const fn new() -> Self {
        Self {
            buf: [0.0; STAT_WIN],
            head: 0,
            count: 0,
        }
    }

    fn clear(&mut self) {
        self.buf = [0.0; STAT_WIN];
        self.head = 0;
        self.count = 0;
    }

    fn push(&mut self, v: f32) {
        self.buf[self.head] = v;
        self.head = (self.head + 1) % STAT_WIN;
        if self.count < STAT_WIN {
            self.count += 1;
        }
    }

    fn mean_and_mad(&self) -> (f32, f32) {
        if self.count == 0 {
            return (0.0, 0.0);
        }
        let n = self.count as f32;
        let mean = self.buf[..self.count].iter().sum::<f32>() / n;
        let mad = self.buf[..self.count]
            .iter()
            .map(|&v| (v - mean).abs())
            .sum::<f32>()
            / n;
        (mean, mad)
    }
}

#[derive(Clone, Copy)]
struct MemEntry {
    total_db: f32,
    sub_db: f32,
    low_db: f32,
}

struct SongMemory {
    entries: [MemEntry; MEM_CAP],
    head: usize,
    count: usize,
    hop_accum: usize,
}

impl SongMemory {
    const fn new() -> Self {
        Self {
            entries: [MemEntry {
                total_db: -60.0,
                sub_db: -60.0,
                low_db: -60.0,
            }; MEM_CAP],
            head: 0,
            count: 0,
            hop_accum: 0,
        }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.count = 0;
        self.hop_accum = 0;
    }

    fn maybe_push(&mut self, total_db: f32, sub_db: f32, low_db: f32) {
        self.hop_accum += 1;
        if self.hop_accum < MEM_STRIDE {
            return;
        }
        self.hop_accum = 0;
        if total_db < -50.0 {
            return;
        }
        self.entries[self.head] = MemEntry {
            total_db,
            sub_db,
            low_db,
        };
        self.head = (self.head + 1) % MEM_CAP;
        if self.count < MEM_CAP {
            self.count += 1;
        }
    }

    fn ready(&self) -> bool {
        self.count >= 8
    }

    fn percentiles<F: Fn(MemEntry) -> f32>(&self, extract: F) -> (f32, f32, f32) {
        if self.count == 0 {
            return (-60.0, -60.0, -60.0);
        }
        let mut tmp = [0.0f32; MEM_CAP];
        for (dst, &entry) in tmp.iter_mut().zip(self.entries.iter().take(self.count)) {
            *dst = extract(entry);
        }
        let slice = &mut tmp[..self.count];
        slice.sort_unstable_by(f32::total_cmp);
        let at = |q: f32| -> f32 {
            let idx = ((slice.len() - 1) as f32 * q).round() as usize;
            slice[idx.min(slice.len() - 1)]
        };
        (at(0.20), at(0.50), at(0.90))
    }
}

#[inline]
fn median_in_place(vals: &mut [f32]) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    vals.sort_unstable_by(f32::total_cmp);
    vals[vals.len() / 2]
}

pub struct MusicAi {
    config: MusicAiConfig,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    fft_buf: Vec<Complex<f32>>,
    fft_scratch: Vec<Complex<f32>>,
    mag_buf: Vec<f32>,
    prev_mag_1: Vec<f32>,
    prev_phase_1: Vec<f32>,
    prev_phase_2: Vec<f32>,
    filterbank: LogFilterbank,
    k_filter: KWeightFilter,
    pending: VecDeque<f32>,
    sample_rate: u32,
    hop_count: usize,
    time_sec: f32,

    // Perceptual LUFS rings
    lufs_ring: [f32; LUFS_LONG_HOPS],
    lufs_head: usize,
    lufs_count: usize,
    last_lufs_db: f32,
    side_ratio: f32,

    // SuperFlux + HPSS state
    prev_log_1: [f32; LOG_BINS],
    prev_log_2: [f32; LOG_BINS],
    has_prev_log: bool,
    log_hist: [[f32; LOG_BINS]; HPSS_T],
    log_hist_head: usize,
    log_hist_count: usize,
    perc_ratio_smooth: f32,
    vocal_env_fast: f32,
    vocal_env_slow: f32,
    vocal_mod_index: f32,
    chroma_conc_smooth: f32,
    music_confidence: f32,

    kick_stats: StatRing,
    snare_stats: StatRing,
    high_stats: StatRing,
    odf_stats: StatRing,
    mel_flux_stats: StatRing,

    // Energy / spectral EMAs
    total_db_fast: f32,
    total_db_2s: f32,
    sub_db_fast: f32,
    sub_db_2s: f32,
    low_db_fast: f32,
    low_db_2s: f32,
    centroid_smooth: f32,
    centroid_slope: f32,
    sub_sustain: f32,
    sub_ratio_smooth: f32,
    low_ratio_smooth: f32,
    high_ratio_smooth: f32,
    odf_smooth: f32,
    prev_zcr: f32,
    prev_kick_odf: f32,
    track_peak_db: f32,
    track_peak_low_db: f32,
    memory: SongMemory,

    // Online Foote structural novelty
    novelty_ring: [[f32; 6]; NOVELTY_CAP],
    novelty_head: usize,
    novelty_count: usize,
    novelty_accum: usize,
    structure_novelty: f32,

    // Harmonic / melodic tracking
    chroma_fast: [f32; 12],
    chroma_slow: [f32; 12],
    chroma_ready: bool,
    melody_pitch: f32,
    last_midi: f32,
    has_midi: bool,
    chord_change: f32,
    melody_cd: f32,

    // BTrack-style DP + autocorrelation state
    odf_ring: [f32; ODF_RING_LEN],
    cum_score: [f32; ODF_RING_LEN],
    odf_head: usize,
    odf_count: usize,
    bpm: f32,
    beat_phase: f32,
    pred_beat_phase: f32,
    pulse_clarity: f32,
    btrack_confidence: f32,
    bar_beat: u8,
    downbeat_slot: u8,
    downbeat_scores: [f32; 4],
    last_kick_str: f32,
    recent_crash: f32,
    bar_count: u32,
    phrase_cd: f32,
    silence_timer: f32,

    // Cooldowns and event histories
    kick_cd: f32,
    snare_cd: f32,
    hihat_cd: f32,
    crash_cd: f32,
    onset_times: [f32; 48],
    onset_head: usize,
    onset_count: usize,
    snare_times: [f32; 24],
    snare_head: usize,
    snare_count: usize,
    hihat_times: [f32; 24],
    hihat_head: usize,
    hihat_count: usize,
    hihat_roll: f32,

    // Structural mood state
    mood: MusicMood,
    energy: f32,
    buildup_charge: f32,
    buildup_hold: f32,
    pre_drop_arm: f32,
    pre_drop_hold: f32,
    quiet_bass_mem: f32,
    loud_recent_timer: f32,
    drop_intensity: f32,
    drop_hold: f32,
    drop_peak_low_db: f32,
    breakdown_timer: f32,

    // Accumulated one-shot events between UI frames
    pending_kick: bool,
    pending_kick_strength: f32,
    pending_beat_tick: bool,
    pending_downbeat: bool,
    pending_phrase_change: bool,
    pending_snare: bool,
    pending_snare_strength: f32,
    pending_hihat: bool,
    pending_crash: bool,
    pending_drop_erupted: bool,
    pending_melody_onset: f32,
    pending_melody_delta: f32,
    guidance: TrackGuidance,
}

impl MusicAi {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::with_config(MusicAiConfig::default())
    }

    pub fn with_config(config: MusicAiConfig) -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(MIR_FFT_SIZE);
        let scratch_len = fft.get_inplace_scratch_len();
        let window: Vec<f32> = (0..MIR_FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (MIR_FFT_SIZE - 1) as f32).cos()))
            .collect();
        let sample_rate = 48_000;

        Self {
            config,
            fft,
            window,
            fft_buf: vec![Complex::new(0.0, 0.0); MIR_FFT_SIZE],
            fft_scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            mag_buf: vec![0.0; MIR_FFT_SIZE / 2],
            prev_mag_1: vec![0.0; MIR_FFT_SIZE / 2],
            prev_phase_1: vec![0.0; MIR_FFT_SIZE / 2],
            prev_phase_2: vec![0.0; MIR_FFT_SIZE / 2],
            filterbank: LogFilterbank::build(sample_rate),
            k_filter: KWeightFilter::new(sample_rate),
            pending: VecDeque::with_capacity(MAX_PENDING_SAMPLES),
            sample_rate,
            hop_count: 0,
            time_sec: 0.0,
            lufs_ring: [0.0; LUFS_LONG_HOPS],
            lufs_head: 0,
            lufs_count: 0,
            last_lufs_db: -60.0,
            side_ratio: 0.0,
            prev_log_1: [0.0; LOG_BINS],
            prev_log_2: [0.0; LOG_BINS],
            has_prev_log: false,
            log_hist: [[0.0; LOG_BINS]; HPSS_T],
            log_hist_head: 0,
            log_hist_count: 0,
            perc_ratio_smooth: 0.45,
            vocal_env_fast: 0.0,
            vocal_env_slow: 0.0,
            vocal_mod_index: 0.0,
            chroma_conc_smooth: 0.5,
            music_confidence: 0.0,
            kick_stats: StatRing::new(),
            snare_stats: StatRing::new(),
            high_stats: StatRing::new(),
            odf_stats: StatRing::new(),
            mel_flux_stats: StatRing::new(),
            total_db_fast: -60.0,
            total_db_2s: -60.0,
            sub_db_fast: -60.0,
            sub_db_2s: -60.0,
            low_db_fast: -60.0,
            low_db_2s: -60.0,
            centroid_smooth: 0.35,
            centroid_slope: 0.0,
            sub_sustain: 0.0,
            sub_ratio_smooth: 0.0,
            low_ratio_smooth: 0.0,
            high_ratio_smooth: 0.0,
            odf_smooth: 0.0,
            prev_zcr: 0.0,
            prev_kick_odf: 0.0,
            track_peak_db: -60.0,
            track_peak_low_db: -60.0,
            memory: SongMemory::new(),
            novelty_ring: [[0.0; 6]; NOVELTY_CAP],
            novelty_head: 0,
            novelty_count: 0,
            novelty_accum: 0,
            structure_novelty: 0.0,
            chroma_fast: [0.0; 12],
            chroma_slow: [0.0; 12],
            chroma_ready: false,
            melody_pitch: 0.5,
            last_midi: 69.0,
            has_midi: false,
            chord_change: 0.0,
            melody_cd: 0.0,
            odf_ring: [0.0; ODF_RING_LEN],
            cum_score: [0.0; ODF_RING_LEN],
            odf_head: 0,
            odf_count: 0,
            bpm: 120.0,
            beat_phase: 0.0,
            pred_beat_phase: 0.0,
            pulse_clarity: 0.0,
            btrack_confidence: 0.0,
            bar_beat: 0,
            downbeat_slot: 0,
            downbeat_scores: [0.0; 4],
            last_kick_str: 0.0,
            recent_crash: 0.0,
            bar_count: 0,
            phrase_cd: 0.0,
            silence_timer: 0.0,
            kick_cd: 0.0,
            snare_cd: 0.0,
            hihat_cd: 0.0,
            crash_cd: 0.0,
            onset_times: [0.0; 48],
            onset_head: 0,
            onset_count: 0,
            snare_times: [0.0; 24],
            snare_head: 0,
            snare_count: 0,
            hihat_times: [0.0; 24],
            hihat_head: 0,
            hihat_count: 0,
            hihat_roll: 0.0,
            mood: MusicMood::Calm,
            energy: 0.0,
            buildup_charge: 0.0,
            buildup_hold: 0.0,
            pre_drop_arm: 0.0,
            pre_drop_hold: 0.0,
            quiet_bass_mem: 0.0,
            loud_recent_timer: 0.0,
            drop_intensity: 0.0,
            drop_hold: 0.0,
            drop_peak_low_db: -60.0,
            breakdown_timer: 0.0,
            pending_kick: false,
            pending_kick_strength: 0.0,
            pending_beat_tick: false,
            pending_downbeat: false,
            pending_phrase_change: false,
            pending_snare: false,
            pending_snare_strength: 0.0,
            pending_hihat: false,
            pending_crash: false,
            pending_drop_erupted: false,
            pending_melody_onset: 0.0,
            pending_melody_delta: 0.0,
            guidance: TrackGuidance::default(),
        }
    }

    pub fn reset_track(&mut self) {
        self.pending.clear();
        self.hop_count = 0;
        self.time_sec = 0.0;
        self.k_filter.reset();
        self.lufs_ring = [0.0; LUFS_LONG_HOPS];
        self.lufs_head = 0;
        self.lufs_count = 0;
        self.last_lufs_db = -60.0;
        self.side_ratio = 0.0;
        self.prev_mag_1.fill(0.0);
        self.prev_phase_1.fill(0.0);
        self.prev_phase_2.fill(0.0);
        self.prev_log_1 = [0.0; LOG_BINS];
        self.prev_log_2 = [0.0; LOG_BINS];
        self.has_prev_log = false;
        self.log_hist = [[0.0; LOG_BINS]; HPSS_T];
        self.log_hist_head = 0;
        self.log_hist_count = 0;
        self.perc_ratio_smooth = 0.45;
        self.vocal_env_fast = 0.0;
        self.vocal_env_slow = 0.0;
        self.vocal_mod_index = 0.0;
        self.chroma_conc_smooth = 0.5;
        self.music_confidence = 0.0;
        self.kick_stats.clear();
        self.snare_stats.clear();
        self.high_stats.clear();
        self.odf_stats.clear();
        self.mel_flux_stats.clear();
        self.total_db_fast = -60.0;
        self.total_db_2s = -60.0;
        self.sub_db_fast = -60.0;
        self.sub_db_2s = -60.0;
        self.low_db_fast = -60.0;
        self.low_db_2s = -60.0;
        self.centroid_smooth = 0.35;
        self.centroid_slope = 0.0;
        self.sub_sustain = 0.0;
        self.sub_ratio_smooth = 0.0;
        self.low_ratio_smooth = 0.0;
        self.high_ratio_smooth = 0.0;
        self.odf_smooth = 0.0;
        self.prev_zcr = 0.0;
        self.prev_kick_odf = 0.0;
        self.track_peak_db = -60.0;
        self.track_peak_low_db = -60.0;
        self.memory.clear();
        self.novelty_head = 0;
        self.novelty_count = 0;
        self.novelty_accum = 0;
        self.structure_novelty = 0.0;
        self.chroma_fast = [0.0; 12];
        self.chroma_slow = [0.0; 12];
        self.chroma_ready = false;
        self.has_midi = false;
        self.chord_change = 0.0;
        self.melody_cd = 0.0;
        self.odf_ring = [0.0; ODF_RING_LEN];
        self.cum_score = [0.0; ODF_RING_LEN];
        self.odf_head = 0;
        self.odf_count = 0;
        self.bpm = 120.0;
        self.beat_phase = 0.0;
        self.pred_beat_phase = 0.0;
        self.pulse_clarity = 0.0;
        self.btrack_confidence = 0.0;
        self.bar_beat = 0;
        self.downbeat_slot = 0;
        self.downbeat_scores = [0.0; 4];
        self.last_kick_str = 0.0;
        self.recent_crash = 0.0;
        self.bar_count = 0;
        self.phrase_cd = 0.0;
        self.silence_timer = 0.0;
        self.kick_cd = 0.0;
        self.snare_cd = 0.0;
        self.hihat_cd = 0.0;
        self.crash_cd = 0.0;
        self.onset_count = 0;
        self.onset_head = 0;
        self.snare_count = 0;
        self.snare_head = 0;
        self.hihat_count = 0;
        self.hihat_head = 0;
        self.hihat_roll = 0.0;
        self.mood = MusicMood::Calm;
        self.energy = 0.0;
        self.buildup_charge = 0.0;
        self.buildup_hold = 0.0;
        self.pre_drop_arm = 0.0;
        self.pre_drop_hold = 0.0;
        self.quiet_bass_mem = 0.0;
        self.loud_recent_timer = 0.0;
        self.drop_intensity = 0.0;
        self.drop_hold = 0.0;
        self.drop_peak_low_db = -60.0;
        self.breakdown_timer = 0.0;
        self.guidance = TrackGuidance::default();
        self.clear_pending();
    }

    pub fn set_side_ratio(&mut self, ratio: f32) {
        let clamped = ratio.clamp(0.0, 1.0);
        self.side_ratio += (clamped - self.side_ratio) * 0.25;
    }

    pub fn set_guidance(&mut self, guidance: TrackGuidance) {
        self.guidance = guidance;
        if self.memory.count < 8 {
            if let Some(pk) = guidance.known_peak_db {
                if pk > self.track_peak_db {
                    self.track_peak_db = pk;
                }
            }
            if let Some(pk_low) = guidance.known_peak_low_db {
                if pk_low > self.track_peak_low_db {
                    self.track_peak_low_db = pk_low;
                }
            }
            if self.odf_count < 160 {
                if let Some(kb) = guidance.known_bpm {
                    if guidance.known_bpm_conf >= 0.35 {
                        self.bpm = kb.clamp(72.0, 185.0);
                    }
                }
            }
        }
    }

    pub fn track_sample(&self, is_silent: bool, drop_erupted: bool) -> TrackSample {
        TrackSample {
            energy: self.energy,
            drop_intensity: self.drop_intensity,
            drop_erupted,
            total_db: self.total_db_fast,
            low_db: self.low_db_fast,
            bpm: self.bpm,
            bpm_conf: self.btrack_confidence.min(self.pulse_clarity),
            music_confidence: self.music_confidence,
            is_silent,
        }
    }

    pub fn reset_latches(&mut self) {
        self.mood = MusicMood::Calm;
        self.buildup_charge = 0.0;
        self.buildup_hold = 0.0;
        self.pre_drop_arm = 0.0;
        self.pre_drop_hold = 0.0;
        self.quiet_bass_mem = 0.0;
        self.loud_recent_timer = 0.0;
        self.drop_intensity = 0.0;
        self.drop_hold = 0.0;
        self.breakdown_timer = 0.0;
        self.clear_pending();
    }

    fn clear_pending(&mut self) {
        self.pending_kick = false;
        self.pending_kick_strength = 0.0;
        self.pending_beat_tick = false;
        self.pending_downbeat = false;
        self.pending_phrase_change = false;
        self.pending_snare = false;
        self.pending_snare_strength = 0.0;
        self.pending_hihat = false;
        self.pending_crash = false;
        self.pending_drop_erupted = false;
        self.pending_melody_onset = 0.0;
        self.pending_melody_delta = 0.0;
    }

    pub fn push_samples(&mut self, samples: &[f32], sample_rate: u32) {
        let sr = sample_rate.max(8_000);
        if sr != self.filterbank.sample_rate || sr != self.k_filter.sample_rate {
            self.filterbank = LogFilterbank::build(sr);
            self.k_filter = KWeightFilter::new(sr);
            self.sample_rate = sr;
            self.pending.clear();
        }
        for &s in samples {
            if self.pending.len() >= MAX_PENDING_SAMPLES {
                let _ = self.pending.pop_front();
            }
            self.pending.push_back(s.clamp(-1.0, 1.0));
        }

        while self.pending.len() >= MIR_FFT_SIZE {
            self.process_hop();
            for _ in 0..MIR_HOP_SIZE {
                let _ = self.pending.pop_front();
            }
        }
    }

    pub fn step_frame(
        &mut self,
        dt: f32,
        active_audio: bool,
        smtc_playing: bool,
        isolated_process: bool,
    ) -> MusicTelemetry {
        let dt = dt.clamp(0.001, 0.08);
        if !active_audio {
            self.energy *= (-4.0 * dt).exp();
            self.sub_sustain *= (-5.0 * dt).exp();
            self.drop_intensity *= (-4.5 * dt).exp();
            self.buildup_charge *= (-8.0 * dt).exp();
            self.pre_drop_arm = 0.0;
            self.pre_drop_hold = 0.0;
            self.chord_change *= (-6.0 * dt).exp();
            self.hihat_roll *= (-6.0 * dt).exp();
            self.pulse_clarity *= (-3.0 * dt).exp();
            self.music_confidence *= (-3.5 * dt).exp();
            self.structure_novelty *= (-2.5 * dt).exp();
            if self.drop_intensity < 0.25 {
                self.mood = MusicMood::Calm;
            }
            self.clear_pending();
            return MusicTelemetry {
                mood: self.mood,
                music_confidence: self.music_confidence,
                drop_intensity: self.drop_intensity,
                buildup_charge: self.buildup_charge,
                is_silent: true,
                energy: self.energy,
                bpm: self.bpm,
                beat_phase: self.pred_beat_phase,
                bar_phase: 0.0,
                bar_count: self.bar_count,
                pulse_clarity: self.pulse_clarity,
                structure_novelty: self.structure_novelty,
                brightness: self.centroid_smooth,
                sub_sustain: self.sub_sustain,
                hihat_roll: self.hihat_roll,
                melody_pitch: self.melody_pitch,
                chord_change: self.chord_change,
                ..Default::default()
            };
        }

        let music_active = self.total_db_fast > -50.0
            || (self.hop_count > 0 && self.silence_timer < 0.45 && self.total_db_2s > -48.0);
        let is_silent = !music_active;
        if is_silent && (!smtc_playing || self.silence_timer >= 0.60) {
            self.pre_drop_arm = 0.0;
            self.pre_drop_hold = 0.0;
        }
        let effective_conf = if !music_active {
            0.0
        } else if isolated_process && smtc_playing {
            self.music_confidence.max(0.72)
        } else if smtc_playing {
            (self.music_confidence + 0.22).min(1.0)
        } else {
            self.music_confidence
        };

        let speech_gated = effective_conf < self.config.music_speech_gate
            && self.buildup_charge < 0.25
            && self.drop_intensity < 0.25;

        let bar_slot = (self.bar_beat + 4 - self.downbeat_slot) % 4;
        let bar_phase = (bar_slot as f32 + self.pred_beat_phase) * 0.25;
        let silero_prob = self.guidance.silero_speech_prob.unwrap_or(0.0).clamp(0.0, 1.0);
        let energy_class_hint = self.guidance.ai_energy_class.unwrap_or_else(|| {
            if self.energy < 0.34 {
                0
            } else if self.energy > 0.68 || self.mood == MusicMood::Drop {
                2
            } else {
                1
            }
        });

        let out = if speech_gated {
            MusicTelemetry {
                mood: MusicMood::Calm,
                music_confidence: effective_conf.clamp(0.0, 1.0),
                drop_intensity: self.drop_intensity.clamp(0.0, 0.15),
                is_silent,
                energy: (self.energy * 0.35).clamp(0.0, 0.25),
                bpm: self.bpm.clamp(72.0, 185.0),
                beat_phase: self.pred_beat_phase,
                bar_phase,
                bar_count: self.bar_count,
                pulse_clarity: self.pulse_clarity.clamp(0.0, 1.0),
                structure_novelty: self.structure_novelty.clamp(0.0, 1.0),
                brightness: self.centroid_smooth.clamp(0.0, 1.0),
                sub_sustain: 0.0,
                melody_pitch: self.melody_pitch.clamp(0.0, 1.0),
                chord_change: (self.chord_change * 0.2).clamp(0.0, 1.0),
                motion_scale: self.guidance.speed_bias.clamp(0.70, 1.30),
                lufs_db: self.last_lufs_db,
                side_ratio: self.side_ratio,
                is_speech_gated: true,
                silero_speech_prob: silero_prob,
                drop_eta_sec: self.guidance.drop_eta_sec,
                drop_eta_confident: self.guidance.drop_eta_confident,
                in_chorus: self.guidance.in_chorus,
                chorus_eta_sec: self.guidance.chorus_eta_sec,
                in_instrumental: self.guidance.in_instrumental,
                instrumental_eta_sec: self.guidance.instrumental_eta_sec,
                energy_class_hint,
                ..Default::default()
            }
        } else {
            MusicTelemetry {
                mood: self.mood,
                music_confidence: effective_conf.clamp(0.0, 1.0),
                drop_intensity: self.drop_intensity.clamp(0.0, 1.0),
                drop_erupted: self.pending_drop_erupted,
                buildup_charge: self.buildup_charge.clamp(0.0, 1.0),
                pre_drop_armed: self.pre_drop_arm > 0.35,
                is_silent,
                energy: self.energy.clamp(0.0, 1.0),
                bpm: self.bpm.clamp(72.0, 185.0),
                beat_phase: self.pred_beat_phase,
                bar_phase,
                bar_count: self.bar_count,
                pulse_clarity: self.pulse_clarity.clamp(0.0, 1.0),
                beat_tick: self.pending_beat_tick,
                is_downbeat: self.pending_downbeat,
                phrase_change: self.pending_phrase_change,
                structure_novelty: self.structure_novelty.clamp(0.0, 1.0),
                brightness: self.centroid_smooth.clamp(0.0, 1.0),
                sub_sustain: self.sub_sustain.clamp(0.0, 1.0),
                kick_hit: self.pending_kick,
                kick_strength: self.pending_kick_strength.clamp(0.0, 1.0),
                snare_hit: self.pending_snare,
                snare_strength: self.pending_snare_strength.clamp(0.0, 1.0),
                hihat_hit: self.pending_hihat,
                hihat_roll: self.hihat_roll.clamp(0.0, 1.0),
                crash_hit: self.pending_crash,
                melody_pitch: self.melody_pitch.clamp(0.0, 1.0),
                melody_note_onset: self.pending_melody_onset.clamp(0.0, 1.0),
                melody_delta: self.pending_melody_delta.clamp(-1.0, 1.0),
                chord_change: self.chord_change.clamp(0.0, 1.0),
                motion_scale: self.guidance.speed_bias.clamp(0.70, 1.30),
                lufs_db: self.last_lufs_db,
                side_ratio: self.side_ratio,
                is_speech_gated: false,
                silero_speech_prob: silero_prob,
                drop_eta_sec: self.guidance.drop_eta_sec,
                drop_eta_confident: self.guidance.drop_eta_confident,
                in_chorus: self.guidance.in_chorus,
                chorus_eta_sec: self.guidance.chorus_eta_sec,
                in_instrumental: self.guidance.in_instrumental,
                instrumental_eta_sec: self.guidance.instrumental_eta_sec,
                energy_class_hint,
            }
        };
        self.clear_pending();
        out
    }

    fn lufs_window_db(&self, window_hops: usize) -> f32 {
        let take = self.lufs_count.min(window_hops);
        if take == 0 {
            return -60.0;
        }
        let mut sum = 0.0f32;
        for i in 0..take {
            let idx = (self.lufs_head + LUFS_LONG_HOPS - 1 - i) % LUFS_LONG_HOPS;
            sum += self.lufs_ring[idx];
        }
        let mean = sum / take as f32;
        (-0.691 + 10.0 * mean.max(1e-10).log10()).clamp(-80.0, 6.0)
    }

    fn process_hop(&mut self) {
        let sr = self.sample_rate as f32;
        let df = sr / MIR_FFT_SIZE as f32;
        let hop_dt = MIR_HOP_SIZE as f32 / sr;
        let nyquist = MIR_FFT_SIZE / 2;

        self.hop_count += 1;
        self.time_sec += hop_dt;
        self.kick_cd = (self.kick_cd - hop_dt).max(0.0);
        self.snare_cd = (self.snare_cd - hop_dt).max(0.0);
        self.hihat_cd = (self.hihat_cd - hop_dt).max(0.0);
        self.crash_cd = (self.crash_cd - hop_dt).max(0.0);
        self.melody_cd = (self.melody_cd - hop_dt).max(0.0);
        self.drop_hold = (self.drop_hold - hop_dt).max(0.0);
        self.buildup_hold = (self.buildup_hold - hop_dt).max(0.0);
        self.pre_drop_hold = (self.pre_drop_hold - hop_dt).max(0.0);
        self.loud_recent_timer = (self.loud_recent_timer - hop_dt).max(0.0);
        self.phrase_cd = (self.phrase_cd - hop_dt).max(0.0);
        self.last_kick_str *= (-hop_dt / 0.35).exp();
        self.recent_crash *= (-hop_dt / 0.50).exp();

        // K-weighted perceptual loudness over newly arrived non-overlapping samples.
        let kw_energy = if self.hop_count == 1 {
            self.k_filter.process_energy(self.pending.iter().take(MIR_FFT_SIZE).copied())
        } else {
            self.k_filter
                .process_energy(self.pending.iter().skip(MIR_FFT_SIZE - MIR_HOP_SIZE).take(MIR_HOP_SIZE).copied())
        };
        self.lufs_ring[self.lufs_head] = kw_energy;
        self.lufs_head = (self.lufs_head + 1) % LUFS_LONG_HOPS;
        if self.lufs_count < LUFS_LONG_HOPS {
            self.lufs_count += 1;
        }
        let lufs_mom = self.lufs_window_db(LUFS_MOM_HOPS);
        let lufs_short = self.lufs_window_db(LUFS_LONG_HOPS);
        self.last_lufs_db = lufs_mom;

        // Apply Hann window, compute RMS and zero-crossing rate.
        let mut rms_acc = 0.0f32;
        let mut zcr_cross = 0usize;
        let mut prev_s = self.pending[0];
        for i in 0..MIR_FFT_SIZE {
            let s = self.pending[i];
            if i > 0 && ((s >= 0.0) != (prev_s >= 0.0)) {
                zcr_cross += 1;
            }
            prev_s = s;
            rms_acc += s * s;
            self.fft_buf[i] = Complex::new(s * self.window[i], 0.0);
        }
        let zcr = zcr_cross as f32 / (MIR_FFT_SIZE - 1) as f32;
        let zcr_delta = (zcr - self.prev_zcr).max(0.0);
        self.prev_zcr = zcr;
        let rms = (rms_acc / MIR_FFT_SIZE as f32).sqrt();
        let raw_db = 20.0 * rms.max(1e-5).log10();
        let total_db = if self.hop_count >= 4 {
            raw_db.max(lufs_mom - 2.0) * 0.45 + lufs_mom * 0.55
        } else {
            raw_db
        };

        self.fft
            .process_with_scratch(&mut self.fft_buf, &mut self.fft_scratch);

        let mag_scale = 4.0 / MIR_FFT_SIZE as f32;
        let mut p_sub = 0.0f32;
        let mut p_low = 0.0f32;
        let mut p_mid = 0.0f32;
        let mut p_high = 0.0f32;
        let mut p_vocal = 0.0f32;
        let mut cent_num = 0.0f32;
        let mut cent_den = 0.0f32;
        let mut cd_mid_sum = 0.0f32;
        let mut cd_mid_cnt = 0usize;
        let mut cd_high_sum = 0.0f32;
        let mut cd_high_cnt = 0usize;

        for i in 1..nyquist {
            let c = self.fft_buf[i];
            let re = c.re * mag_scale;
            let im = c.im * mag_scale;
            let mag = (re * re + im * im).sqrt();
            let phase = im.atan2(re);
            self.mag_buf[i] = mag;

            // Rectified complex-domain phase-deviation novelty (Dixon 2006)
            if self.hop_count > 2 {
                let pred_phase = 2.0 * self.prev_phase_1[i] - self.prev_phase_2[i];
                let pm = self.prev_mag_1[i];
                let freq = i as f32 * df;
                let cd_val = if mag >= pm * 0.98 {
                    let dx = re - pm * pred_phase.cos();
                    let dy = im - pm * pred_phase.sin();
                    (1.0 + 35.0 * (dx * dx + dy * dy).sqrt()).ln()
                } else {
                    0.0
                };
                if (210.0..3400.0).contains(&freq) {
                    cd_mid_sum += cd_val;
                    cd_mid_cnt += 1;
                } else if (3400.0..=16_000.0).contains(&freq) {
                    cd_high_sum += cd_val;
                    cd_high_cnt += 1;
                }
            }
            self.prev_phase_2[i] = self.prev_phase_1[i];
            self.prev_phase_1[i] = phase;
            self.prev_mag_1[i] = mag;

            let freq = i as f32 * df;
            let pwr = mag * mag;
            if (28.0..92.0).contains(&freq) {
                p_sub += pwr;
            }
            if (28.0..210.0).contains(&freq) {
                p_low += pwr;
            } else if (210.0..3400.0).contains(&freq) {
                p_mid += pwr;
                if (300.0..=2800.0).contains(&freq) {
                    p_vocal += pwr;
                }
            } else if (3400.0..=16_000.0).contains(&freq) {
                p_high += pwr;
            }
            if (60.0..=14_000.0).contains(&freq) {
                cent_num += mag * (freq / 60.0).log2();
                cent_den += mag;
            }
        }
        let cd_mid = if cd_mid_cnt > 0 {
            cd_mid_sum / cd_mid_cnt as f32
        } else {
            0.0
        };
        let cd_high = if cd_high_cnt > 0 {
            cd_high_sum / cd_high_cnt as f32
        } else {
            0.0
        };

        // Vocal syllabic modulation envelope (3-6 Hz speech cue)
        let vocal_rms = (p_vocal * 0.5).sqrt();
        if self.hop_count == 1 {
            self.vocal_env_fast = vocal_rms;
            self.vocal_env_slow = vocal_rms;
        } else {
            self.vocal_env_fast += (vocal_rms - self.vocal_env_fast) * (1.0 - (-hop_dt / 0.04).exp());
            self.vocal_env_slow += (vocal_rms - self.vocal_env_slow) * (1.0 - (-hop_dt / 0.30).exp());
        }
        let mod_inst = if self.vocal_env_slow > 0.008 {
            ((self.vocal_env_fast - self.vocal_env_slow).abs() / self.vocal_env_slow).clamp(0.0, 1.5)
        } else {
            0.0
        };
        self.vocal_mod_index += (mod_inst - self.vocal_mod_index) * (1.0 - (-hop_dt / 0.35).exp());

        let p_total = (p_low + p_mid + p_high).max(1e-9);
        let sub_ratio = (p_sub / p_total).clamp(0.0, 1.0);
        let low_ratio = (p_low / p_total).clamp(0.0, 1.0);
        let high_ratio = (p_high / p_total).clamp(0.0, 1.0);
        let mid_ratio = (p_mid / p_total).clamp(0.0, 1.0);
        let sub_db = 10.0 * (p_sub * 0.5).max(1e-6).log10();
        let low_db = 10.0 * (p_low * 0.5).max(1e-6).log10();

        let fast_k = 1.0 - (-hop_dt / 0.14).exp();
        let slow_k = 1.0 - (-hop_dt / 1.8).exp();
        if self.hop_count == 1 {
            self.total_db_fast = raw_db;
            self.total_db_2s = raw_db;
            self.sub_db_fast = sub_db;
            self.sub_db_2s = sub_db;
            self.low_db_fast = low_db;
            self.low_db_2s = low_db;
            self.track_peak_db = raw_db;
            self.track_peak_low_db = low_db;
        } else {
            self.total_db_fast += (raw_db - self.total_db_fast) * fast_k;
            let slow_ref = if self.lufs_count >= LUFS_MOM_HOPS * 2 {
                lufs_short.min(self.total_db_2s + 6.0).max(raw_db - 24.0) * 0.35 + raw_db * 0.65
            } else {
                raw_db
            };
            self.total_db_2s += (slow_ref - self.total_db_2s) * slow_k;
            self.sub_db_fast += (sub_db - self.sub_db_fast) * fast_k;
            self.sub_db_2s += (sub_db - self.sub_db_2s) * slow_k;
            self.low_db_fast += (low_db - self.low_db_fast) * fast_k;
            self.low_db_2s += (low_db - self.low_db_2s) * slow_k;
        }

        let ratio_k = 1.0 - (-hop_dt / 0.16).exp();
        self.sub_ratio_smooth += (sub_ratio - self.sub_ratio_smooth) * ratio_k;
        self.low_ratio_smooth += (low_ratio - self.low_ratio_smooth) * ratio_k;
        self.high_ratio_smooth += (high_ratio - self.high_ratio_smooth) * ratio_k;

        let centroid = if cent_den > 1e-4 {
            ((cent_num / cent_den) / (14_000.0f32 / 60.0).log2()).clamp(0.0, 1.0)
        } else {
            self.centroid_smooth
        };
        let cent_k = 1.0 - (-hop_dt / 0.25).exp();
        if self.hop_count == 1 {
            self.centroid_smooth = centroid;
            self.centroid_slope = 0.0;
        } else {
            let raw_slope = ((centroid - self.centroid_smooth) / 0.25).clamp(-1.5, 2.5);
            self.centroid_smooth += (centroid - self.centroid_smooth) * cent_k;
            self.centroid_slope +=
                (raw_slope - self.centroid_slope) * (1.0 - (-hop_dt / 0.35).exp());
        }

        // 72-bin log-frequency filterbank + log compression.
        let mut log_spec = [0.0f32; LOG_BINS];
        for (k, bw) in self.filterbank.weights.iter().enumerate() {
            let mut sum = 0.0f32;
            for &(bin, w) in bw {
                sum += self.mag_buf[bin] * w;
            }
            log_spec[k] = (1.0 + 100.0 * sum).ln();
        }

        // Causal online median-filter HPSS (harmonic vs percussive balance).
        self.log_hist[self.log_hist_head] = log_spec;
        self.log_hist_head = (self.log_hist_head + 1) % HPSS_T;
        if self.log_hist_count < HPSS_T {
            self.log_hist_count += 1;
        }
        if self.log_hist_count >= 5 {
            let mut harm_e = 0.0f32;
            let mut perc_e = 0.0f32;
            let mut t_buf = [0.0f32; HPSS_T];
            let mut f_buf = [0.0f32; 7];
            for (k, &spec_v) in log_spec.iter().enumerate() {
                for (t_i, dst) in t_buf.iter_mut().take(self.log_hist_count).enumerate() {
                    *dst = self.log_hist[t_i][k];
                }
                let hk = median_in_place(&mut t_buf[..self.log_hist_count]);
                let f_lo = k.saturating_sub(3);
                let f_hi = (k + 3).min(LOG_BINS - 1);
                let f_len = f_hi - f_lo + 1;
                f_buf[..f_len].copy_from_slice(&log_spec[f_lo..=f_hi]);
                let pk = median_in_place(&mut f_buf[..f_len]);
                let denom = (hk + pk + 1e-4).max(1e-4);
                harm_e += spec_v * (hk / denom);
                perc_e += spec_v * (pk / denom);
            }
            let pr = (perc_e / (harm_e + perc_e).max(1e-4)).clamp(0.0, 1.0);
            self.perc_ratio_smooth += (pr - self.perc_ratio_smooth) * (1.0 - (-hop_dt / 0.25).exp());
        }

        // Böck & Widmer SuperFlux: 3-bin max-filter at lag 2.
        let mut sf = [0.0f32; LOG_BINS];
        if !self.has_prev_log {
            self.prev_log_1 = log_spec;
            self.prev_log_2 = log_spec;
            self.has_prev_log = true;
        } else {
            for (k, slot) in sf.iter_mut().enumerate() {
                let ref_max = self.prev_log_2[k.saturating_sub(1)]
                    .max(self.prev_log_2[k])
                    .max(self.prev_log_2[(k + 1).min(LOG_BINS - 1)]);
                *slot = (log_spec[k] - ref_max).max(0.0);
            }
            self.prev_log_2 = self.prev_log_1;
            self.prev_log_1 = log_spec;
        }

        let band_sf = |lo: usize, hi: usize| -> f32 {
            let hi = hi.max(lo + 1).min(LOG_BINS);
            let mut sum = 0.0f32;
            let mut peak = 0.0f32;
            for &v in &sf[lo..hi] {
                sum += v;
                if v > peak {
                    peak = v;
                }
            }
            let mean = sum / (hi - lo) as f32;
            mean + 0.35 * peak
        };

        let sf_sub = band_sf(0, self.filterbank.sub_end);
        let sf_kick = band_sf(self.filterbank.kick_start, self.filterbank.low_end);
        let sf_mid = band_sf(self.filterbank.low_end, self.filterbank.high_start);
        let sf_high = band_sf(self.filterbank.high_start, LOG_BINS);

        let mh_slice = &sf[self.filterbank.low_end..LOG_BINS];
        let active_bins = mh_slice.iter().filter(|&&v| v > 0.12).count();
        let active_frac = active_bins as f32 / mh_slice.len().max(1) as f32;
        let sf_snare = (sf_mid + 0.65 * sf_high)
            * (0.15 + 1.45 * active_frac)
            * (1.0 + (zcr_delta * 1.8).min(0.65));

        let odf = self.config.weight_sub * sf_sub
            + self.config.weight_kick * sf_kick
            + self.config.weight_mid * (sf_mid + 0.22 * cd_mid)
            + self.config.weight_high * (sf_high + 0.18 * cd_high);
        self.odf_smooth += (odf - self.odf_smooth) * (1.0 - (-hop_dt / 0.25).exp());

        // Adaptive stem peak picking using 32-hop mean + MAD.
        let kick_odf = sf_kick + 0.65 * sf_sub;
        let (k_mean, k_mad) = self.kick_stats.mean_and_mad();
        let (s_mean, s_mad) = self.snare_stats.mean_and_mad();
        let (h_mean, h_mad) = self.high_stats.mean_and_mad();
        let (o_mean, o_mad) = self.odf_stats.mean_and_mad();

        let kick_thr = k_mean + 1.55 * k_mad + 0.22;
        let snare_thr = s_mean + 1.75 * s_mad + 0.20;
        let hihat_thr = h_mean + 1.65 * h_mad + 0.16;
        let crash_thr = h_mean + 3.0 * h_mad + 0.45;
        let odf_thr = o_mean + 1.6 * o_mad + 0.55;

        let music_active = raw_db > -50.0;
        if music_active {
            self.silence_timer = 0.0;
            self.track_peak_db = (self.track_peak_db - 0.035 * hop_dt).max(self.total_db_fast);
            self.track_peak_low_db = (self.track_peak_low_db - 0.035 * hop_dt).max(self.low_db_fast);
        } else {
            self.silence_timer += hop_dt;
            if self.silence_timer >= 0.75 {
                self.reset_latches();
            }
        }
        let kick_hit = self.kick_cd <= 0.0
            && kick_odf > kick_thr
            && kick_odf >= self.prev_kick_odf * 0.82
            && low_ratio > 0.08
            && raw_db > -44.0;
        self.prev_kick_odf = kick_odf;
        let snare_hit = self.snare_cd <= 0.0
            && sf_snare > snare_thr
            && active_frac >= 0.12
            && raw_db > -44.0;
        let hihat_hit = self.hihat_cd <= 0.0
            && sf_high > hihat_thr
            && high_ratio > 0.05
            && raw_db > -46.0;
        let crash_hit = self.crash_cd <= 0.0
            && sf_high > crash_thr
            && high_ratio > 0.18
            && raw_db > -40.0;

        self.kick_stats.push(kick_odf);
        self.snare_stats.push(sf_snare);
        self.high_stats.push(sf_high);
        self.odf_stats.push(odf);

        if kick_hit {
            self.kick_cd = 0.14;
            let strength = ((kick_odf - kick_thr * 0.5) / 2.2).clamp(0.30, 1.0);
            self.pending_kick = true;
            self.last_kick_str = strength;
            if strength > self.pending_kick_strength {
                self.pending_kick_strength = strength;
            }
            self.push_onset();
            if self.beat_phase < 0.30 || self.beat_phase > 0.70 || strength > 0.78 {
                let pull = if self.btrack_confidence > 0.45 {
                    0.28
                } else {
                    0.42
                };
                if self.beat_phase > 0.5 {
                    self.beat_phase += (1.0 - self.beat_phase) * pull;
                } else {
                    self.beat_phase *= 1.0 - pull;
                }
            }
        }
        if snare_hit {
            self.snare_cd = 0.13;
            let strength = ((sf_snare - snare_thr * 0.5) / 2.6).clamp(0.30, 1.0);
            self.pending_snare = true;
            if strength > self.pending_snare_strength {
                self.pending_snare_strength = strength;
            }
            self.push_onset();
            self.snare_times[self.snare_head] = self.time_sec;
            self.snare_head = (self.snare_head + 1) % self.snare_times.len();
            if self.snare_count < self.snare_times.len() {
                self.snare_count += 1;
            }
        }
        if hihat_hit {
            self.hihat_cd = 0.065;
            self.pending_hihat = true;
            self.hihat_times[self.hihat_head] = self.time_sec;
            self.hihat_head = (self.hihat_head + 1) % self.hihat_times.len();
            if self.hihat_count < self.hihat_times.len() {
                self.hihat_count += 1;
            }
        }
        if crash_hit {
            self.crash_cd = 0.65;
            self.recent_crash = 1.0;
            self.pending_crash = true;
        }
        if !kick_hit && !snare_hit && odf > odf_thr && raw_db > -44.0 {
            self.push_onset();
        }

        // BTrack-style DP + harmonic comb autocorrelation tempo tracker.
        self.odf_ring[self.odf_head] = odf;
        self.odf_head = (self.odf_head + 1) % ODF_RING_LEN;
        if self.odf_count < ODF_RING_LEN {
            self.odf_count += 1;
        }
        if self.hop_count.is_multiple_of(16) && self.odf_count >= 160 {
            self.update_tempo_btrack(sr);
        }

        // Raw PLL beat phase advance & 4-beat downbeat slot scoring.
        let grid_active = music_active || (self.silence_timer < 0.45 && self.total_db_2s > -48.0);
        let prev_raw_phase = self.beat_phase;
        self.beat_phase = (self.beat_phase + hop_dt * (self.bpm / 60.0)).rem_euclid(1.0);
        if grid_active && self.beat_phase < prev_raw_phase {
            for s in &mut self.downbeat_scores {
                *s *= 0.92;
            }
            let slot_idx = (self.bar_beat as usize).min(3);
            self.downbeat_scores[slot_idx] +=
                self.sub_sustain + 1.3 * self.last_kick_str + 1.6 * self.chord_change + 0.8 * self.recent_crash;
            self.bar_beat = (self.bar_beat + 1) % 4;
            if self.bar_beat == 0 {
                let mut best_slot = 0u8;
                let mut best_sc = self.downbeat_scores[0];
                for (i, &score) in self.downbeat_scores.iter().enumerate().skip(1) {
                    if score > best_sc {
                        best_sc = score;
                        best_slot = i as u8;
                    }
                }
                self.downbeat_slot = best_slot;
                self.bar_count += 1;
            }
        }

        // Predictive latency-compensated beat phase.
        let lead_beats = (self.config.latency_comp_ms.clamp(0.0, 120.0) / 1000.0) * (self.bpm / 60.0);
        let prev_pred = self.pred_beat_phase;
        self.pred_beat_phase = (self.beat_phase + lead_beats).rem_euclid(1.0);
        if grid_active && self.pred_beat_phase < prev_pred {
            if self.pulse_clarity >= 0.28 || self.btrack_confidence >= 0.35 {
                self.pending_beat_tick = true;
            }
            if self.bar_beat == self.downbeat_slot {
                self.pending_downbeat = true;
            }
            if self.bar_beat == 0 && self.bar_count > 0 && self.bar_count.is_multiple_of(4) && self.phrase_cd <= 0.0 {
                self.pending_phrase_change = true;
                self.phrase_cd = 3.5;
            }
        }

        // Harmonic Chroma (HCDF) + Salience Melodic Pitch Tracker.
        self.update_harmony_and_melody(df, hop_dt, music_active, sf_snare, snare_hit);

        // Online Foote structural novelty.
        self.novelty_accum += 1;
        if self.novelty_accum >= 9 && music_active {
            self.novelty_accum = 0;
            let lufs_n = ((total_db + 50.0) / 42.0).clamp(0.0, 1.0);
            let vec = [
                lufs_n,
                sub_ratio,
                low_ratio,
                mid_ratio,
                high_ratio,
                (self.odf_smooth / 2.5).clamp(0.0, 1.0),
            ];
            self.novelty_ring[self.novelty_head] = vec;
            self.novelty_head = (self.novelty_head + 1) % NOVELTY_CAP;
            if self.novelty_count < NOVELTY_CAP {
                self.novelty_count += 1;
            }
            if self.novelty_count >= 24 {
                let half = self.novelty_count / 2;
                let start = if self.novelty_count == NOVELTY_CAP {
                    self.novelty_head
                } else {
                    0
                };
                let mut m_old = [0.0f32; 6];
                let mut m_new = [0.0f32; 6];
                for i in 0..half {
                    let v = self.novelty_ring[(start + i) % NOVELTY_CAP];
                    for d in 0..6 {
                        m_old[d] += v[d];
                    }
                }
                let new_len = self.novelty_count - half;
                for i in half..self.novelty_count {
                    let v = self.novelty_ring[(start + i) % NOVELTY_CAP];
                    for d in 0..6 {
                        m_new[d] += v[d];
                    }
                }
                let mut dot = 0.0f32;
                let mut n_old = 0.0f32;
                let mut n_new = 0.0f32;
                let mut l2 = 0.0f32;
                for d in 0..6 {
                    let a = m_old[d] / half as f32;
                    let b = m_new[d] / new_len as f32;
                    dot += a * b;
                    n_old += a * a;
                    n_new += b * b;
                    l2 += (a - b) * (a - b);
                }
                let cos_d = 1.0 - (dot / (n_old.sqrt() * n_new.sqrt()).max(1e-5)).clamp(0.0, 1.0);
                let nov = (cos_d * 2.5 + l2.sqrt() * 0.55).clamp(0.0, 1.0);
                self.structure_novelty += (nov - self.structure_novelty) * 0.40;
            }
        } else if !music_active {
            self.structure_novelty *= (-hop_dt / 0.5).exp();
        }

        if music_active
            && (self.chord_change > 0.62 || self.structure_novelty > 0.45)
            && self.phrase_cd <= 0.0
        {
            self.pending_phrase_change = true;
            self.phrase_cd = 3.5;
        }

        // Rolling onset rates.
        let recent_onsets = self
            .onset_times
            .iter()
            .take(self.onset_count)
            .filter(|&&t| self.time_sec - t <= 2.0)
            .count();
        let onset_rate = recent_onsets as f32 / 2.0;

        let recent_snares = self
            .snare_times
            .iter()
            .take(self.snare_count)
            .filter(|&&t| self.time_sec - t <= 1.5)
            .count();
        let snare_recent_rate = recent_snares as f32 / 1.5;

        let recent_hats = self
            .hihat_times
            .iter()
            .take(self.hihat_count)
            .filter(|&&t| self.time_sec - t <= 0.65)
            .count();
        let raw_roll = ((recent_hats as f32 - 3.0) / 6.0).clamp(0.0, 1.0);
        self.hihat_roll += (raw_roll - self.hihat_roll) * (1.0 - (-hop_dt / 0.14).exp());

        // Online Music-vs-Speech confidence
        let sub_cue = ((self.sub_ratio_smooth - 0.03) / 0.14).clamp(0.0, 1.0);
        let rhythm_cue = self.pulse_clarity.max(self.btrack_confidence * 0.90);
        let tonal_cue = ((self.chroma_conc_smooth - 0.34) / 0.36).clamp(0.0, 1.0);
        let perc_cue = ((self.perc_ratio_smooth - 0.28) / 0.35).clamp(0.0, 1.0)
            * (onset_rate / 3.0).clamp(0.0, 1.0);
        let base_conf = (0.42 * sub_cue + 0.34 * rhythm_cue + 0.24 * tonal_cue + 0.22 * perc_cue)
            .clamp(0.0, 1.0);
        let mut looks_like_speech = self.sub_ratio_smooth < 0.04
            && rhythm_cue < 0.28
            && self.vocal_mod_index > 0.20
            && self.chroma_conc_smooth < 0.48
            && self.side_ratio < 0.28;
        let silero = self.guidance.silero_speech_prob;
        let mut raw_music_conf = if !music_active {
            0.0
        } else {
            if let Some(sp) = silero {
                if sp >= 0.58
                    && self.sub_ratio_smooth < 0.06
                    && rhythm_cue < 0.34
                    && self.perc_ratio_smooth < 0.42
                    && self.side_ratio < 0.30
                {
                    looks_like_speech = true;
                }
            }
            if looks_like_speech {
                if silero.is_some_and(|sp| sp >= 0.58) {
                    (base_conf * 0.22).min(0.16)
                } else {
                    (base_conf * 0.30).min(0.22)
                }
            } else {
                base_conf
            }
        };
        if let Some(sp) = silero {
            if sp < 0.25
                && music_active
                && !looks_like_speech
                && (sub_cue > 0.18 || rhythm_cue > 0.25 || tonal_cue > 0.35)
            {
                raw_music_conf = (raw_music_conf + 0.12).min(1.0);
            }
        }
        let conf_k = 1.0 - (-hop_dt / 0.22).exp();
        self.music_confidence += (raw_music_conf - self.music_confidence) * conf_k;

        // ~58-second rolling song memory.
        self.memory.maybe_push(raw_db, sub_db, low_db);
        let mem_ready = self.memory.ready();
        let (total_p20, total_p50, total_p90) = self.memory.percentiles(|e| e.total_db);
        let (_, sub_p50, _) = self.memory.percentiles(|e| e.sub_db);
        let (_, low_p50, _) = self.memory.percentiles(|e| e.low_db);
        let track_spread = total_p90 - total_p20;

        let total_vs_med = self.total_db_fast - total_p50;
        let sub_vs_med = self.sub_db_fast - sub_p50;
        let low_vs_med = self.low_db_fast - low_p50;
        let sub_vs_recent = self.sub_db_fast - self.sub_db_2s;
        let low_vs_recent = self.low_db_fast - self.low_db_2s;
        let total_vs_recent = self.total_db_fast - self.total_db_2s;

        // Volume-invariant bass presence and rhythmic drive.
        let bass_presence = ((self.low_ratio_smooth - 0.12) / 0.34).clamp(0.0, 1.0);
        let sub_presence = ((self.sub_ratio_smooth - 0.05) / 0.26).clamp(0.0, 1.0);
        let flux_drive = (self.odf_smooth / 2.2).clamp(0.0, 1.0);
        let rhythm_score = (0.45 * (onset_rate / 4.2).clamp(0.0, 1.0)
            + 0.35 * rhythm_cue
            + 0.20 * flux_drive)
            .clamp(0.0, 1.0);

        let total_vs_peak = ((self.total_db_fast - (self.track_peak_db - 6.0)) / 6.0).clamp(0.0, 1.0);
        let abs_loud = ((total_db + 44.0) / 36.0).clamp(0.0, 1.0);
        let loud_factor = if mem_ready {
            0.60 * total_vs_peak + 0.40 * abs_loud
        } else {
            abs_loud
        };
        let energy_target = if music_active {
            (0.46 * rhythm_score + 0.30 * bass_presence + 0.24 * loud_factor).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.energy += (energy_target - self.energy) * (1.0 - (-hop_dt / 0.18).exp());

        let sub_target = if music_active {
            (sub_presence * (0.35 + 0.65 * ((self.sub_db_fast + 42.0) / 30.0).clamp(0.0, 1.0)))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.sub_sustain += (sub_target - self.sub_sustain) * (1.0 - (-hop_dt / 0.09).exp());

        if self.total_db_fast > total_p50 - 2.0 && bass_presence > 0.25 && music_active {
            self.loud_recent_timer = 1.8;
        }

        // Buildup & pre-drop pause arming.
        let bass_retracted = self.sub_ratio_smooth < 0.13
            || (mem_ready && sub_vs_med < -2.5)
            || low_vs_recent < -2.8;
        let tension_rising = (self.centroid_slope > 0.09
            && self.total_db_fast > self.total_db_2s - 1.0)
            || (snare_recent_rate >= 2.2 && self.total_db_fast >= self.total_db_2s - 1.5)
            || (self.hihat_roll > 0.40 && self.total_db_fast > self.total_db_2s + 0.6)
            || (self.high_ratio_smooth > 0.22 && self.total_db_fast > self.total_db_2s + 1.4);

        if bass_retracted && tension_rising && self.total_db_fast > -44.0 {
            self.buildup_charge = (self.buildup_charge + hop_dt * 0.45).min(1.0);
            self.buildup_hold = 2.2;
        }

        if self.sub_ratio_smooth < 0.10 || (mem_ready && low_vs_med < -3.0) {
            self.quiet_bass_mem = (self.quiet_bass_mem + hop_dt * 0.75).min(1.0);
        } else {
            self.quiet_bass_mem *= (-hop_dt / 2.5).exp();
        }

        let was_loud_recently = self.loud_recent_timer > 0.0;
        if self.silence_timer >= 0.70 {
            self.pre_drop_arm = 0.0;
            self.pre_drop_hold = 0.0;
        } else if (self.buildup_charge > 0.25
            && self.total_db_fast < self.total_db_2s - 5.2
            && self.silence_timer < 0.70)
            || (was_loud_recently
                && self.total_db_fast < self.total_db_2s - 6.0
                && self.silence_timer < 0.50
                && self.total_db_fast > -56.0)
            || (self.buildup_charge >= 0.72
                && bass_retracted
                && (snare_recent_rate >= 2.8 || self.hihat_roll > 0.55)
                && music_active)
        {
            self.pre_drop_arm = 1.0;
            self.pre_drop_hold = 1.6;
        } else if self.pre_drop_hold <= 0.0 {
            self.pre_drop_arm *= (-hop_dt / 0.25).exp();
        }

        if self.pre_drop_arm <= 0.35 && self.buildup_hold <= 0.0 {
            self.buildup_charge *= (-hop_dt / 0.85).exp();
        }

        // Track memory & LRCLIB structural lookahead anticipation
        if music_active && self.silence_timer < 0.45 {
            if let Some(eta) = self.guidance.drop_eta_sec {
                if (1.3..=3.2).contains(&eta) && self.mood != MusicMood::Drop {
                    let boost = if self.guidance.drop_eta_confident {
                        0.52
                    } else {
                        0.38
                    };
                    self.buildup_charge = self.buildup_charge.max(boost);
                    self.buildup_hold = self.buildup_hold.max(1.2);
                } else if (0.05..=1.25).contains(&eta)
                    && self.mood != MusicMood::Drop
                    && (self.guidance.drop_eta_confident || self.buildup_charge > 0.30)
                {
                    self.pre_drop_arm = self.pre_drop_arm.max(0.85);
                    self.pre_drop_hold = self.pre_drop_hold.max(0.85);
                }
            }
            if self.guidance.future_energy_delta > 0.28 && self.mood != MusicMood::Drop {
                self.buildup_charge = (self.buildup_charge + hop_dt * 0.22).min(0.75);
            }
            if self.guidance.chorus_eta_sec.is_some_and(|e| e <= 1.5)
                && self.mood == MusicMood::Calm
                && self.energy > 0.22
            {
                self.buildup_charge = (self.buildup_charge + hop_dt * 0.18).min(0.50);
            }
        }

        let low_vs_peak = ((self.low_db_fast - (self.track_peak_low_db - 9.0)) / 9.0).clamp(0.0, 1.0);
        let low_floor_gate = ((self.low_ratio_smooth - 0.08) / 0.14).clamp(0.0, 1.0);
        let chorus_contrast = track_spread > 4.0 && total_vs_med > 1.8;
        let loud_banger = rhythm_score >= 0.62
            && onset_rate >= 3.2
            && self.low_ratio_smooth >= 0.16
            && self.total_db_fast > -34.0
            && total_vs_peak > 0.68
            && (self.perc_ratio_smooth > 0.32 || self.sub_ratio_smooth > 0.14);
        let effective_bass = if mem_ready && (chorus_contrast || loud_banger) {
            bass_presence.max(low_vs_peak * 0.88 * low_floor_gate)
        } else {
            bass_presence
        };

        // 3-Path Non-Choking Drop Detector.
        let bass_impact = kick_hit || sf_sub > 0.45 || sf_kick > 0.55 || odf > 1.2;
        let predicted_drop_window = self.guidance.drop_eta_confident
            && self
                .guidance
                .drop_eta_sec
                .is_some_and(|e| (-0.20..=0.45).contains(&e));
        let path_a_standard = (self.buildup_charge > 0.28
            || self.pre_drop_arm > 0.35
            || self.quiet_bass_mem > 0.35)
            && (sub_vs_recent > 3.8 || low_vs_recent > 3.5 || total_vs_recent > 4.2)
            && (effective_bass > 0.28
                || self.low_ratio_smooth > 0.22
                || (total_vs_recent > 4.5 && low_vs_recent > 3.5 && self.low_ratio_smooth > 0.11))
            && bass_impact
            && music_active;
        let path_a_predicted = predicted_drop_window
            && (sub_vs_recent > 1.8 || low_vs_recent > 1.8 || total_vs_recent > 2.0)
            && bass_impact
            && music_active;
        let path_a = path_a_standard || path_a_predicted;

        let low_lift = if mem_ready {
            ((low_vs_med + 3.0) / 6.0).clamp(0.0, 1.0)
        } else {
            bass_presence
        };
        let sub_lift = if mem_ready {
            ((sub_vs_med + 3.0) / 6.0).clamp(0.0, 1.0)
        } else {
            sub_presence
        };
        let heavy_bass = 0.65 * effective_bass + 0.35 * low_lift.max(sub_lift);
        let loud_ok = if mem_ready && track_spread > 3.5 {
            ((total_vs_med + 1.0) / 4.5).clamp(0.15, 1.0)
        } else {
            1.0
        };
        let metal_lift = if mem_ready && track_spread > 3.5 {
            ((total_vs_med - 1.2) / 3.8).clamp(0.0, 1.0) * (rhythm_score * 1.15).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let wall_of_sound = if mem_ready
            && total_vs_peak > 0.60
            && low_vs_peak > 0.55
            && self.low_ratio_smooth > 0.12
            && (onset_rate >= 1.2 || self.odf_smooth >= 0.25)
            && (chorus_contrast || loud_banger)
        {
            (total_vs_peak * (0.30 + 0.70 * rhythm_score) * 1.12).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let raw_sustained = (heavy_bass * (0.30 + 0.70 * rhythm_score) * (0.55 + 0.45 * loud_ok))
            .max(metal_lift)
            .max(wall_of_sound);
        let rhythm_gate = (rhythm_score / 0.34).clamp(0.0, 1.0);
        let path_b = ((raw_sustained * rhythm_gate - 0.34) / 0.46).clamp(0.0, 1.0);

        let path_c = (sub_vs_recent > 5.5 || low_vs_recent > 5.0)
            && (effective_bass > 0.35
                || (total_vs_recent > 4.5 && low_vs_recent > 3.5 && self.low_ratio_smooth > 0.11))
            && (kick_hit || sf_sub > 0.70 || sf_kick > 0.80)
            && music_active;

        if path_a {
            self.drop_intensity = 1.0;
            self.pending_drop_erupted = true;
            self.drop_hold = 1.4;
            self.drop_peak_low_db = self.low_db_fast;
            self.buildup_charge = 0.0;
            self.buildup_hold = 0.0;
            self.pre_drop_arm = 0.0;
            self.pre_drop_hold = 0.0;
            self.quiet_bass_mem = 0.0;
            self.breakdown_timer = 0.0;
            self.bar_beat = 0;
            self.downbeat_slot = 0;
        } else if path_c {
            let was_drop = self.mood == MusicMood::Drop;
            self.drop_intensity = self.drop_intensity.max(0.88);
            self.drop_hold = self.drop_hold.max(1.1);
            self.drop_peak_low_db = self.drop_peak_low_db.max(self.low_db_fast);
            self.breakdown_timer = 0.0;
            if !was_drop {
                self.pending_drop_erupted = true;
                self.bar_beat = 0;
                self.downbeat_slot = 0;
            }
        } else {
            let is_breakdown = !music_active
                || (self.low_db_fast < self.drop_peak_low_db - 5.2 && effective_bass < 0.25)
                || (mem_ready && total_vs_med < -3.0 && effective_bass < 0.20);

            if is_breakdown {
                self.breakdown_timer += hop_dt;
                if self.breakdown_timer >= 0.26 {
                    self.drop_hold = 0.0;
                    self.drop_intensity *= (-6.5 * hop_dt).exp();
                }
            } else {
                self.breakdown_timer = 0.0;
                if path_b >= 0.48 && (kick_hit || sf_sub > 0.45) {
                    self.drop_hold = self.drop_hold.max(0.75);
                }
                if self.drop_hold > 0.0 || path_b >= 0.48 {
                    let target = if self.drop_hold > 0.0 {
                        path_b.max(0.74)
                    } else {
                        path_b
                    };
                    let rate = if target > self.drop_intensity { 9.0 } else { 0.65 };
                    self.drop_intensity += (target - self.drop_intensity) * (1.0 - (-rate * hop_dt).exp());
                    if self.drop_intensity >= self.config.drop_enter_threshold {
                        self.drop_peak_low_db +=
                            (self.low_db_fast - self.drop_peak_low_db) * (1.0 - (-hop_dt / 1.4).exp());
                    }
                } else {
                    let rate = if path_b > self.drop_intensity {
                        4.0
                    } else if self.mood == MusicMood::Drop {
                        0.65
                    } else {
                        2.0
                    };
                    self.drop_intensity += (path_b - self.drop_intensity) * (1.0 - (-rate * hop_dt).exp());
                }
            }
        }

        // Hysteretic mood classification driven by MusicAiConfig + TrackGuidance thresholds.
        let sens = self.guidance.drop_sensitivity.clamp(0.65, 1.35);
        let chorus_bonus = if self.guidance.in_chorus && music_active {
            0.04
        } else {
            0.0
        };
        let eff_drop_enter = (self.config.drop_enter_threshold / sens - chorus_bonus).clamp(0.36, 0.78);
        let eff_drop_exit =
            (self.config.drop_exit_threshold / sens - chorus_bonus * 0.5).clamp(0.24, 0.62);
        let prev_mood = self.mood;
        let in_drop = if prev_mood == MusicMood::Drop && self.breakdown_timer < 0.26 {
            self.drop_intensity >= eff_drop_exit
        } else {
            self.drop_intensity >= eff_drop_enter
        };
        let in_buildup = if prev_mood == MusicMood::Buildup {
            self.buildup_charge >= self.config.buildup_exit_threshold || self.pre_drop_arm > 0.28
        } else {
            self.buildup_charge >= self.config.buildup_enter_threshold || self.pre_drop_arm > 0.40
        };
        let in_groove = if prev_mood == MusicMood::Groove {
            rhythm_score >= self.config.groove_exit_threshold || self.energy >= 0.30
        } else {
            rhythm_score >= self.config.groove_enter_threshold || self.energy >= 0.42
        };
        if in_drop {
            self.mood = MusicMood::Drop;
            if prev_mood != MusicMood::Drop {
                self.pending_drop_erupted = true;
                self.drop_peak_low_db = self.low_db_fast;
                self.bar_beat = 0;
                self.downbeat_slot = 0;
            }
        } else if in_buildup {
            self.mood = MusicMood::Buildup;
        } else if in_groove {
            self.mood = MusicMood::Groove;
        } else {
            self.mood = MusicMood::Calm;
        }
    }

    fn push_onset(&mut self) {
        self.onset_times[self.onset_head] = self.time_sec;
        self.onset_head = (self.onset_head + 1) % self.onset_times.len();
        if self.onset_count < self.onset_times.len() {
            self.onset_count += 1;
        }
    }

    fn update_tempo_btrack(&mut self, sr: f32) {
        let n = self.odf_count;
        let mut raw_sig = [0.0f32; ODF_RING_LEN];
        let mut sig = [0.0f32; ODF_RING_LEN];
        let start = if n == ODF_RING_LEN { self.odf_head } else { 0 };
        let mut mean = 0.0f32;
        for i in 0..n {
            let v = self.odf_ring[(start + i) % ODF_RING_LEN];
            raw_sig[i] = v;
            sig[i] = v;
            mean += v;
        }
        mean /= n as f32;
        let mut zero_lag = 0.0f32;
        for dst in sig.iter_mut().take(n) {
            *dst -= mean;
            zero_lag += *dst * *dst;
        }
        if zero_lag / (n as f32) < 0.02 {
            self.pulse_clarity *= 0.72;
            self.btrack_confidence *= 0.72;
            return;
        }

        let hop_rate = sr / MIR_HOP_SIZE as f32;
        let min_lag = ((60.0 / 185.0) * hop_rate).floor().max(8.0) as usize;
        let max_lag = ((60.0 / 72.0) * hop_rate).ceil().min((n / 2) as f32) as usize;
        if max_lag <= min_lag {
            return;
        }

        let autocorr = |lag: usize| -> f32 {
            if lag >= n {
                return 0.0;
            }
            let cnt = n - lag;
            let mut sum = 0.0f32;
            for i in 0..cnt {
                sum += sig[i] * sig[i + lag];
            }
            sum / (zero_lag * (cnt as f32 / n as f32)).max(1e-5)
        };

        let mut best_score = 0.0f32;
        let mut best_raw = 0.0f32;
        let mut best_bpm = self.bpm;
        for lag in min_lag..=max_lag {
            let r1 = autocorr(lag).max(0.0);
            let r2 = if lag * 2 < n {
                autocorr(lag * 2).max(0.0)
            } else {
                0.0
            };
            let r3 = if lag * 3 < n {
                autocorr(lag * 3).max(0.0)
            } else {
                0.0
            };
            let bpm = (60.0 * hop_rate) / lag as f32;
            let z = (bpm - 128.0) / 48.0;
            let prior = (-0.5 * z * z).exp() * 0.15 + 0.85;
            let cont_z = (bpm - self.bpm) / 14.0;
            let cont = 1.0 + 0.18 * (-0.5 * cont_z * cont_z).exp();
            let mem_prior = if let Some(kb) = self.guidance.known_bpm {
                if self.guidance.known_bpm_conf >= 0.35 {
                    let kz = (bpm - kb) / 8.0;
                    1.0 + 0.22 * self.guidance.known_bpm_conf * (-0.5 * kz * kz).exp()
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let score = (r1 + 0.50 * r2 + 0.25 * r3) * prior * cont * mem_prior;
            if score > best_score {
                best_score = score;
                best_raw = r1;
                best_bpm = bpm;
            }
        }

        let clarity = (best_raw * 1.25).clamp(0.0, 1.0);
        self.pulse_clarity += (clarity - self.pulse_clarity) * 0.35;
        if self.pulse_clarity > 0.25 {
            let pull = if self.pulse_clarity > 0.45 { 0.38 } else { 0.16 };
            self.bpm += (best_bpm.clamp(72.0, 185.0) - self.bpm) * pull;
        }

        // BTrack-style cumulative score DP confidence over the recent window.
        let win = n.min(256);
        let offset = n - win;
        let period = ((60.0 * hop_rate) / self.bpm).round().clamp(16.0, 90.0) as usize;
        let sigma = (period as f32 * 0.14).max(1.5);
        let alpha = 0.90f32;
        let d_lo = (period / 2).max(4);
        for t in 0..win {
            let mut best_prev = 0.0f32;
            let d_hi = (period * 3 / 2).min(t);
            if d_hi >= d_lo {
                for d in d_lo..=d_hi {
                    let diff = (d as f32 - period as f32) / sigma;
                    let g = (-0.5 * diff * diff).exp();
                    let cand = self.cum_score[t - d] * g;
                    if cand > best_prev {
                        best_prev = cand;
                    }
                }
            }
            self.cum_score[t] = (1.0 - alpha) * raw_sig[offset + t] + alpha * best_prev;
        }
        let tail_start = win.saturating_sub(period * 2);
        let tail = &self.cum_score[tail_start..win];
        if !tail.is_empty() {
            let tail_mean = tail.iter().sum::<f32>() / tail.len() as f32;
            let tail_peak = tail.iter().copied().fold(0.0f32, f32::max);
            let conf = ((tail_peak - tail_mean) / tail_mean.max(0.25)).clamp(0.0, 1.0);
            self.btrack_confidence += (conf - self.btrack_confidence) * 0.35;
        }
        if win > 0 && self.btrack_confidence > 0.30 && self.pulse_clarity > 0.25 {
            let p_start = win.saturating_sub(period);
            let recent = &self.cum_score[p_start..win];
            let mut peak_off = 0usize;
            let mut peak_val = f32::NEG_INFINITY;
            for (off, &sc) in recent.iter().enumerate() {
                if sc > peak_val {
                    peak_val = sc;
                    peak_off = off;
                }
            }
            let peak_idx = p_start + peak_off;
            let age = (win - 1).saturating_sub(peak_idx);
            let dp_phase = (age as f32 / period as f32).rem_euclid(1.0);
            let err = (dp_phase - self.beat_phase + 0.5).rem_euclid(1.0) - 0.5;
            self.beat_phase =
                (self.beat_phase + err * (0.28 * self.btrack_confidence)).rem_euclid(1.0);
        }
    }

    fn update_harmony_and_melody(
        &mut self,
        df: f32,
        hop_dt: f32,
        music_active: bool,
        sf_snare: f32,
        snare_hit: bool,
    ) {
        if !music_active {
            self.chord_change *= (-hop_dt / 0.15).exp();
            return;
        }

        // 12-bin musical Chroma (C..B, 110..3520 Hz)
        let mut chroma = [0.0f32; 12];
        for &(bin, pc, w) in &self.filterbank.chroma_bins {
            let m = self.mag_buf[bin];
            chroma[pc] += m * m * w;
        }
        let norm = chroma.iter().map(|&v| v * v).sum::<f32>().sqrt();
        if norm > 1e-4 {
            let mut max_c = 0.0f32;
            for v in &mut chroma {
                *v /= norm;
                if *v > max_c {
                    max_c = *v;
                }
            }
            self.chroma_conc_smooth +=
                (max_c - self.chroma_conc_smooth) * (1.0 - (-hop_dt / 0.25).exp());

            if !self.chroma_ready {
                self.chroma_fast = chroma;
                self.chroma_slow = chroma;
                self.chroma_ready = true;
            } else {
                let fk = 1.0 - (-hop_dt / 0.08).exp();
                let sk = 1.0 - (-hop_dt / 0.65).exp();
                for i in 0..12 {
                    self.chroma_fast[i] += (chroma[i] - self.chroma_fast[i]) * fk;
                    self.chroma_slow[i] += (chroma[i] - self.chroma_slow[i]) * sk;
                }
            }
            let nf = self.chroma_fast.iter().map(|&v| v * v).sum::<f32>().sqrt().max(1e-5);
            let ns = self.chroma_slow.iter().map(|&v| v * v).sum::<f32>().sqrt().max(1e-5);
            let dot: f32 = self
                .chroma_fast
                .iter()
                .zip(self.chroma_slow.iter())
                .map(|(&a, &b)| (a / nf) * (b / ns))
                .sum();
            let raw_change = (1.0 - dot.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let target = if raw_change > 0.08 {
                (raw_change * 1.65).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let ck = if target > self.chord_change { 0.48 } else { 0.14 };
            self.chord_change += (target - self.chord_change) * ck;
        } else {
            self.chord_change *= (-hop_dt / 0.15).exp();
            self.chroma_conc_smooth *= (-hop_dt / 0.30).exp();
        }

        // Harmonic-salience melodic peak tracker (160..3200 Hz).
        let nyquist = MIR_FFT_SIZE / 2;
        let k_min = ((160.0 / df).ceil() as usize).max(5);
        let k_max = ((3200.0 / df).floor() as usize).min(nyquist.saturating_sub(5));
        if k_max <= k_min {
            return;
        }

        let mut best_k = k_min;
        let mut best_salience = 0.0f32;
        let mut best_prom = 0.0f32;

        for k in k_min..=k_max {
            let m = self.mag_buf[k];
            if m <= self.mag_buf[k - 1] || m < self.mag_buf[k + 1] || m < 0.015 {
                continue;
            }
            let h2 = if k * 2 < nyquist { self.mag_buf[k * 2] } else { 0.0 };
            let salience = m + 0.45 * h2;
            if salience > best_salience {
                let mut bg = 0.0f32;
                let mut bg_cnt = 0usize;
                for offset in [-4i32, -3, -2, 2, 3, 4] {
                    let idx = (k as i32 + offset) as usize;
                    bg += self.mag_buf[idx];
                    bg_cnt += 1;
                }
                let avg_bg = (bg / bg_cnt as f32).max(1e-4);
                let prom = m / avg_bg;
                best_salience = salience;
                best_k = k;
                best_prom = prom;
            }
        }

        let peak_log = (1.0 + 100.0 * self.mag_buf[best_k]).ln();
        let (mf_mean, mf_mad) = self.mel_flux_stats.mean_and_mad();
        let peak_flux = (peak_log - mf_mean).max(0.0);
        self.mel_flux_stats.push(peak_log);

        if best_prom >= 3.2 && best_salience > 0.025 {
            let l = self.mag_buf[best_k - 1].max(1e-6).ln();
            let c = self.mag_buf[best_k].max(1e-6).ln();
            let r = self.mag_buf[best_k + 1].max(1e-6).ln();
            let denom = l - 2.0 * c + r;
            let off = if denom < -1e-5 {
                (0.5 * (l - r) / denom).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            let freq = (best_k as f32 + off) * df;
            let midi = 69.0 + 12.0 * (freq / 440.0).log2();
            let pitch_norm = ((midi - 52.0) / 48.0).clamp(0.0, 1.0);
            let pk = 1.0 - (-hop_dt / 0.055).exp();
            self.melody_pitch += (pitch_norm - self.melody_pitch) * pk;

            let pitch_jump = if self.has_midi {
                midi - self.last_midi
            } else {
                0.0
            };
            let attack_spike = peak_flux > mf_mad * 2.0 + 0.55 && !snare_hit && sf_snare < 1.8;
            if self.melody_cd <= 0.0 && self.has_midi && (pitch_jump.abs() >= 1.2 || attack_spike) {
                self.melody_cd = 0.095;
                let strength = ((best_prom / 9.0).clamp(0.30, 1.0)
                    * if pitch_jump.abs() >= 1.2 { 1.0 } else { 0.72 })
                .clamp(0.25, 1.0);
                let delta = (pitch_jump / 12.0).clamp(-1.0, 1.0);
                if strength > self.pending_melody_onset {
                    self.pending_melody_onset = strength;
                    self.pending_melody_delta = delta;
                }
                self.last_midi = midi;
            } else if !self.has_midi || pitch_jump.abs() >= 1.2 {
                self.last_midi = midi;
                self.has_midi = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn feed_signal(ai: &mut MusicAi, samples: &[f32], sr: u32) -> Vec<MusicTelemetry> {
        let mut out = Vec::new();
        let frame_dt = MIR_HOP_SIZE as f32 / sr as f32;
        for chunk in samples.chunks(MIR_HOP_SIZE) {
            ai.push_samples(chunk, sr);
            out.push(ai.step_frame(frame_dt, true, true, false));
        }
        out
    }

    fn feed_signal_raw(ai: &mut MusicAi, samples: &[f32], sr: u32) -> Vec<MusicTelemetry> {
        let mut out = Vec::new();
        let frame_dt = MIR_HOP_SIZE as f32 / sr as f32;
        for chunk in samples.chunks(MIR_HOP_SIZE) {
            ai.push_samples(chunk, sr);
            out.push(ai.step_frame(frame_dt, true, false, false));
        }
        out
    }

    fn lcg_noise(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let v = (*seed >> 8) as f32 / 16_777_215.0;
        v * 2.0 - 1.0
    }

    fn render_phonk_loop(sr: u32, duration_sec: f32, bpm: f32) -> Vec<f32> {
        let n = (sr as f32 * duration_sec) as usize;
        let beat_sec = 60.0 / bpm;
        let mut out = vec![0.0f32; n];
        let mut seed = 0x5EED_CAFEu32;
        let mut kick_phase = 0.0f32;

        for (i, slot) in out.iter_mut().enumerate() {
            let t = i as f32 / sr as f32;
            let beat_pos = t / beat_sec;
            let beat_idx = beat_pos.floor() as usize;
            let bt = (beat_pos - beat_pos.floor()) * beat_sec;

            let f_kick = 50.0 + 135.0 * (-bt * 26.0).exp();
            kick_phase += TAU * f_kick / sr as f32;
            let kick_env = (-bt * 7.5).exp();
            let sub808 = (TAU * 52.0 * t).sin() * 0.42 * (-bt * 1.4).exp();
            let kick = kick_phase.sin() * 0.65 * kick_env + sub808;

            let mut snare = 0.0f32;
            if beat_idx % 2 == 1 {
                let nval = lcg_noise(&mut seed);
                let body = (TAU * 195.0 * bt).sin();
                snare = (nval * 0.55 + body * 0.35) * (-bt * 16.0).exp();
            }

            let half_bt = ((beat_pos * 2.0) - (beat_pos * 2.0).floor()) * (beat_sec * 0.5);
            let n_hat = lcg_noise(&mut seed) - lcg_noise(&mut seed) * 0.5;
            let hat = n_hat * 0.22 * (-half_bt * 45.0).exp();

            *slot = (kick + snare + hat).tanh();
        }
        out
    }

    #[test]
    fn superflux_rejects_vibrato_and_detects_melodic_notes() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();

        let n_vib = (sr as f32 * 1.5) as usize;
        let mut phase = 0.0f32;
        let vib: Vec<f32> = (0..n_vib)
            .map(|i| {
                let t = i as f32 / sr as f32;
                let freq = 440.0 + 12.0 * (TAU * 5.5 * t).sin();
                phase += TAU * freq / sr as f32;
                phase.sin() * 0.5
            })
            .collect();
        let vib_frames = feed_signal(&mut ai, &vib, sr);
        let vib_onsets = vib_frames
            .iter()
            .skip(15)
            .filter(|f| f.melody_note_onset > 0.25)
            .count();
        assert!(vib_onsets <= 1, "vibrato produced {vib_onsets} false onsets");

        let notes = [261.63f32, 392.00, 523.25];
        let mut note_seq = Vec::new();
        for &f in &notes {
            for i in 0..((sr as f32 * 0.45) as usize) {
                let t = i as f32 / sr as f32;
                let env = (1.0 - (-t * 140.0).exp()) * (-t * 2.2).exp();
                note_seq.push((TAU * f * t).sin() * 0.55 * env);
            }
        }
        let seq_frames = feed_signal(&mut ai, &note_seq, sr);
        let max_onset = seq_frames
            .iter()
            .map(|f| f.melody_note_onset)
            .fold(0.0f32, f32::max);
        let max_delta = seq_frames
            .iter()
            .map(|f| f.melody_delta)
            .fold(-1.0f32, f32::max);
        let max_chord = seq_frames
            .iter()
            .map(|f| f.chord_change)
            .fold(0.0f32, f32::max);
        let final_pitch = seq_frames.last().unwrap().melody_pitch;
        let first_note_pitch = seq_frames[12].melody_pitch;

        assert!(max_onset > 0.35, "expected melody onset > 0.35, got {max_onset}");
        assert!(max_delta > 0.25, "expected positive melody delta > 0.25, got {max_delta}");
        assert!(max_chord > 0.35, "expected chord_change > 0.35, got {max_chord}");
        assert!(
            final_pitch > first_note_pitch + 0.12,
            "expected pitch rise: {first_note_pitch} -> {final_pitch}"
        );
    }

    #[test]
    fn buildup_fakeout_pause_into_808_drop_erupts_immediately() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let mut seed = 0x1234_5678u32;
        let mut sig = Vec::new();

        let n_build = (sr as f32 * 3.0) as usize;
        let mut prev_n = 0.0f32;
        for i in 0..n_build {
            let t = i as f32 / sr as f32;
            let raw_n = lcg_noise(&mut seed);
            let hp = raw_n - prev_n;
            prev_n = raw_n;
            let roll_rate = 4.0 + t * 5.0;
            let rt = (t * roll_rate).fract();
            let gain = 0.15 + 0.45 * (t / 3.0);
            sig.push(hp * gain * (-rt * 14.0).exp());
        }

        sig.extend(std::iter::repeat_n(0.0f32, (sr as f32 * 0.35) as usize));

        let build_frames = feed_signal(&mut ai, &sig, sr);
        assert!(
            build_frames.iter().any(|f| f.buildup_charge > 0.30),
            "expected buildup charge > 0.30"
        );
        assert!(
            build_frames.last().unwrap().pre_drop_armed,
            "expected pre_drop_armed after fakeout pause"
        );

        let drop_sig = render_phonk_loop(sr, 1.5, 140.0);
        let drop_frames = feed_signal(&mut ai, &drop_sig, sr);
        assert!(
            drop_frames.iter().any(|f| f.drop_erupted),
            "expected drop_erupted flag"
        );
        let peak_drop = drop_frames
            .iter()
            .map(|f| f.drop_intensity)
            .fold(0.0f32, f32::max);
        assert!(peak_drop > 0.85, "expected peak drop > 0.85, got {peak_drop}");
        assert!(drop_frames.iter().any(|f| f.mood == MusicMood::Drop));
    }

    #[test]
    fn sustained_brickwall_phonk_loop_drops_without_quiet_intro() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let phonk = render_phonk_loop(sr, 6.0, 135.0);
        let frames = feed_signal(&mut ai, &phonk, sr);
        let tail = &frames[frames.len() / 2..];

        let peak_drop = tail
            .iter()
            .map(|f| f.drop_intensity)
            .fold(0.0f32, f32::max);
        let avg_bpm = tail.iter().map(|f| f.bpm).sum::<f32>() / tail.len() as f32;
        assert!(peak_drop > 0.68, "expected phonk drop > 0.68, got {peak_drop}");
        assert!(tail.iter().any(|f| f.mood == MusicMood::Drop));
        assert!(
            (120.0..=150.0).contains(&avg_bpm),
            "expected tracked BPM in 120..=150, got {avg_bpm}"
        );
    }

    #[test]
    fn flat_loud_sustained_chord_stays_calm() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let n = sr as usize * 5;
        let chord: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / sr as f32;
                0.45 * (TAU * 150.0 * t).sin() + 0.35 * (TAU * 440.0 * t).sin()
            })
            .collect();
        let frames = feed_signal(&mut ai, &chord, sr);
        let after_warmup = &frames[40..];
        let max_drop = after_warmup
            .iter()
            .map(|f| f.drop_intensity)
            .fold(0.0f32, f32::max);
        assert!(max_drop < 0.25, "expected flat chord drop < 0.25, got {max_drop}");
        assert!(after_warmup.iter().all(|f| f.mood != MusicMood::Drop));
    }

    #[test]
    fn breakdown_after_drop_brakes_promptly() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let phonk = render_phonk_loop(sr, 4.0, 135.0);
        let _ = feed_signal(&mut ai, &phonk, sr);
        assert!(ai.drop_intensity > 0.60, "expected active drop before breakdown");

        let n_pad = (sr as f32 * 0.85) as usize;
        let pad: Vec<f32> = (0..n_pad)
            .map(|i| {
                let t = i as f32 / sr as f32;
                0.05 * (TAU * 350.0 * t).sin() + 0.04 * (TAU * 550.0 * t).sin()
            })
            .collect();
        let bd_frames = feed_signal(&mut ai, &pad, sr);
        let final_drop = bd_frames.last().unwrap().drop_intensity;
        assert!(final_drop < 0.35, "expected breakdown drop < 0.35, got {final_drop}");
    }

    #[test]
    fn reset_track_clears_state() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let phonk = render_phonk_loop(sr, 3.0, 135.0);
        let _ = feed_signal(&mut ai, &phonk, sr);
        assert!(ai.memory.count > 0);
        ai.reset_track();
        assert_eq!(ai.memory.count, 0);
        assert_eq!(ai.odf_count, 0);
        assert_eq!(ai.mood, MusicMood::Calm);
        assert_eq!(ai.drop_intensity, 0.0);
        assert_eq!(ai.buildup_charge, 0.0);
        assert_eq!(ai.pre_drop_arm, 0.0);
    }

    #[test]
    fn bright_supersaw_rock_drop_with_modest_low_ratio_still_drops() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let mut seed = 0xCAFE_BABEu32;

        let n_verse = (sr as f32 * 2.5) as usize;
        let verse: Vec<f32> = (0..n_verse)
            .map(|i| {
                let t = i as f32 / sr as f32;
                0.06 * (TAU * 260.0 * t).sin() + 0.04 * (TAU * 390.0 * t).sin()
            })
            .collect();
        let _ = feed_signal(&mut ai, &verse, sr);

        let n_chorus = (sr as f32 * 4.0) as usize;
        let beat_sec = 60.0 / 138.0;
        let mut chorus = vec![0.0f32; n_chorus];
        for (i, slot) in chorus.iter_mut().enumerate() {
            let t = i as f32 / sr as f32;
            let beat_pos = t / beat_sec;
            let beat_idx = beat_pos.floor() as usize;
            let bt = (beat_pos - beat_pos.floor()) * beat_sec;

            let supersaw = (TAU * 400.0 * t).sin() * 0.24
                + (TAU * 600.0 * t).sin() * 0.22
                + (TAU * 800.0 * t).sin() * 0.20
                + (TAU * 1200.0 * t).sin() * 0.18
                + (TAU * 2400.0 * t).sin() * 0.16;
            let bass_kick = (TAU * 90.0 * t).sin() * (0.28 + 0.28 * (-bt * 9.0).exp());
            let mut cymbal = lcg_noise(&mut seed) * 0.16 * (-bt * 12.0).exp();
            if beat_idx % 2 == 1 {
                cymbal += lcg_noise(&mut seed) * 0.34 * (-bt * 15.0).exp();
            }
            *slot = (supersaw + bass_kick + cymbal).tanh();
        }
        let frames = feed_signal(&mut ai, &chorus, sr);
        let peak_drop = frames
            .iter()
            .map(|f| f.drop_intensity)
            .fold(0.0f32, f32::max);
        assert!(
            peak_drop > 0.68,
            "expected bright chorus drop > 0.68, got {peak_drop}"
        );
        assert!(frames.iter().any(|f| f.mood == MusicMood::Drop));
    }

    #[test]
    fn beat_grid_emits_beat_ticks_and_phrase_changes() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let phonk = render_phonk_loop(sr, 8.5, 135.0);
        let frames = feed_signal(&mut ai, &phonk, sr);
        let beat_ticks = frames.iter().filter(|f| f.beat_tick).count();
        let phrase_changes = frames.iter().filter(|f| f.phrase_change).count();
        assert!(beat_ticks >= 4, "expected >= 4 beat_ticks, got {beat_ticks}");
        assert!(
            phrase_changes >= 1,
            "expected >= 1 phrase_change, got {phrase_changes}"
        );
    }

    #[test]
    fn bright_acoustic_verse_and_quiet_intro_beat_do_not_false_trigger() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();

        let n_verse = (sr as f32 * 3.0) as usize;
        let verse: Vec<f32> = (0..n_verse)
            .map(|i| {
                let t = i as f32 / sr as f32;
                0.10 * (TAU * 440.0 * t).sin()
                    + 0.08 * (TAU * 1320.0 * t).sin()
                    + 0.08 * (TAU * 4800.0 * t).sin()
            })
            .collect();
        let verse_frames = feed_signal(&mut ai, &verse, sr);
        let max_buildup = verse_frames
            .iter()
            .skip(20)
            .map(|f| f.buildup_charge)
            .fold(0.0f32, f32::max);
        assert!(
            max_buildup < 0.30,
            "steady bright verse false-triggered buildup: {max_buildup}"
        );
        assert!(verse_frames.iter().skip(20).all(|f| f.mood != MusicMood::Drop));

        ai.reset_track();
        let mut seed = 0xABCD_1234u32;
        let beat_sec = 60.0 / 115.0;
        let n_intro = (sr as f32 * 4.0) as usize;
        let intro: Vec<f32> = (0..n_intro)
            .map(|i| {
                let t = i as f32 / sr as f32;
                let beat_pos = t / beat_sec;
                let bt = (beat_pos - beat_pos.floor()) * beat_sec;
                let soft_kick = (TAU * 95.0 * t).sin() * 0.06 * (-bt * 10.0).exp();
                let soft_chords = (TAU * 300.0 * t).sin() * 0.06 + (TAU * 600.0 * t).sin() * 0.04;
                let soft_hat = lcg_noise(&mut seed) * 0.02 * (-bt * 30.0).exp();
                soft_kick + soft_chords + soft_hat
            })
            .collect();
        let intro_frames = feed_signal(&mut ai, &intro, sr);
        let max_intro_drop = intro_frames
            .iter()
            .skip(25)
            .map(|f| f.drop_intensity)
            .fold(0.0f32, f32::max);
        assert!(
            max_intro_drop < 0.48,
            "quiet intro groove false-triggered drop: {max_intro_drop}"
        );
        assert!(intro_frames.iter().skip(25).all(|f| f.mood != MusicMood::Drop));
    }

    #[test]
    fn speech_and_system_click_have_low_music_confidence_and_never_drop() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let mut seed = 0x9988_7766u32;
        let n = (sr as f32 * 3.5) as usize;
        let mut speech = vec![0.0f32; n];

        for (i, slot) in speech.iter_mut().enumerate() {
            let t = i as f32 / sr as f32;
            // 4 Hz irregular syllabic modulation over midband formant noise (no sub-bass).
            let env = (0.12 + 0.88 * (TAU * 4.2 * t).sin().max(0.0).powf(2.0))
                * (0.55 + 0.45 * (TAU * 1.1 * t).sin());
            let mut formant = 0.0f32;
            for f in [380.0f32, 620.0, 910.0, 1280.0, 1740.0, 2230.0, 2650.0] {
                formant += (TAU * f * t + lcg_noise(&mut seed) * 0.25).sin() * 0.11;
            }
            // Brief sharp system notification click at t = 1.8s
            let click = if (1.80..1.815).contains(&t) {
                (TAU * 1400.0 * t).sin() * 0.45
            } else {
                0.0
            };
            *slot = (formant * env * 0.55 + click).clamp(-1.0, 1.0);
        }

        let frames = feed_signal_raw(&mut ai, &speech, sr);
        let tail = &frames[frames.len() / 2..];
        let avg_conf = tail.iter().map(|f| f.music_confidence).sum::<f32>() / tail.len() as f32;
        let max_drop = tail.iter().map(|f| f.drop_intensity).fold(0.0f32, f32::max);
        assert!(
            avg_conf < 0.36,
            "expected speech avg music_confidence < 0.36, got {avg_conf}"
        );
        assert!(max_drop < 0.20, "expected speech drop < 0.20, got {max_drop}");
        assert!(tail.iter().all(|f| f.mood == MusicMood::Calm));
    }

    #[test]
    fn k_weighting_lufs_and_latency_compensation_advance_beat_phase() {
        let sr = 48_000u32;
        let mut kw_low = KWeightFilter::new(sr);
        let e_low = kw_low.process_energy((0..8192).map(|i| 0.5 * (TAU * 18.0 * i as f32 / sr as f32).sin()));
        let mut kw_mid = KWeightFilter::new(sr);
        let e_mid = kw_mid.process_energy((0..8192).map(|i| 0.5 * (TAU * 1000.0 * i as f32 / sr as f32).sin()));
        assert!(e_mid > e_low * 10.0, "expected K-weighting to attenuate 18 Hz: low={e_low}, mid={e_mid}");

        let cfg0 = MusicAiConfig {
            latency_comp_ms: 0.0,
            ..Default::default()
        };
        let cfg80 = MusicAiConfig {
            latency_comp_ms: 80.0,
            ..Default::default()
        };
        let mut ai0 = MusicAi::with_config(cfg0);
        let mut ai80 = MusicAi::with_config(cfg80);
        let phonk = render_phonk_loop(sr, 2.5, 120.0);
        let f0 = feed_signal(&mut ai0, &phonk, sr).last().copied().unwrap();
        let f80 = feed_signal(&mut ai80, &phonk, sr).last().copied().unwrap();
        let lead = (f80.beat_phase - f0.beat_phase).rem_euclid(1.0);
        assert!(lead > 0.08 && lead < 0.28, "expected ~0.16 beat lead from 80ms comp, got {lead}");
    }

    #[test]
    fn attenuated_minus12db_phonk_loop_still_triggers_drop() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let phonk: Vec<f32> = render_phonk_loop(sr, 7.0, 132.0)
            .into_iter()
            .map(|s| s * 0.25)
            .collect();
        let frames = feed_signal(&mut ai, &phonk, sr);
        let max_drop = frames
            .iter()
            .map(|f| f.drop_intensity)
            .fold(0.0f32, f32::max);
        let reached_drop = frames.iter().any(|f| f.mood == MusicMood::Drop);
        assert!(
            max_drop >= 0.52,
            "expected -12dB phonk drop_intensity >= 0.52, got {max_drop}"
        );
        assert!(reached_drop, "expected -12dB phonk loop to reach MusicMood::Drop");
    }

    #[test]
    fn btrack_dp_locks_phase_on_regular_pulse() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let beat_sec = 60.0 / 128.0;
        let n = (sr as f32 * 8.0) as usize;
        let mut seed = 0x1357_2468u32;
        let pulse: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / sr as f32;
                let beat_pos = t / beat_sec;
                let bt = (beat_pos - beat_pos.floor()) * beat_sec;
                let env = (-bt * 24.0).exp();
                let mid = (TAU * 920.0 * t).sin() * 0.45
                    + (TAU * 1_640.0 * t).sin() * 0.35
                    + (TAU * 2_280.0 * t).sin() * 0.22
                    + lcg_noise(&mut seed) * 0.28;
                (mid * env).clamp(-1.0, 1.0)
            })
            .collect();
        let frames = feed_signal(&mut ai, &pulse, sr);
        let beat_ticks = frames.iter().filter(|f| f.beat_tick).count();
        assert!(
            ai.btrack_confidence > 0.25,
            "expected btrack_confidence > 0.25, got {}",
            ai.btrack_confidence
        );
        assert!(
            beat_ticks >= 4,
            "expected >= 4 beat_ticks on mid-band pulse, got {beat_ticks}"
        );
    }

    #[test]
    fn sudden_pause_mid_drop_clears_predrop_and_sets_silent() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        let phonk = render_phonk_loop(sr, 4.5, 134.0);
        let _ = feed_signal(&mut ai, &phonk, sr);

        let dt = MIR_HOP_SIZE as f32 / sr as f32;
        let mut last = MusicTelemetry::default();
        for _ in 0..40 {
            last = ai.step_frame(dt, false, false, false);
        }
        assert!(last.is_silent, "expected is_silent when audio stops");
        assert!(
            !last.pre_drop_armed,
            "expected pre_drop_armed cleared on sudden pause"
        );

        let silence = vec![0.0f32; sr as usize];
        let mut last_sil = MusicTelemetry::default();
        for chunk in silence.chunks(MIR_HOP_SIZE) {
            ai.push_samples(chunk, sr);
            last_sil = ai.step_frame(dt, true, false, false);
        }
        assert!(last_sil.is_silent, "expected is_silent on digital silence");
        assert!(
            !last_sil.pre_drop_armed,
            "expected pre_drop_armed cleared on paused silence"
        );
    }

    #[test]
    fn silero_vad_suppresses_pure_speech_but_preserves_singing_over_beat() {
        let sr = 48_000u32;
        let mut seed = 0x517E_2026u32;
        let n = (sr as f32 * 3.0) as usize;
        let mut speech = vec![0.0f32; n];
        for (i, slot) in speech.iter_mut().enumerate() {
            let t = i as f32 / sr as f32;
            // Irregular syllabic modulation across vocal formants (no sub-bass or metronomic pulse).
            let env = (0.10 + 0.90 * (TAU * 3.7 * t).sin().max(0.0).powf(2.0))
                * (0.45 + 0.55 * (TAU * 1.3 * t + 0.6).sin().max(0.0));
            let mut formant = 0.0f32;
            for f in [360.0f32, 610.0, 940.0, 1_310.0, 1_780.0, 2_290.0] {
                formant += (TAU * f * t + lcg_noise(&mut seed) * 0.25).sin() * 0.12;
            }
            *slot = (formant * env * 0.55).clamp(-1.0, 1.0);
        }

        let mut ai_speech = MusicAi::new();
        ai_speech.set_guidance(TrackGuidance {
            silero_speech_prob: Some(0.90),
            ..Default::default()
        });
        let sp_frames = feed_signal_raw(&mut ai_speech, &speech, sr);
        let sp_conf = sp_frames.last().unwrap().music_confidence;
        assert!(sp_conf < 0.20, "expected Silero pure speech conf < 0.20, got {sp_conf}");

        let phonk = render_phonk_loop(sr, 3.0, 132.0);
        let mut ai_sing = MusicAi::new();
        ai_sing.set_guidance(TrackGuidance {
            silero_speech_prob: Some(0.90),
            ..Default::default()
        });
        let sing_frames = feed_signal_raw(&mut ai_sing, &phonk, sr);
        let sing_conf = sing_frames.last().unwrap().music_confidence;
        assert!(
            sing_conf > 0.45,
            "expected singing over beat preserved > 0.45, got {sing_conf}"
        );
    }

    #[test]
    fn track_memory_lookahead_arms_predrop_and_erupts_on_known_drop() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        ai.set_guidance(TrackGuidance {
            known_peak_db: Some(-6.0),
            known_peak_low_db: Some(-9.0),
            drop_eta_sec: Some(0.8),
            drop_eta_confident: true,
            ..Default::default()
        });
        let intro: Vec<f32> = (0..(sr as usize))
            .map(|i| {
                let t = i as f32 / sr as f32;
                0.18 * (TAU * 320.0 * t).sin() + 0.12 * (TAU * 640.0 * t).sin()
            })
            .collect();
        let pre_frames = feed_signal(&mut ai, &intro, sr);
        assert!(
            pre_frames.last().unwrap().pre_drop_armed,
            "expected known drop ETA 0.8s to arm pre_drop"
        );

        ai.set_guidance(TrackGuidance {
            known_peak_db: Some(-6.0),
            known_peak_low_db: Some(-9.0),
            drop_eta_sec: Some(0.05),
            drop_eta_confident: true,
            ..Default::default()
        });
        let hit = render_phonk_loop(sr, 0.8, 138.0);
        let hit_frames = feed_signal(&mut ai, &hit, sr);
        assert!(
            hit_frames.iter().any(|f| f.drop_erupted),
            "expected drop_erupted on known drop window"
        );
    }

    #[test]
    fn ai_profile_drop_sensitivity_moderates_ballads_and_sharpens_bangers() {
        let sr = 48_000u32;
        let mid_groove: Vec<f32> = render_phonk_loop(sr, 4.5, 128.0)
            .into_iter()
            .map(|s| s * 0.45)
            .collect();

        let mut ai_ballad = MusicAi::new();
        ai_ballad.set_guidance(TrackGuidance {
            drop_sensitivity: 0.65,
            speed_bias: 0.78,
            ..Default::default()
        });
        let ballad_frames = feed_signal(&mut ai_ballad, &mid_groove, sr);
        assert!(
            (ballad_frames.last().unwrap().motion_scale - 0.78).abs() < 0.01,
            "expected motion_scale 0.78"
        );

        let mut ai_banger = MusicAi::new();
        ai_banger.set_guidance(TrackGuidance {
            drop_sensitivity: 1.35,
            speed_bias: 1.25,
            ..Default::default()
        });
        let banger_frames = feed_signal(&mut ai_banger, &mid_groove, sr);
        let banger_drops = banger_frames.iter().filter(|f| f.mood == MusicMood::Drop).count();
        let ballad_drops = ballad_frames.iter().filter(|f| f.mood == MusicMood::Drop).count();
        assert!(
            banger_drops >= ballad_drops,
            "expected banger drops ({banger_drops}) >= ballad drops ({ballad_drops})"
        );
        assert!((banger_frames.last().unwrap().motion_scale - 1.25).abs() < 0.01);
    }

    #[test]
    fn track_memory_bpm_prior_stabilizes_tempo_estimate() {
        let sr = 48_000u32;
        let mut ai = MusicAi::new();
        ai.set_guidance(TrackGuidance {
            known_bpm: Some(140.0),
            known_bpm_conf: 0.85,
            ..Default::default()
        });
        assert!((ai.bpm - 140.0).abs() < 0.1);
        let phonk = render_phonk_loop(sr, 4.0, 140.0);
        let frames = feed_signal(&mut ai, &phonk, sr);
        let final_bpm = frames.last().unwrap().bpm;
        assert!(
            (132.0..=148.0).contains(&final_bpm),
            "expected BPM locked near 140, got {final_bpm}"
        );
    }
}
