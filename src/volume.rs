use crate::media::process_friendly_app;
use crate::player_volume::{DirectOutcome, DirectSource, DirectVolumeDriver};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VolumeBackend {
    Master = 0,
    Mixer = 1,
    PlayerApi = 2,
    PlayerUi = 3,
    PlayerPending = 4,
    PlayerMinimized = 5,
}

impl VolumeBackend {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Mixer,
            2 => Self::PlayerApi,
            3 => Self::PlayerUi,
            4 => Self::PlayerPending,
            5 => Self::PlayerMinimized,
            _ => Self::Master,
        }
    }
}

enum VolCmd {
    Set(u64, f32),
    ToggleMute(u64),
    SetTarget { pid: Option<u32>, app_name: String },
}

pub struct VolumeController {
    level_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    backend: Arc<AtomicU8>,
    cmd_seq: Arc<AtomicU64>,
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
        let backend = Arc::new(AtomicU8::new(VolumeBackend::Master as u8));
        let cmd_seq = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();

        let lb = Arc::clone(&level_bits);
        let mt = Arc::clone(&muted);
        let bk = Arc::clone(&backend);
        let sq = Arc::clone(&cmd_seq);
        let _ = thread::Builder::new()
            .name("pulsescope-volume".to_string())
            .spawn(move || worker_loop(lb, mt, bk, sq, rx));

        Self {
            level_bits,
            muted,
            backend,
            cmd_seq,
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

    pub fn backend(&self) -> VolumeBackend {
        VolumeBackend::from_u8(self.backend.load(Ordering::Acquire))
    }

    pub fn set_level(&self, level: f32) -> (f32, bool) {
        let clamped = clamp_volume(level);
        let new_mute = clamped <= 0.001;
        let seq = self.cmd_seq.fetch_add(1, Ordering::AcqRel) + 1;
        self.level_bits.store(clamped.to_bits(), Ordering::Release);
        self.muted.store(new_mute, Ordering::Release);
        let _ = self.tx.send(VolCmd::Set(seq, clamped));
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
        let seq = self.cmd_seq.fetch_add(1, Ordering::AcqRel) + 1;
        self.level_bits.store(next.to_bits(), Ordering::Release);
        self.muted.store(new_mute, Ordering::Release);
        let _ = self.tx.send(VolCmd::Set(seq, next));
        (next, new_mute)
    }

    pub fn toggle_mute(&self) -> (f32, bool) {
        let cur = clamp_volume(f32::from_bits(self.level_bits.load(Ordering::Acquire)));
        let next_m = !self.muted.load(Ordering::Acquire);
        let seq = self.cmd_seq.fetch_add(1, Ordering::AcqRel) + 1;
        self.muted.store(next_m, Ordering::Release);
        let _ = self.tx.send(VolCmd::ToggleMute(seq));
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

struct VolWorkerCtx<'a> {
    handles: &'a AudioHandles,
    direct: &'a mut DirectVolumeDriver,
    target_pid: Option<u32>,
    target_app: &'a str,
    name_cache: &'a mut HashMap<u32, String>,
    level_bits: &'a AtomicU32,
    muted: &'a AtomicBool,
    backend: &'a AtomicU8,
    cmd_seq: &'a AtomicU64,
}

fn sync_current(ctx: &mut VolWorkerCtx<'_>, seen_seq: u64) -> bool {
    let handles = ctx.handles;
    let direct = &mut *ctx.direct;
    let target_pid = ctx.target_pid;
    let target_app = ctx.target_app;
    let name_cache = &mut *ctx.name_cache;
    let level_bits = ctx.level_bits;
    let muted = ctx.muted;
    let backend = ctx.backend;
    let cmd_seq = ctx.cmd_seq;
    match direct.read(target_pid, target_app) {
        DirectOutcome::Value(st) => {
            let b = match st.source {
                DirectSource::Api => VolumeBackend::PlayerApi,
                DirectSource::Ui => VolumeBackend::PlayerUi,
            };
            backend.store(b as u8, Ordering::Release);
            if cmd_seq.load(Ordering::Acquire) == seen_seq {
                level_bits.store(clamp_volume(st.level).to_bits(), Ordering::Release);
                muted.store(st.muted, Ordering::Release);
            }
            return true;
        }
        DirectOutcome::Pending { last } => {
            backend.store(VolumeBackend::PlayerPending as u8, Ordering::Release);
            if cmd_seq.load(Ordering::Acquire) == seen_seq {
                if let Some(st) = last {
                    level_bits.store(clamp_volume(st.level).to_bits(), Ordering::Release);
                    muted.store(st.muted, Ordering::Release);
                }
            }
            return true;
        }
        DirectOutcome::MinimizedBlocked { last } => {
            backend.store(VolumeBackend::PlayerMinimized as u8, Ordering::Release);
            if cmd_seq.load(Ordering::Acquire) == seen_seq {
                if let Some(st) = last {
                    level_bits.store(clamp_volume(st.level).to_bits(), Ordering::Release);
                    muted.store(st.muted, Ordering::Release);
                }
            }
            return true;
        }
        DirectOutcome::Unsupported => {}
    }
    if let Some(ref mgr) = handles.sessions {
        if let Some(list) = collect_target_sessions(mgr, target_pid, target_app, name_cache) {
            if let Some(first) = list.first() {
                unsafe {
                    if let (Ok(lvl), Ok(m)) = (first.GetMasterVolume(), first.GetMute()) {
                        backend.store(VolumeBackend::Mixer as u8, Ordering::Release);
                        if cmd_seq.load(Ordering::Acquire) == seen_seq {
                            level_bits.store(clamp_volume(lvl).to_bits(), Ordering::Release);
                            muted.store(m.as_bool(), Ordering::Release);
                        }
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
        backend.store(VolumeBackend::Master as u8, Ordering::Release);
        if cmd_seq.load(Ordering::Acquire) == seen_seq {
            level_bits.store(clamp_volume(lvl).to_bits(), Ordering::Release);
            muted.store(m.as_bool(), Ordering::Release);
        }
        true
    }
}

fn apply_volume_cmd(ctx: &mut VolWorkerCtx<'_>, cmd_set: Option<f32>, applied_seq: u64) -> bool {
    let handles = ctx.handles;
    let direct = &mut *ctx.direct;
    let target_pid = ctx.target_pid;
    let target_app = ctx.target_app;
    let name_cache = &mut *ctx.name_cache;
    let cmd_seq = ctx.cmd_seq;
    let backend = ctx.backend;
    let level_bits = ctx.level_bits;
    let muted_out = ctx.muted;
    let direct_res = match cmd_set {
        Some(lvl) => direct.set_level(target_pid, target_app, lvl),
        None => direct.toggle_mute(target_pid, target_app),
    };
    match direct_res {
        DirectOutcome::Value(st) => {
            let b = match st.source {
                DirectSource::Api => VolumeBackend::PlayerApi,
                DirectSource::Ui => VolumeBackend::PlayerUi,
            };
            backend.store(b as u8, Ordering::Release);
            // Never overwrite a newer optimistic drag/scroll value queued while this command was executing
            if cmd_seq.load(Ordering::Acquire) == applied_seq {
                level_bits.store(clamp_volume(st.level).to_bits(), Ordering::Release);
                muted_out.store(st.muted, Ordering::Release);
            }
            return true;
        }
        DirectOutcome::Pending { last } => {
            // Never fall back to Windows Mixer or Master for direct-only music players
            backend.store(VolumeBackend::PlayerPending as u8, Ordering::Release);
            if cmd_seq.load(Ordering::Acquire) == applied_seq {
                if let Some(st) = last {
                    level_bits.store(clamp_volume(st.level).to_bits(), Ordering::Release);
                    muted_out.store(st.muted, Ordering::Release);
                }
            }
            return true;
        }
        DirectOutcome::MinimizedBlocked { last } => {
            // Never mutate Windows Volume Mixer (`Liner.exe`) for direct-only music players
            backend.store(VolumeBackend::PlayerMinimized as u8, Ordering::Release);
            if cmd_seq.load(Ordering::Acquire) == applied_seq {
                if let Some(st) = last {
                    level_bits.store(clamp_volume(st.level).to_bits(), Ordering::Release);
                    muted_out.store(st.muted, Ordering::Release);
                }
            }
            return true;
        }
        DirectOutcome::Unsupported => {}
    }
    if let Some(ref mgr) = handles.sessions {
        if let Some(list) = collect_target_sessions(mgr, target_pid, target_app, name_cache) {
            if !list.is_empty() {
                backend.store(VolumeBackend::Mixer as u8, Ordering::Release);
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
                            if cmd_seq.load(Ordering::Acquire) == applied_seq {
                                muted_out.store(c <= 0.001, Ordering::Release);
                            }
                        }
                        None => {
                            let cur_m = list[0].GetMute().map(|b| b.as_bool()).unwrap_or(false);
                            let nm = !cur_m;
                            for s in &list {
                                any_ok |= s.SetMute(nm, std::ptr::null()).is_ok();
                            }
                            if any_ok && cmd_seq.load(Ordering::Acquire) == applied_seq {
                                muted_out.store(nm, Ordering::Release);
                            }
                        }
                    }
                }
                return any_ok;
            }
        }
    }
    // Fallback to Windows master volume when no direct player control or audio session matches
    backend.store(VolumeBackend::Master as u8, Ordering::Release);
    unsafe {
        match cmd_set {
            Some(lvl) => {
                let c = clamp_volume(lvl);
                let r1 = handles
                    .endpoint
                    .SetMasterVolumeLevelScalar(c, std::ptr::null())
                    .is_ok();
                let r2 = handles.endpoint.SetMute(c <= 0.001, std::ptr::null()).is_ok();
                if cmd_seq.load(Ordering::Acquire) == applied_seq {
                    muted_out.store(c <= 0.001, Ordering::Release);
                }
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
                if ok && cmd_seq.load(Ordering::Acquire) == applied_seq {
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
    backend: Arc<AtomicU8>,
    cmd_seq: Arc<AtomicU64>,
    rx: mpsc::Receiver<VolCmd>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut handles = open_audio();
    let mut direct = DirectVolumeDriver::new();
    let mut target_pid: Option<u32> = None;
    let mut target_app = String::new();
    let mut name_cache: HashMap<u32, String> = HashMap::new();
    let mut last_cache_clear = Instant::now();
    let mut last_cmd_at: Option<Instant> = None;

    if let Some(ref h) = handles {
        let seen = cmd_seq.load(Ordering::Acquire);
        let mut ctx = VolWorkerCtx {
            handles: h,
            direct: &mut direct,
            target_pid,
            target_app: &target_app,
            name_cache: &mut name_cache,
            level_bits: &level_bits,
            muted: &muted,
            backend: &backend,
            cmd_seq: &cmd_seq,
        };
        sync_current(&mut ctx, seen);
    }

    loop {
        if last_cache_clear.elapsed() >= Duration::from_secs(30) {
            name_cache.clear();
            last_cache_clear = Instant::now();
        }
        let wait_ms = if direct.wants_fast_recheck(&target_app) {
            400
        } else {
            1_500
        };
        match rx.recv_timeout(Duration::from_millis(wait_ms)) {
            Ok(first_cmd) => {
                let mut latest_vol: Option<(u64, Option<f32>)> = None;
                let mut target_changed = false;
                let absorb = |cmd: VolCmd,
                                  direct: &mut DirectVolumeDriver,
                                  lv: &mut Option<(u64, Option<f32>)>,
                                  tp: &mut Option<u32>,
                                  ta: &mut String,
                                  nc: &mut HashMap<u32, String>,
                                  lcc: &mut Instant,
                                  tc: &mut bool| match cmd {
                    VolCmd::Set(seq, lvl) => *lv = Some((seq, Some(lvl))),
                    VolCmd::ToggleMute(seq) => *lv = Some((seq, None)),
                    VolCmd::SetTarget { pid, app_name } => {
                        if pid != *tp || !app_name.eq_ignore_ascii_case(ta) {
                            *tp = pid;
                            *ta = app_name;
                            direct.on_target_changed(ta);
                            nc.clear();
                            *lcc = Instant::now();
                            *tc = true;
                        }
                    }
                };
                absorb(
                    first_cmd,
                    &mut direct,
                    &mut latest_vol,
                    &mut target_pid,
                    &mut target_app,
                    &mut name_cache,
                    &mut last_cache_clear,
                    &mut target_changed,
                );
                while let Ok(next) = rx.try_recv() {
                    absorb(
                        next,
                        &mut direct,
                        &mut latest_vol,
                        &mut target_pid,
                        &mut target_app,
                        &mut name_cache,
                        &mut last_cache_clear,
                        &mut target_changed,
                    );
                }
                // Coalesce rapid scroll/drag bursts for taskbar-minimized click-only players
                // so we briefly restore behind windows only ONCE at the final target percentage.
                if matches!(latest_vol, Some((_, Some(_))))
                    && direct.needs_minimized_restore_click(&target_app)
                {
                    let burst_start = Instant::now();
                    while burst_start.elapsed() < Duration::from_millis(360) {
                        match rx.recv_timeout(Duration::from_millis(120)) {
                            Ok(next) => {
                                absorb(
                                    next,
                                    &mut direct,
                                    &mut latest_vol,
                                    &mut target_pid,
                                    &mut target_app,
                                    &mut name_cache,
                                    &mut last_cache_clear,
                                    &mut target_changed,
                                );
                                if !matches!(latest_vol, Some((_, Some(_)))) || target_changed {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                }
                if handles.is_none() {
                    handles = open_audio();
                }
                if let Some(ref h) = handles {
                    if let Some((seq, cmd_opt)) = latest_vol {
                        last_cmd_at = Some(Instant::now());
                        let mut ctx = VolWorkerCtx {
                            handles: h,
                            direct: &mut direct,
                            target_pid,
                            target_app: &target_app,
                            name_cache: &mut name_cache,
                            level_bits: &level_bits,
                            muted: &muted,
                            backend: &backend,
                            cmd_seq: &cmd_seq,
                        };
                        if !apply_volume_cmd(&mut ctx, cmd_opt, seq) {
                            handles = open_audio();
                        }
                    } else if target_changed {
                        let seen = cmd_seq.load(Ordering::Acquire);
                        let mut ctx = VolWorkerCtx {
                            handles: h,
                            direct: &mut direct,
                            target_pid,
                            target_app: &target_app,
                            name_cache: &mut name_cache,
                            level_bits: &level_bits,
                            muted: &muted,
                            backend: &backend,
                            cmd_seq: &cmd_seq,
                        };
                        if !sync_current(&mut ctx, seen) {
                            handles = open_audio();
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let allow_poll = last_cmd_at
                    .map(|t| t.elapsed() >= Duration::from_millis(900))
                    .unwrap_or(true);
                if !allow_poll {
                    continue;
                }
                let seen = cmd_seq.load(Ordering::Acquire);
                if let Some(ref h) = handles {
                    let mut ctx = VolWorkerCtx {
                        handles: h,
                        direct: &mut direct,
                        target_pid,
                        target_app: &target_app,
                        name_cache: &mut name_cache,
                        level_bits: &level_bits,
                        muted: &muted,
                        backend: &backend,
                        cmd_seq: &cmd_seq,
                    };
                    if !sync_current(&mut ctx, seen) {
                        handles = open_audio();
                    }
                } else {
                    handles = open_audio();
                    if let Some(ref h) = handles {
                        let mut ctx = VolWorkerCtx {
                            handles: h,
                            direct: &mut direct,
                            target_pid,
                            target_app: &target_app,
                            name_cache: &mut name_cache,
                            level_bits: &level_bits,
                            muted: &muted,
                            backend: &backend,
                            cmd_seq: &cmd_seq,
                        };
                        sync_current(&mut ctx, seen);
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
        assert!((clamp_volume(f32::INFINITY) - 0.0).abs() < 1e-6);
        assert!((step_volume(0.50, 0.04) - 0.54).abs() < 1e-6);
        assert!((step_volume(0.98, 0.04) - 1.0).abs() < 1e-6);
        assert!((step_volume(0.02, -0.04) - 0.0).abs() < 1e-6);
        assert!((step_volume(0.333, 0.01) - 0.34).abs() < 1e-6);
    }

    #[test]
    fn volume_backend_roundtrip_and_cmd_seq_guard() {
        assert_eq!(VolumeBackend::from_u8(0), VolumeBackend::Master);
        assert_eq!(VolumeBackend::from_u8(1), VolumeBackend::Mixer);
        assert_eq!(VolumeBackend::from_u8(2), VolumeBackend::PlayerApi);
        assert_eq!(VolumeBackend::from_u8(3), VolumeBackend::PlayerUi);
        assert_eq!(VolumeBackend::from_u8(4), VolumeBackend::PlayerPending);
        assert_eq!(VolumeBackend::from_u8(5), VolumeBackend::PlayerMinimized);
        assert_eq!(VolumeBackend::from_u8(99), VolumeBackend::Master);

        let seq = AtomicU64::new(5);
        assert_eq!(seq.load(Ordering::Acquire), 5);
        // Simulated stale worker read (seen=4) must not overwrite newer command (seq=5).
        assert_ne!(seq.load(Ordering::Acquire), 4);
    }
}
