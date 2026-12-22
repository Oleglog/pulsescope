use std::collections::VecDeque;
use std::env;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tract_onnx::prelude::*;
use tract_onnx::tract_core::model::{TypedRunnableModel, TypedSimpleState};

pub const VAD_SAMPLE_RATE: u32 = 16_000;
pub const VAD_FRAME_SAMPLES: usize = 512;
const VAD_CONTEXT_SAMPLES: usize = 64;
const VAD_INPUT_SAMPLES: usize = VAD_CONTEXT_SAMPLES + VAD_FRAME_SAMPLES;
const VAD_STATE_LEN: usize = 2 * 128;
const MAX_QUEUE_SAMPLES: usize = 16_000;

static SILERO_VAD_ONNX: &[u8] = include_bytes!("../assets/silero_vad_16k.onnx");

pub fn custom_model_path() -> PathBuf {
    if let Some(appdata) = env::var_os("APPDATA") {
        PathBuf::from(appdata)
            .join("pulsescope")
            .join("models")
            .join("silero_vad_16k.onnx")
    } else {
        PathBuf::from("models").join("silero_vad_16k.onnx")
    }
}

fn load_model_from_bytes(bytes: &[u8]) -> Option<Arc<TypedRunnableModel>> {
    let mut cursor = Cursor::new(bytes);
    let model = tract_onnx::onnx()
        .model_for_read(&mut cursor)
        .ok()?
        .with_input_fact(0, InferenceFact::dt_shape(f32::datum_type(), tvec!(1, 576)))
        .ok()?
        .with_input_fact(1, InferenceFact::dt_shape(f32::datum_type(), tvec!(2, 1, 128)))
        .ok()?
        .into_optimized()
        .ok()?
        .into_runnable()
        .ok()?;
    Some(model)
}

fn shared_plan() -> Option<&'static Arc<TypedRunnableModel>> {
    static PLAN: OnceLock<Option<Arc<TypedRunnableModel>>> = OnceLock::new();
    PLAN.get_or_init(|| {
        let override_path = custom_model_path();
        if override_path.is_file() {
            if let Ok(bytes) = fs::read(&override_path) {
                if let Some(plan) = load_model_from_bytes(&bytes) {
                    return Some(plan);
                }
            }
        }
        load_model_from_bytes(SILERO_VAD_ONNX)
    })
    .as_ref()
}

#[cfg(test)]
pub fn is_model_ready() -> bool {
    shared_plan().is_some()
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VadChunkSummary {
    pub peak_prob: f32,
    pub mean_prob: f32,
    pub voiced_frac: f32,
    pub trim_range: Option<(usize, usize)>,
}

fn zero_lstm_state() -> TValue {
    static ZEROS: [f32; VAD_STATE_LEN] = [0.0; VAD_STATE_LEN];
    Tensor::from_shape(&[2, 1, 128], &ZEROS)
        .expect("fixed silero state tensor shape")
        .into_tvalue()
}

pub struct SileroVadSession {
    plan_state: TypedSimpleState,
    lstm_state: TValue,
    context: [f32; VAD_CONTEXT_SAMPLES],
    input_buf: [f32; VAD_INPUT_SAMPLES],
}

impl SileroVadSession {
    pub fn new() -> Option<Self> {
        let plan = shared_plan()?;
        let plan_state = plan.spawn().ok()?;
        Some(Self {
            plan_state,
            lstm_state: zero_lstm_state(),
            context: [0.0; VAD_CONTEXT_SAMPLES],
            input_buf: [0.0; VAD_INPUT_SAMPLES],
        })
    }

    pub fn reset(&mut self) {
        self.context = [0.0; VAD_CONTEXT_SAMPLES];
        self.lstm_state = zero_lstm_state();
    }

    pub fn process_frame(&mut self, chunk_512: &[f32]) -> Option<f32> {
        if chunk_512.len() != VAD_FRAME_SAMPLES {
            return None;
        }
        self.input_buf[..VAD_CONTEXT_SAMPLES].copy_from_slice(&self.context);
        for (dst, &s) in self.input_buf[VAD_CONTEXT_SAMPLES..]
            .iter_mut()
            .zip(chunk_512.iter())
        {
            *dst = s.clamp(-1.0, 1.0);
        }
        self.context
            .copy_from_slice(&self.input_buf[VAD_FRAME_SAMPLES..VAD_INPUT_SAMPLES]);

        let in_t = Tensor::from_shape(&[1, VAD_INPUT_SAMPLES], &self.input_buf)
            .ok()?
            .into_tvalue();
        let prev_state = self.lstm_state.clone();
        let mut outputs = self.plan_state.run(tvec!(in_t, prev_state)).ok()?;
        if outputs.len() < 2 {
            return None;
        }
        let prob = outputs[0]
            .try_as_plain_ram()
            .ok()?
            .as_slice::<f32>()
            .ok()?
            .first()
            .copied()?;
        if !prob.is_finite() {
            return None;
        }
        self.lstm_state = outputs.remove(1);
        Some(prob.clamp(0.0, 1.0))
    }

    pub fn evaluate_chunk(&mut self, samples_16k: &[f32]) -> Option<VadChunkSummary> {
        self.reset();
        let (frames, _) = samples_16k.as_chunks::<VAD_FRAME_SAMPLES>();
        if frames.is_empty() {
            return None;
        }

        let mut peak = 0.0f32;
        let mut sum = 0.0f32;
        let mut voiced_cnt = 0usize;
        let mut first_voiced: Option<usize> = None;
        let mut last_voiced: Option<usize> = None;
        let mut count = 0usize;

        for (idx, frame) in frames.iter().enumerate() {
            let p = self.process_frame(frame)?;
            count += 1;
            sum += p;
            if p > peak {
                peak = p;
            }
            if p >= 0.45 {
                voiced_cnt += 1;
                if first_voiced.is_none() {
                    first_voiced = Some(idx);
                }
                last_voiced = Some(idx);
            }
        }
        if count == 0 {
            return None;
        }

        let trim_range = match (first_voiced, last_voiced) {
            (Some(first), Some(last)) => {
                let start_frame = first.saturating_sub(5);
                let end_frame = (last + 6).min(frames.len());
                Some((start_frame * VAD_FRAME_SAMPLES, end_frame * VAD_FRAME_SAMPLES))
            }
            _ => None,
        };

        Some(VadChunkSummary {
            peak_prob: peak,
            mean_prob: sum / count as f32,
            voiced_frac: voiced_cnt as f32 / count as f32,
            trim_range,
        })
    }
}

pub struct StreamResampler16k {
    phase: f64,
    last_sample: f32,
    has_last: bool,
}

impl StreamResampler16k {
    pub const fn new() -> Self {
        Self {
            phase: 0.0,
            last_sample: 0.0,
            has_last: false,
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.last_sample = 0.0;
        self.has_last = false;
    }

    pub fn push(&mut self, samples: &[f32], src_rate: u32, out: &mut Vec<f32>) {
        if samples.is_empty() {
            return;
        }
        let sr = src_rate.max(8_000);
        if sr == VAD_SAMPLE_RATE {
            for &s in samples {
                out.push(s.clamp(-1.0, 1.0));
            }
            self.last_sample = samples[samples.len() - 1];
            self.phase = 0.0;
            self.has_last = true;
            return;
        }
        if !self.has_last {
            self.last_sample = samples[0];
            self.phase = 0.0;
            self.has_last = true;
        }
        let n = samples.len();
        let step = sr as f64 / VAD_SAMPLE_RATE as f64;
        while self.phase < n as f64 {
            let val = if self.phase < 0.0 {
                let frac = (self.phase + 1.0) as f32;
                self.last_sample + (samples[0] - self.last_sample) * frac
            } else {
                let idx = self.phase.floor() as usize;
                if idx + 1 >= n {
                    break;
                }
                let frac = (self.phase - idx as f64) as f32;
                samples[idx] + (samples[idx + 1] - samples[idx]) * frac
            };
            out.push(val.clamp(-1.0, 1.0));
            self.phase += step;
        }
        self.phase -= n as f64;
        self.last_sample = samples[n - 1];
    }
}

pub struct LiveVadMonitor {
    enabled: Arc<AtomicBool>,
    available: Arc<AtomicBool>,
    reset_flag: Arc<AtomicBool>,
    speech_prob_bits: Arc<AtomicU32>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    resampler: StreamResampler16k,
    scratch: Vec<f32>,
}

impl LiveVadMonitor {
    pub fn start() -> Self {
        let enabled = Arc::new(AtomicBool::new(false));
        let available = Arc::new(AtomicBool::new(false));
        let reset_flag = Arc::new(AtomicBool::new(false));
        let speech_prob_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let queue = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_QUEUE_SAMPLES)));

        let bg_en = Arc::clone(&enabled);
        let bg_av = Arc::clone(&available);
        let bg_rst = Arc::clone(&reset_flag);
        let bg_prob = Arc::clone(&speech_prob_bits);
        let bg_q = Arc::clone(&queue);
        let _ = thread::Builder::new()
            .name("pulsescope-silero-vad".to_string())
            .spawn(move || vad_worker_loop(bg_en, bg_av, bg_rst, bg_prob, bg_q));

        Self {
            enabled,
            available,
            reset_flag,
            speech_prob_bits,
            queue,
            resampler: StreamResampler16k::new(),
            scratch: Vec::with_capacity(4_096),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let prev = self.enabled.swap(enabled, Ordering::Relaxed);
        if prev && !enabled {
            self.speech_prob_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
            self.reset_flag.store(true, Ordering::Relaxed);
            if let Ok(mut q) = self.queue.lock() {
                q.clear();
            }
        }
    }

    pub fn reset(&mut self) {
        self.resampler.reset();
        self.scratch.clear();
        self.reset_flag.store(true, Ordering::Relaxed);
        self.speech_prob_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
        }
    }

    pub fn push_samples(&mut self, samples: &[f32], src_rate: u32) {
        if samples.is_empty() || !self.enabled.load(Ordering::Relaxed) {
            return;
        }
        self.scratch.clear();
        self.resampler.push(samples, src_rate, &mut self.scratch);
        if self.scratch.is_empty() {
            return;
        }
        if let Ok(mut q) = self.queue.lock() {
            for &s in &self.scratch {
                if q.len() >= MAX_QUEUE_SAMPLES {
                    let _ = q.pop_front();
                }
                q.push_back(s);
            }
        }
    }

    pub fn speech_prob(&self) -> Option<f32> {
        if !self.enabled.load(Ordering::Relaxed) || !self.available.load(Ordering::Relaxed) {
            return None;
        }
        Some(f32::from_bits(self.speech_prob_bits.load(Ordering::Relaxed)))
    }
}

fn vad_worker_loop(
    enabled: Arc<AtomicBool>,
    available: Arc<AtomicBool>,
    reset_flag: Arc<AtomicBool>,
    speech_prob_bits: Arc<AtomicU32>,
    queue: Arc<Mutex<VecDeque<f32>>>,
) {
    let mut session: Option<SileroVadSession> = None;
    let mut init_attempted = false;
    let mut smooth_prob = 0.0f32;
    let mut silence_frames = 0usize;
    let mut frame = [0.0f32; VAD_FRAME_SAMPLES];

    loop {
        if !enabled.load(Ordering::Relaxed) {
            if session.is_some() {
                session = None;
                init_attempted = false;
                available.store(false, Ordering::Relaxed);
            }
            thread::sleep(Duration::from_millis(1000));
            continue;
        }

        if !init_attempted {
            init_attempted = true;
            session = SileroVadSession::new();
            available.store(session.is_some(), Ordering::Relaxed);
        }

        let Some(sess) = session.as_mut() else {
            thread::sleep(Duration::from_millis(500));
            continue;
        };

        if reset_flag.swap(false, Ordering::Relaxed) {
            sess.reset();
            smooth_prob = 0.0;
            silence_frames = 0;
        }

        let got_frame = queue.lock().ok().is_some_and(|mut q| {
            if q.len() < VAD_FRAME_SAMPLES {
                return false;
            }
            for dst in &mut frame {
                *dst = q.pop_front().unwrap_or(0.0);
            }
            true
        });

        if !got_frame {
            thread::sleep(Duration::from_millis(20));
            continue;
        }

        let energy: f32 = frame.iter().map(|s| s * s).sum();
        let rms = (energy / VAD_FRAME_SAMPLES as f32).sqrt();
        if rms < 0.004 {
            silence_frames += 1;
            smooth_prob *= 0.80;
            speech_prob_bits.store(smooth_prob.to_bits(), Ordering::Relaxed);
            if silence_frames >= 78 {
                sess.reset();
                silence_frames = 0;
            }
            continue;
        }
        silence_frames = 0;

        if let Some(raw_prob) = sess.process_frame(&frame) {
            let alpha = if raw_prob > smooth_prob { 0.45 } else { 0.18 };
            smooth_prob += (raw_prob - smooth_prob) * alpha;
            speech_prob_bits.store(smooth_prob.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn silero_vad_loads_and_scores_silence_bass_and_modulated_voice() {
        assert!(is_model_ready(), "embedded silero_vad_16k.onnx failed to load in tract-onnx");
        let mut sess = SileroVadSession::new().expect("SileroVadSession::new");

        let silence = vec![0.0f32; 32_000];
        let s_sil = sess.evaluate_chunk(&silence).expect("eval silence");
        assert!(
            s_sil.peak_prob < 0.20,
            "expected silence peak_prob < 0.20, got {}",
            s_sil.peak_prob
        );

        let bass: Vec<f32> = (0..32_000)
            .map(|i| 0.35 * (TAU * 70.0 * i as f32 / 16_000.0).sin())
            .collect();
        let s_bass = sess.evaluate_chunk(&bass).expect("eval bass");
        assert!(
            s_bass.peak_prob < 0.35,
            "expected 70 Hz bass peak_prob < 0.35, got {}",
            s_bass.peak_prob
        );

        let voice_like: Vec<f32> = (0..32_000)
            .map(|i| {
                let t = i as f32 / 16_000.0;
                let env = if (t * 2.4) % 1.0 < 0.58 { 1.0 } else { 0.02 };
                env * 0.25
                    * ((TAU * 180.0 * t).sin()
                        + 0.7 * (TAU * 540.0 * t).sin()
                        + 0.5 * (TAU * 1_260.0 * t).sin())
            })
            .collect();
        let s_voice = sess.evaluate_chunk(&voice_like).expect("eval voice");
        assert!(s_voice.peak_prob.is_finite() && (0.0..=1.0).contains(&s_voice.peak_prob));
        assert!(s_voice.mean_prob.is_finite() && (0.0..=1.0).contains(&s_voice.mean_prob));

        let mut rs = StreamResampler16k::new();
        let mut out = Vec::new();
        for chunk in (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect::<Vec<_>>().chunks(4_800) {
            rs.push(chunk, 48_000, &mut out);
        }
        assert!(
            (15_990..=16_005).contains(&out.len()),
            "expected ~16000 resampled samples, got {}",
            out.len()
        );
    }
}
