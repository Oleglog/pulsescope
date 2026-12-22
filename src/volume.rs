use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

enum VolCmd {
    Set(f32),
    ToggleMute,
}

pub struct VolumeController {
    level_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    tx: mpsc::Sender<VolCmd>,
}

pub fn clamp_volume(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

pub fn step_volume(cur: f32, delta: f32) -> f32 {
    // Round to whole percents so wheel steps stay crisp (0..=100%)
    ((clamp_volume(cur) + delta) * 100.0).round().clamp(0.0, 100.0) / 100.0
}

impl VolumeController {
    pub fn start() -> Self {
        let level_bits = Arc::new(AtomicU32::new(0.5f32.to_bits()));
        let muted = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let lb = Arc::clone(&level_bits);
        let mt = Arc::clone(&muted);
        let _ = thread::Builder::new()
            .name("pulsescope-volume".to_string())
            .spawn(move || worker_loop(lb, mt, rx));

        Self {
            level_bits,
            muted,
            tx,
        }
    }

    pub fn snapshot(&self) -> (f32, bool) {
        let lvl = clamp_volume(f32::from_bits(self.level_bits.load(Ordering::Acquire)));
        let m = self.muted.load(Ordering::Acquire);
        (lvl, m)
    }

    pub fn set_level(&self, level: f32) -> (f32, bool) {
        let clamped = clamp_volume(level);
        let new_mute = clamped <= 0.001;
        self.level_bits.store(clamped.to_bits(), Ordering::Release);
        self.muted.store(new_mute, Ordering::Release);
        let _ = self.tx.send(VolCmd::Set(clamped));
        (clamped, new_mute)
    }

    pub fn adjust(&self, delta: f32) -> (f32, bool) {
        let (cur, is_muted) = self.snapshot();
        let next = step_volume(cur, delta);
        let new_mute = if delta > 0.0 {
            false
        } else if next <= 0.001 {
            true
        } else {
            is_muted
        };
        self.level_bits.store(next.to_bits(), Ordering::Release);
        self.muted.store(new_mute, Ordering::Release);
        let _ = self.tx.send(VolCmd::Set(next));
        (next, new_mute)
    }

    pub fn toggle_mute(&self) -> (f32, bool) {
        let cur = clamp_volume(f32::from_bits(self.level_bits.load(Ordering::Acquire)));
        let next_m = !self.muted.load(Ordering::Acquire);
        self.muted.store(next_m, Ordering::Release);
        let _ = self.tx.send(VolCmd::ToggleMute);
        (cur, next_m)
    }
}

fn open_endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        device.Activate(CLSCTX_ALL, None).ok()
    }
}

fn sync_from_endpoint(ep: &IAudioEndpointVolume, level_bits: &AtomicU32, muted: &AtomicBool) -> bool {
    unsafe {
        let Ok(lvl) = ep.GetMasterVolumeLevelScalar() else {
            return false;
        };
        let Ok(m) = ep.GetMute() else {
            return false;
        };
        level_bits.store(clamp_volume(lvl).to_bits(), Ordering::Release);
        muted.store(m.as_bool(), Ordering::Release);
        true
    }
}

fn worker_loop(
    level_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    rx: mpsc::Receiver<VolCmd>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut endpoint = open_endpoint();
    if let Some(ref ep) = endpoint {
        sync_from_endpoint(ep, &level_bits, &muted);
    }

    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(cmd) => {
                // Coalesce burst wheel/drag commands so COM stays instant
                let mut latest_cmd = cmd;
                while let Ok(next) = rx.try_recv() {
                    latest_cmd = next;
                }
                if endpoint.is_none() {
                    endpoint = open_endpoint();
                }
                if let Some(ref ep) = endpoint {
                    let ok = unsafe {
                        match latest_cmd {
                            VolCmd::Set(lvl) => {
                                let c = clamp_volume(lvl);
                                let r1 = ep.SetMasterVolumeLevelScalar(c, std::ptr::null()).is_ok();
                                let r2 = ep.SetMute(c <= 0.001, std::ptr::null()).is_ok();
                                r1 && r2
                            }
                            VolCmd::ToggleMute => {
                                let cur_m = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                                ep.SetMute(!cur_m, std::ptr::null()).is_ok()
                            }
                        }
                    };
                    if !ok {
                        endpoint = open_endpoint();
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(ref ep) = endpoint {
                    if !sync_from_endpoint(ep, &level_bits, &muted) {
                        endpoint = open_endpoint();
                    }
                } else {
                    endpoint = open_endpoint();
                    if let Some(ref ep) = endpoint {
                        sync_from_endpoint(ep, &level_bits, &muted);
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_clamp_and_step_math() {
        assert!((clamp_volume(1.4) - 1.0).abs() < 1e-6);
        assert!((clamp_volume(-0.2) - 0.0).abs() < 1e-6);
        assert!((clamp_volume(f32::NAN) - 0.0).abs() < 1e-6);
        assert!((step_volume(0.50, 0.04) - 0.54).abs() < 1e-6);
        assert!((step_volume(0.98, 0.04) - 1.0).abs() < 1e-6);
        assert!((step_volume(0.02, -0.04) - 0.0).abs() < 1e-6);
    }
}
