use crate::dsp::FFT_SIZE;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, Stream, StreamConfig};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct RingState {
    samples: VecDeque<f32>,
    stt_samples: VecDeque<f32>,
    mir_samples: VecDeque<f32>,
    sample_rate: u32,
    last_packet: Option<Instant>,
    status_label: String,
}

pub struct AudioCapture {
    state: Arc<Mutex<RingState>>,
    stt_enabled: Arc<AtomicBool>,
    mir_enabled: Arc<AtomicBool>,
    _stream: Option<Stream>,
}

impl AudioCapture {
    pub fn start_loopback() -> Self {
        let stt_enabled = Arc::new(AtomicBool::new(false));
        let mir_enabled = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(RingState {
            samples: VecDeque::with_capacity(FFT_SIZE * 2),
            stt_samples: VecDeque::with_capacity(48_000 * 6),
            mir_samples: VecDeque::with_capacity(24_000),
            sample_rate: 48_000,
            last_packet: None,
            status_label: "Ожидание аудио...".to_string(),
        }));

        let stream = match build_loopback_stream(
            Arc::clone(&state),
            Arc::clone(&stt_enabled),
            Arc::clone(&mir_enabled),
        ) {
            Ok((s, label)) => {
                if let Ok(mut guard) = state.lock() {
                    guard.status_label = label;
                }
                Some(s)
            }
            Err(err) => {
                if let Ok(mut guard) = state.lock() {
                    guard.status_label = format!("Демо ({err})");
                }
                None
            }
        };

        Self {
            state,
            stt_enabled,
            mir_enabled,
            _stream: stream,
        }
    }

    pub fn set_stt_enabled(&self, enabled: bool) {
        let prev = self.stt_enabled.swap(enabled, Ordering::Relaxed);
        if prev && !enabled {
            if let Ok(mut guard) = self.state.lock() {
                guard.stt_samples.clear();
            }
        }
    }

    pub fn set_mir_enabled(&self, enabled: bool) {
        let prev = self.mir_enabled.swap(enabled, Ordering::Relaxed);
        if prev && !enabled {
            if let Ok(mut guard) = self.state.lock() {
                guard.mir_samples.clear();
            }
        }
    }

    pub fn drain_mir_audio(&self) -> (Vec<f32>, u32) {
        let Ok(mut guard) = self.state.lock() else {
            return (Vec::new(), 48_000);
        };
        if guard.mir_samples.is_empty() {
            return (Vec::new(), guard.sample_rate);
        }
        let samples: Vec<f32> = guard.mir_samples.drain(..).collect();
        (samples, guard.sample_rate)
    }

    pub fn drain_stt_audio(&self) -> (Vec<f32>, u32) {
        let Ok(mut guard) = self.state.lock() else {
            return (Vec::new(), 48_000);
        };
        if guard.stt_samples.is_empty() {
            return (Vec::new(), guard.sample_rate);
        }
        let samples: Vec<f32> = guard.stt_samples.drain(..).collect();
        (samples, guard.sample_rate)
    }

    pub fn snapshot(&self, out: &mut [f32; FFT_SIZE]) -> (u32, bool, String) {
        let Ok(guard) = self.state.lock() else {
            return (48_000, false, "Ошибка буфера".to_string());
        };

        let active = guard
            .last_packet
            .map(|t| t.elapsed() < Duration::from_millis(250))
            .unwrap_or(false);

        if guard.samples.len() >= FFT_SIZE {
            let start = guard.samples.len() - FFT_SIZE;
            for (dst, src) in out.iter_mut().zip(guard.samples.iter().skip(start)) {
                *dst = *src;
            }
        } else {
            out.fill(0.0);
        }

        (guard.sample_rate, active, guard.status_label.clone())
    }
}

fn push_interleaved<T: Sample>(
    state: &Arc<Mutex<RingState>>,
    stt_enabled: &AtomicBool,
    mir_enabled: &AtomicBool,
    data: &[T],
    channels: usize,
    sample_rate: u32,
) where
    f32: cpal::FromSample<T>,
{
    if data.is_empty() || channels == 0 {
        return;
    }
    let Ok(mut guard) = state.lock() else {
        return;
    };
    guard.sample_rate = sample_rate;
    guard.last_packet = Some(Instant::now());
    let record_stt = stt_enabled.load(Ordering::Relaxed);
    let record_mir = mir_enabled.load(Ordering::Relaxed);
    let max_stt = (sample_rate as usize).saturating_mul(6).max(48_000);
    let max_mir = (sample_rate as usize / 2).max(16_384);

    for frame in data.chunks(channels) {
        let mut mono = 0.0f32;
        for &s in frame {
            mono += f32::from_sample(s);
        }
        mono /= frame.len() as f32;
        if guard.samples.len() >= FFT_SIZE * 2 {
            let _ = guard.samples.pop_front();
        }
        guard.samples.push_back(mono);

        if record_stt {
            if guard.stt_samples.len() >= max_stt {
                let _ = guard.stt_samples.pop_front();
            }
            guard.stt_samples.push_back(mono);
        }

        if record_mir {
            if guard.mir_samples.len() >= max_mir {
                let _ = guard.mir_samples.pop_front();
            }
            guard.mir_samples.push_back(mono);
        }
    }
}

fn build_loopback_stream(
    state: Arc<Mutex<RingState>>,
    stt_enabled: Arc<AtomicBool>,
    mir_enabled: Arc<AtomicBool>,
) -> Result<(Stream, String), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "нет устройства вывода".to_string())?;

    let device_name = device.name().unwrap_or_else(|_| "Динамики".to_string());
    let supported = device
        .default_output_config()
        .map_err(|e| e.to_string())?;
    let sample_format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let channels = config.channels as usize;
    let sample_rate = config.sample_rate.0;

    let err_fn = |_err| {
        // Errors can happen transiently on device switch; avoid panicking the audio thread.
    };

    let stream = match sample_format {
        SampleFormat::F32 => {
            let st = Arc::clone(&state);
            let fl = Arc::clone(&stt_enabled);
            let mf = Arc::clone(&mir_enabled);
            device.build_input_stream(
                &config,
                move |data: &[f32], _| push_interleaved(&st, &fl, &mf, data, channels, sample_rate),
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let st = Arc::clone(&state);
            let fl = Arc::clone(&stt_enabled);
            let mf = Arc::clone(&mir_enabled);
            device.build_input_stream(
                &config,
                move |data: &[i16], _| push_interleaved(&st, &fl, &mf, data, channels, sample_rate),
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let st = Arc::clone(&state);
            let fl = Arc::clone(&stt_enabled);
            let mf = Arc::clone(&mir_enabled);
            device.build_input_stream(
                &config,
                move |data: &[u16], _| push_interleaved(&st, &fl, &mf, data, channels, sample_rate),
                err_fn,
                None,
            )
        }
        other => return Err(format!("формат {other:?}")),
    }
    .map_err(|e| e.to_string())?;

    stream.play().map_err(|e| e.to_string())?;
    Ok((stream, device_name))
}
