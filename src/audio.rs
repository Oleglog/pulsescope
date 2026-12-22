use crate::dsp::FFT_SIZE;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Sample, SampleFormat, Stream, StreamConfig};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const PROC_LOOPBACK_SR: u32 = 48_000;

struct RingState {
    samples: VecDeque<f32>,
    stereo_samples: VecDeque<(f32, f32)>,
    stt_samples: VecDeque<f32>,
    mir_samples: VecDeque<f32>,
    proc_mir_samples: VecDeque<f32>,
    proc_mir_last_packet: Option<Instant>,
    mid_energy_ema: f32,
    side_energy_ema: f32,
    proc_mid_energy_ema: f32,
    proc_side_energy_ema: f32,
    sample_rate: u32,
    last_packet: Option<Instant>,
    status_label: String,
}

pub struct AudioCapture {
    state: Arc<Mutex<RingState>>,
    stt_enabled: Arc<AtomicBool>,
    mir_enabled: Arc<AtomicBool>,
    mir_target_pid: Arc<AtomicU32>,
    _stream: Option<Stream>,
}

impl AudioCapture {
    pub fn start_loopback() -> Self {
        let stt_enabled = Arc::new(AtomicBool::new(false));
        let mir_enabled = Arc::new(AtomicBool::new(false));
        let mir_target_pid = Arc::new(AtomicU32::new(0));
        let state = Arc::new(Mutex::new(RingState {
            samples: VecDeque::with_capacity(FFT_SIZE * 2),
            stereo_samples: VecDeque::with_capacity(FFT_SIZE * 2),
            stt_samples: VecDeque::with_capacity(48_000 * 6),
            mir_samples: VecDeque::with_capacity(24_000),
            proc_mir_samples: VecDeque::with_capacity(24_000),
            proc_mir_last_packet: None,
            mid_energy_ema: 0.0,
            side_energy_ema: 0.0,
            proc_mid_energy_ema: 0.0,
            proc_side_energy_ema: 0.0,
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

        let proc_state = Arc::clone(&state);
        let proc_mir_enabled = Arc::clone(&mir_enabled);
        let proc_pid = Arc::clone(&mir_target_pid);
        let _ = thread::Builder::new()
            .name("pulsescope-proc-loopback".to_string())
            .spawn(move || process_loopback_thread(proc_state, proc_mir_enabled, proc_pid));

        Self {
            state,
            stt_enabled,
            mir_enabled,
            mir_target_pid,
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
            self.mir_target_pid.store(0, Ordering::Relaxed);
            if let Ok(mut guard) = self.state.lock() {
                guard.mir_samples.clear();
                guard.proc_mir_samples.clear();
                guard.proc_mir_last_packet = None;
            }
        }
    }

    pub fn set_mir_target_pid(&self, pid: Option<u32>) {
        let next = pid.unwrap_or(0);
        let prev = self.mir_target_pid.swap(next, Ordering::Relaxed);
        if prev != next {
            if let Ok(mut guard) = self.state.lock() {
                guard.proc_mir_samples.clear();
                guard.proc_mir_last_packet = None;
            }
        }
    }

    pub fn drain_mir_audio(&self) -> (Vec<f32>, u32, bool) {
        let Ok(mut guard) = self.state.lock() else {
            return (Vec::new(), 48_000, false);
        };
        let proc_fresh = guard
            .proc_mir_last_packet
            .is_some_and(|t| t.elapsed() < Duration::from_millis(400));
        if proc_fresh {
            guard.mir_samples.clear();
            let samples: Vec<f32> = guard.proc_mir_samples.drain(..).collect();
            return (samples, PROC_LOOPBACK_SR, true);
        }
        if guard.mir_samples.is_empty() {
            return (Vec::new(), guard.sample_rate, false);
        }
        let samples: Vec<f32> = guard.mir_samples.drain(..).collect();
        (samples, guard.sample_rate, false)
    }

    pub fn mir_side_ratio(&self) -> f32 {
        let Ok(guard) = self.state.lock() else {
            return 0.0;
        };
        let proc_fresh = guard
            .proc_mir_last_packet
            .is_some_and(|t| t.elapsed() < Duration::from_millis(400));
        let (mid_e, side_e) = if proc_fresh {
            (guard.proc_mid_energy_ema, guard.proc_side_energy_ema)
        } else {
            (guard.mid_energy_ema, guard.side_energy_ema)
        };
        let total = mid_e + side_e;
        if total <= 1e-8 {
            0.0
        } else {
            (side_e / total).clamp(0.0, 1.0)
        }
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

    pub fn snapshot_stereo(
        &self,
        mono_out: &mut [f32; FFT_SIZE],
        stereo_out: &mut [(f32, f32); FFT_SIZE],
    ) -> (u32, bool, String) {
        let Ok(guard) = self.state.lock() else {
            return (48_000, false, "Ошибка буфера".to_string());
        };

        let active = guard
            .last_packet
            .map(|t| t.elapsed() < Duration::from_millis(250))
            .unwrap_or(false);

        if guard.samples.len() >= FFT_SIZE {
            let start = guard.samples.len() - FFT_SIZE;
            for (dst, src) in mono_out.iter_mut().zip(guard.samples.iter().skip(start)) {
                *dst = *src;
            }
        } else {
            mono_out.fill(0.0);
        }

        if guard.stereo_samples.len() >= FFT_SIZE {
            let start = guard.stereo_samples.len() - FFT_SIZE;
            for (dst, src) in stereo_out
                .iter_mut()
                .zip(guard.stereo_samples.iter().skip(start))
            {
                *dst = *src;
            }
        } else {
            stereo_out.fill((0.0, 0.0));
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

    let mut mid_acc = 0.0f32;
    let mut side_acc = 0.0f32;
    let mut frame_count = 0usize;

    for frame in data.chunks(channels) {
        let mut mono = 0.0f32;
        for &s in frame {
            mono += f32::from_sample(s);
        }
        mono /= frame.len() as f32;
        let (left, right) = if frame.len() >= 2 {
            (
                f32::from_sample(frame[0]).clamp(-1.0, 1.0),
                f32::from_sample(frame[1]).clamp(-1.0, 1.0),
            )
        } else {
            let m = mono.clamp(-1.0, 1.0);
            (m, m)
        };
        let mid = 0.5 * (left + right);
        let side = 0.5 * (left - right);
        mid_acc += mid * mid;
        side_acc += side * side;
        frame_count += 1;

        if guard.samples.len() >= FFT_SIZE * 2 {
            let _ = guard.samples.pop_front();
        }
        guard.samples.push_back(mono);

        if guard.stereo_samples.len() >= FFT_SIZE * 2 {
            let _ = guard.stereo_samples.pop_front();
        }
        guard.stereo_samples.push_back((left, right));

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
    if frame_count > 0 {
        let mid_rms2 = mid_acc / frame_count as f32;
        let side_rms2 = side_acc / frame_count as f32;
        let alpha = 0.18f32;
        guard.mid_energy_ema += (mid_rms2 - guard.mid_energy_ema) * alpha;
        guard.side_energy_ema += (side_rms2 - guard.side_energy_ema) * alpha;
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

fn process_loopback_thread(
    state: Arc<Mutex<RingState>>,
    mir_enabled: Arc<AtomicBool>,
    target_pid: Arc<AtomicU32>,
) {
    let _ = wasapi::initialize_mta();
    let mut byte_queue: VecDeque<u8> = VecDeque::with_capacity(32_768);

    loop {
        if !mir_enabled.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(180));
            continue;
        }
        let pid = target_pid.load(Ordering::Relaxed);
        if pid == 0 {
            thread::sleep(Duration::from_millis(180));
            continue;
        }

        byte_queue.clear();
        let res = run_process_loopback_session(pid, &state, &mir_enabled, &target_pid, &mut byte_queue);
        if res.is_err() {
            if let Ok(mut guard) = state.lock() {
                guard.proc_mir_last_packet = None;
            }
            for _ in 0..10 {
                if !mir_enabled.load(Ordering::Relaxed)
                    || target_pid.load(Ordering::Relaxed) != pid
                {
                    break;
                }
                thread::sleep(Duration::from_millis(150));
            }
        }
    }
}

fn run_process_loopback_session(
    pid: u32,
    state: &Arc<Mutex<RingState>>,
    mir_enabled: &AtomicBool,
    target_pid: &AtomicU32,
    byte_queue: &mut VecDeque<u8>,
) -> Result<(), ()> {
    let desired_format = wasapi::WaveFormat::new(
        32,
        32,
        wasapi::SampleType::Float,
        PROC_LOOPBACK_SR as usize,
        2,
        None,
    );
    let mut client =
        wasapi::AudioClient::new_application_loopback_client(pid, true).map_err(|_| ())?;
    let mode = wasapi::StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 0,
    };
    client
        .initialize_client(&desired_format, wasapi::Direction::Capture, mode, None)
        .map_err(|_| ())?;
    let h_event = client.set_get_eventhandle().map_err(|_| ())?;
    let cap = client.get_audiocaptureclient().map_err(|_| ())?;
    client.start_stream().map_err(|_| ())?;

    while mir_enabled.load(Ordering::Relaxed) && target_pid.load(Ordering::Relaxed) == pid {
        let new_frames = cap.get_next_packet_size().ok().flatten().unwrap_or(0);
        if new_frames > 0 {
            let needed = new_frames as usize * 8;
            let free = byte_queue.capacity().saturating_sub(byte_queue.len());
            if needed > free {
                byte_queue.reserve(needed - free);
            }
            if cap.read_from_device_to_deque(byte_queue).is_err() {
                break;
            }
            let contig = byte_queue.make_contiguous();
            let (frames, _) = contig.as_chunks::<8>();
            if !frames.is_empty() {
                let consumed = frames.len() * 8;
                if let Ok(mut guard) = state.lock() {
                    let max_proc = (PROC_LOOPBACK_SR as usize / 2).max(16_384);
                    let mut mid_acc = 0.0f32;
                    let mut side_acc = 0.0f32;
                    for f in frames {
                        let l = f32::from_le_bytes([f[0], f[1], f[2], f[3]]).clamp(-1.0, 1.0);
                        let r = f32::from_le_bytes([f[4], f[5], f[6], f[7]]).clamp(-1.0, 1.0);
                        let mono = (l + r) * 0.5;
                        let side = (l - r) * 0.5;
                        mid_acc += mono * mono;
                        side_acc += side * side;
                        if guard.proc_mir_samples.len() >= max_proc {
                            let _ = guard.proc_mir_samples.pop_front();
                        }
                        guard.proc_mir_samples.push_back(mono);
                    }
                    let inv = 1.0 / frames.len() as f32;
                    guard.proc_mid_energy_ema += (mid_acc * inv - guard.proc_mid_energy_ema) * 0.18;
                    guard.proc_side_energy_ema += (side_acc * inv - guard.proc_side_energy_ema) * 0.18;
                    guard.proc_mir_last_packet = Some(Instant::now());
                }
                byte_queue.drain(..consumed);
            }
        }
        let _ = h_event.wait_for_event(120);
    }

    let _ = client.stop_stream();
    Ok(())
}
