use crate::media::process_friendly_app;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};

enum VolCmd {
    Set(f32),
    ToggleMute,
    SetTarget { pid: Option<u32>, app_name: String },
}

pub struct VolumeController {
    level_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    is_per_app: Arc<AtomicBool>,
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
        let is_per_app = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();

        let lb = Arc::clone(&level_bits);
        let mt = Arc::clone(&muted);
        let pa = Arc::clone(&is_per_app);
        let _ = thread::Builder::new()
            .name("pulsescope-volume".to_string())
            .spawn(move || worker_loop(lb, mt, pa, rx));

        Self {
            level_bits,
            muted,
            is_per_app,
            tx,
        }
    }

    pub fn set_target(&self, pid: Option<u32>, app_name: &str) {
        let _ = self.tx.send(VolCmd::SetTarget {
            pid,
            app_name: app_name.trim().to_string(),
        });
    }

    pub fn snapshot(&self) -> (f32, bool) {
        let lvl = clamp_volume(f32::from_bits(self.level_bits.load(Ordering::Acquire)));
        let m = self.muted.load(Ordering::Acquire);
        (lvl, m)
    }

    pub fn is_per_app(&self) -> bool {
        self.is_per_app.load(Ordering::Acquire)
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

struct AudioHandles {
    endpoint: IAudioEndpointVolume,
    sessions: Option<IAudioSessionManager2>,
}

fn open_audio() -> Option<AudioHandles> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device: IMMDevice = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .ok()?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        let sessions: Option<IAudioSessionManager2> = device.Activate(CLSCTX_ALL, None).ok();
        Some(AudioHandles { endpoint, sessions })
    }
}

/// Finds audio sessions matching the currently playing source.
/// Matches by exact PID first, and also by process exe friendly name so multi-process
/// Chromium/Electron apps (Chrome, Thorium, Edge, Spotify, Yandex Music, Liner) always match.
fn collect_target_sessions(
    mgr: &IAudioSessionManager2,
    target_pid: Option<u32>,
    target_app: &str,
    name_cache: &mut HashMap<u32, String>,
) -> Option<Vec<ISimpleAudioVolume>> {
    if target_pid.is_none() && target_app.is_empty() {
        return Some(Vec::new());
    }
    unsafe {
        let enumerator = mgr.GetSessionEnumerator().ok()?;
        let count = enumerator.GetCount().ok()?;
        let mut active_exact = Vec::new();
        let mut active_name = Vec::new();
        let mut idle_exact = Vec::new();
        let mut idle_name = Vec::new();

        for i in 0..count {
            let Ok(ctrl) = enumerator.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = ctrl2.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let exact = target_pid.is_some_and(|tp| tp != 0 && pid == tp);
            let name_match = if exact {
                true
            } else if !target_app.is_empty() {
                let cached = name_cache.entry(pid).or_insert_with(|| {
                    process_friendly_app(pid).unwrap_or_default()
                });
                !cached.is_empty() && cached.eq_ignore_ascii_case(target_app)
            } else {
                false
            };
            if !exact && !name_match {
                continue;
            }
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let is_active = ctrl
                .GetState()
                .map(|st| st == AudioSessionStateActive)
                .unwrap_or(false);
            match (is_active, exact) {
                (true, true) => active_exact.push(vol),
                (true, false) => active_name.push(vol),
                (false, true) => idle_exact.push(vol),
                (false, false) => idle_name.push(vol),
            }
        }

        // Prefer actively playing sessions; include name-matches for multi-process browsers/players
        if !active_exact.is_empty() || !active_name.is_empty() {
            active_exact.extend(active_name);
            return Some(active_exact);
        }
        if !idle_exact.is_empty() || !idle_name.is_empty() {
            idle_exact.extend(idle_name);
            return Some(idle_exact);
        }
        Some(Vec::new())
    }
}

fn sync_current(
    handles: &AudioHandles,
    target_pid: Option<u32>,
    target_app: &str,
    name_cache: &mut HashMap<u32, String>,
    level_bits: &AtomicU32,
    muted: &AtomicBool,
    is_per_app: &AtomicBool,
) -> bool {
    if let Some(ref mgr) = handles.sessions {
        if let Some(list) = collect_target_sessions(mgr, target_pid, target_app, name_cache) {
            if let Some(first) = list.first() {
                unsafe {
                    if let (Ok(lvl), Ok(m)) = (first.GetMasterVolume(), first.GetMute()) {
                        level_bits.store(clamp_volume(lvl).to_bits(), Ordering::Release);
                        muted.store(m.as_bool(), Ordering::Release);
                        is_per_app.store(true, Ordering::Release);
                        return true;
                    }
                }
            }
        }
    }
    unsafe {
        let Ok(lvl) = handles.endpoint.GetMasterVolumeLevelScalar() else {
            return false;
        };
        let Ok(m) = handles.endpoint.GetMute() else {
            return false;
        };
        level_bits.store(clamp_volume(lvl).to_bits(), Ordering::Release);
        muted.store(m.as_bool(), Ordering::Release);
        is_per_app.store(false, Ordering::Release);
        true
    }
}

fn apply_volume_cmd(
    handles: &AudioHandles,
    target_pid: Option<u32>,
    target_app: &str,
    name_cache: &mut HashMap<u32, String>,
    cmd_set: Option<f32>,
    is_per_app: &AtomicBool,
    muted_out: &AtomicBool,
) -> bool {
    if let Some(ref mgr) = handles.sessions {
        if let Some(list) = collect_target_sessions(mgr, target_pid, target_app, name_cache) {
            if !list.is_empty() {
                is_per_app.store(true, Ordering::Release);
                let mut any_ok = false;
                unsafe {
                    match cmd_set {
                        Some(lvl) => {
                            let c = clamp_volume(lvl);
                            for s in &list {
                                let r1 = s.SetMasterVolume(c, std::ptr::null()).is_ok();
                                let r2 = s.SetMute(c <= 0.001, std::ptr::null()).is_ok();
                                any_ok |= r1 && r2;
                            }
                            muted_out.store(c <= 0.001, Ordering::Release);
                        }
                        None => {
                            let cur_m = list[0].GetMute().map(|b| b.as_bool()).unwrap_or(false);
                            let nm = !cur_m;
                            for s in &list {
                                any_ok |= s.SetMute(nm, std::ptr::null()).is_ok();
                            }
                            if any_ok {
                                muted_out.store(nm, Ordering::Release);
                            }
                        }
                    }
                }
                return any_ok;
            }
        }
    }
    // Fallback to Windows master volume when no source audio session matches
    is_per_app.store(false, Ordering::Release);
    unsafe {
        match cmd_set {
            Some(lvl) => {
                let c = clamp_volume(lvl);
                let r1 = handles
                    .endpoint
                    .SetMasterVolumeLevelScalar(c, std::ptr::null())
                    .is_ok();
                let r2 = handles.endpoint.SetMute(c <= 0.001, std::ptr::null()).is_ok();
                muted_out.store(c <= 0.001, Ordering::Release);
                r1 && r2
            }
            None => {
                let cur_m = handles
                    .endpoint
                    .GetMute()
                    .map(|b| b.as_bool())
                    .unwrap_or(false);
                let nm = !cur_m;
                let ok = handles.endpoint.SetMute(nm, std::ptr::null()).is_ok();
                if ok {
                    muted_out.store(nm, Ordering::Release);
                }
                ok
            }
        }
    }
}

fn worker_loop(
    level_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    is_per_app: Arc<AtomicBool>,
    rx: mpsc::Receiver<VolCmd>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut handles = open_audio();
    let mut target_pid: Option<u32> = None;
    let mut target_app = String::new();
    let mut name_cache: HashMap<u32, String> = HashMap::new();
    let mut last_cache_clear = Instant::now();
    let mut last_cmd_at: Option<Instant> = None;

    if let Some(ref h) = handles {
        sync_current(
            h,
            target_pid,
            &target_app,
            &mut name_cache,
            &level_bits,
            &muted,
            &is_per_app,
        );
    }

    loop {
        if last_cache_clear.elapsed() >= Duration::from_secs(30) {
            name_cache.clear();
            last_cache_clear = Instant::now();
        }
        match rx.recv_timeout(Duration::from_millis(1_500)) {
            Ok(first_cmd) => {
                let mut latest_vol: Option<Option<f32>> = None; // Some(Some(lvl)) = Set, Some(None) = ToggleMute
                let mut target_changed = false;
                let mut queue_cmd = |cmd: VolCmd| match cmd {
                    VolCmd::Set(lvl) => latest_vol = Some(Some(lvl)),
                    VolCmd::ToggleMute => latest_vol = Some(None),
                    VolCmd::SetTarget { pid, app_name } => {
                        if pid != target_pid || !app_name.eq_ignore_ascii_case(&target_app) {
                            target_pid = pid;
                            target_app = app_name;
                            name_cache.clear();
                            last_cache_clear = Instant::now();
                            target_changed = true;
                        }
                    }
                };
                queue_cmd(first_cmd);
                while let Ok(next) = rx.try_recv() {
                    queue_cmd(next);
                }
                if handles.is_none() {
                    handles = open_audio();
                }
                if let Some(ref h) = handles {
                    if let Some(cmd_opt) = latest_vol {
                        last_cmd_at = Some(Instant::now());
                        if !apply_volume_cmd(
                            h,
                            target_pid,
                            &target_app,
                            &mut name_cache,
                            cmd_opt,
                            &is_per_app,
                            &muted,
                        ) {
                            handles = open_audio();
                        }
                    } else if target_changed
                        && !sync_current(
                            h,
                            target_pid,
                            &target_app,
                            &mut name_cache,
                            &level_bits,
                            &muted,
                            &is_per_app,
                        )
                    {
                        handles = open_audio();
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let allow_poll = last_cmd_at
                    .map(|t| t.elapsed() >= Duration::from_millis(300))
                    .unwrap_or(true);
                if !allow_poll {
                    continue;
                }
                if let Some(ref h) = handles {
                    if !sync_current(
                        h,
                        target_pid,
                        &target_app,
                        &mut name_cache,
                        &level_bits,
                        &muted,
                        &is_per_app,
                    ) {
                        handles = open_audio();
                    }
                } else {
                    handles = open_audio();
                    if let Some(ref h) = handles {
                        sync_current(
                            h,
                            target_pid,
                            &target_app,
                            &mut name_cache,
                            &level_bits,
                            &muted,
                            &is_per_app,
                        );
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
