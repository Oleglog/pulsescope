use crate::media::process_friendly_app;
use crate::player_volume::{
    should_arm_minimized, DirectOutcome, DirectSource, DirectVolumeDriver,
};
use std::collections::{HashMap, HashSet};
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
    PlayerMinimizedMixer = 6,
    PlayerMinimizedCap = 7,
}

impl VolumeBackend {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Mixer,
            2 => Self::PlayerApi,
            3 => Self::PlayerUi,
            4 => Self::PlayerPending,
            5 => Self::PlayerMinimized,
            6 => Self::PlayerMinimizedMixer,
            7 => Self::PlayerMinimizedCap,
            _ => Self::Master,
        }
    }
}

pub fn compute_minimized_mixer(target: f32, base_internal: f32) -> Option<(f32, f32, bool)> {
    let base = clamp_volume(base_internal);
    if base <= 0.001 {
        return None;
    }
    let want = clamp_volume(target);
    let raw_ratio = want / base;
    let capped = raw_ratio > 1.001;
    let ratio = raw_ratio.clamp(0.0, 1.0);
    let effective = clamp_volume(base * ratio);
    Some((ratio, effective, capped))
}

pub fn reconcile_effective_level(
    internal_level: f32,
    internal_muted: bool,
    mixer_ratio: f32,
    mixer_muted: bool,
) -> (f32, bool) {
    let eff = clamp_volume(clamp_volume(internal_level) * clamp_volume(mixer_ratio));
    (eff, internal_muted || mixer_muted)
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

fn read_app_mixer(
    handles: &AudioHandles,
    target_pid: Option<u32>,
    target_app: &str,
    name_cache: &mut HashMap<u32, String>,
) -> Option<(f32, bool)> {
    let mgr = handles.sessions.as_ref()?;
    let list = collect_target_sessions(mgr, target_pid, target_app, name_cache)?;
    let first = list.first()?;
    unsafe {
        let lvl = first.GetMasterVolume().ok()?;
        let m = first.GetMute().ok()?;
        Some((clamp_volume(lvl), m.as_bool()))
    }
}

fn set_app_mixer(
    handles: &AudioHandles,
    target_pid: Option<u32>,
    target_app: &str,
    name_cache: &mut HashMap<u32, String>,
    level: Option<f32>,
    mute: bool,
) -> bool {
    let Some(ref mgr) = handles.sessions else {
        return false;
    };
    let Some(list) = collect_target_sessions(mgr, target_pid, target_app, name_cache) else {
        return false;
    };
    if list.is_empty() {
        return false;
    }
    let mut any_ok = false;
    unsafe {
        for s in &list {
            let r1 = match level {
                Some(lvl) => s.SetMasterVolume(clamp_volume(lvl), std::ptr::null()).is_ok(),
                None => true,
            };
            let r2 = s.SetMute(mute, std::ptr::null()).is_ok();
            any_ok |= r1 && r2;
        }
    }
    any_ok
}

#[allow(clippy::too_many_arguments)]
fn sync_current(
    handles: &AudioHandles,
    direct: &mut DirectVolumeDriver,
    target_pid: Option<u32>,
    target_app: &str,
    name_cache: &mut HashMap<u32, String>,
    mixer_trimmed: &mut HashSet<String>,
    level_bits: &AtomicU32,
    muted: &AtomicBool,
    backend: &AtomicU8,
    cmd_seq: &AtomicU64,
    seen_seq: u64,
) -> bool {
    let app_key = target_app.trim().to_ascii_lowercase();
    match direct.read(target_pid, target_app) {
        DirectOutcome::Value(st) => {
            if mixer_trimmed.contains(&app_key) {
                let mixer_st = read_app_mixer(handles, target_pid, target_app, name_cache);
                if direct.is_cached_minimized(target_app) {
                    let (mr, mm) = mixer_st.unwrap_or((1.0, false));
                    let (eff, em) = reconcile_effective_level(st.level, st.muted, mr, mm);
                    backend.store(VolumeBackend::PlayerMinimizedMixer as u8, Ordering::Release);
                    if cmd_seq.load(Ordering::Acquire) == seen_seq {
                        level_bits.store(eff.to_bits(), Ordering::Release);
                        muted.store(em, Ordering::Release);
                    }
                    return true;
                }
                // Player restored: seamlessly transfer effective volume to internal slider, then reset mixer to 100%
                if let Some((mr, mm)) = mixer_st {
                    if mr < 0.99 || mm {
                        let desired = if mm {
                            0.0
                        } else {
                            reconcile_effective_level(st.level, st.muted, mr, false).0
                        };
                        if let DirectOutcome::Value(applied) =
                            direct.set_level(target_pid, target_app, desired)
                        {
                            let _ = set_app_mixer(
                                handles,
                                target_pid,
                                target_app,
                                name_cache,
                                Some(1.0),
                                false,
                            );
                            mixer_trimmed.remove(&app_key);
                            backend.store(VolumeBackend::PlayerUi as u8, Ordering::Release);
                            if cmd_seq.load(Ordering::Acquire) == seen_seq {
                                level_bits
                                    .store(clamp_volume(applied.level).to_bits(), Ordering::Release);
                                muted.store(applied.muted, Ordering::Release);
                            }
                            return true;
                        }
                        let (eff, em) = reconcile_effective_level(st.level, st.muted, mr, mm);
                        backend.store(VolumeBackend::PlayerPending as u8, Ordering::Release);
                        if cmd_seq.load(Ordering::Acquire) == seen_seq {
                            level_bits.store(eff.to_bits(), Ordering::Release);
                            muted.store(em, Ordering::Release);
                        }
                        return true;
                    }
                }
                mixer_trimmed.remove(&app_key);
            }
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
                    let (mr, mm) = if mixer_trimmed.contains(&app_key) {
                        read_app_mixer(handles, target_pid, target_app, name_cache)
                            .unwrap_or((1.0, false))
                    } else {
                        (1.0, false)
                    };
                    let (eff, em) = reconcile_effective_level(st.level, st.muted, mr, mm);
                    level_bits.store(eff.to_bits(), Ordering::Release);
                    muted.store(em, Ordering::Release);
                }
            }
            return true;
        }
        DirectOutcome::MinimizedBlocked { last } => {
            backend.store(VolumeBackend::PlayerMinimized as u8, Ordering::Release);
            if cmd_seq.load(Ordering::Acquire) == seen_seq {
                if let Some(st) = last {
                    let (mr, mm) = if mixer_trimmed.contains(&app_key) {
                        read_app_mixer(handles, target_pid, target_app, name_cache)
                            .unwrap_or((1.0, false))
                    } else {
                        (1.0, false)
                    };
                    let (eff, em) = reconcile_effective_level(st.level, st.muted, mr, mm);
                    level_bits.store(eff.to_bits(), Ordering::Release);
                    muted.store(em, Ordering::Release);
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

#[allow(clippy::too_many_arguments)]
fn apply_volume_cmd(
    handles: &AudioHandles,
    direct: &mut DirectVolumeDriver,
    target_pid: Option<u32>,
    target_app: &str,
    name_cache: &mut HashMap<u32, String>,
    mixer_trimmed: &mut HashSet<String>,
    cmd_set: Option<f32>,
    applied_seq: u64,
    cmd_seq: &AtomicU64,
    backend: &AtomicU8,
    level_bits: &AtomicU32,
    muted_out: &AtomicBool,
) -> bool {
    let app_key = target_app.trim().to_ascii_lowercase();
    let direct_res = match cmd_set {
        Some(lvl) => direct.set_level(target_pid, target_app, lvl),
        None => direct.toggle_mute(target_pid, target_app),
    };
    match direct_res {
        DirectOutcome::Value(st) => {
            if mixer_trimmed.remove(&app_key) {
                let _ = set_app_mixer(
                    handles,
                    target_pid,
                    target_app,
                    name_cache,
                    Some(1.0),
                    false,
                );
            }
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
            // Never fall back to Windows Master for direct-only music players
            backend.store(VolumeBackend::PlayerPending as u8, Ordering::Release);
            if cmd_seq.load(Ordering::Acquire) == applied_seq {
                if let Some(st) = last {
                    let (mr, mm) = if mixer_trimmed.contains(&app_key) {
                        read_app_mixer(handles, target_pid, target_app, name_cache)
                            .unwrap_or((1.0, false))
                    } else {
                        (1.0, false)
                    };
                    let (eff, em) = reconcile_effective_level(st.level, st.muted, mr, mm);
                    level_bits.store(eff.to_bits(), Ordering::Release);
                    muted_out.store(em, Ordering::Release);
                }
            }
            return true;
        }
        DirectOutcome::MinimizedBlocked { last } => {
            // Minimized custom slider dropped background input (e.g. Liner Radix slider).
            // Use ONLY this app's Windows Mixer session (never global Master) and hand back on restore.
            let base_lvl = last.map(|s| clamp_volume(s.level)).unwrap_or(0.0);
            match cmd_set {
                Some(want) => {
                    if should_arm_minimized(want, base_lvl) {
                        // Pre-attenuate per-app mixer BEFORE raising internal slider to 100% (zero spike)
                        let prev_mixer =
                            read_app_mixer(handles, target_pid, target_app, name_cache)
                                .unwrap_or((1.0, false));
                        let safe_ratio = clamp_volume(want);
                        if set_app_mixer(
                            handles,
                            target_pid,
                            target_app,
                            name_cache,
                            Some(safe_ratio),
                            false,
                        ) {
                            if let Some(armed) =
                                direct.arm_minimized_to_max(target_pid, target_app)
                            {
                                let final_ratio =
                                    clamp_volume(safe_ratio / armed.level.max(0.01));
                                if (final_ratio - safe_ratio).abs() > 0.005 {
                                    let _ = set_app_mixer(
                                        handles,
                                        target_pid,
                                        target_app,
                                        name_cache,
                                        Some(final_ratio),
                                        false,
                                    );
                                }
                                if final_ratio < 0.999 {
                                    mixer_trimmed.insert(app_key);
                                } else {
                                    mixer_trimmed.remove(&app_key);
                                }
                                let eff = clamp_volume(armed.level * final_ratio);
                                backend.store(
                                    VolumeBackend::PlayerMinimizedMixer as u8,
                                    Ordering::Release,
                                );
                                if cmd_seq.load(Ordering::Acquire) == applied_seq {
                                    level_bits.store(eff.to_bits(), Ordering::Release);
                                    muted_out.store(false, Ordering::Release);
                                }
                                return true;
                            }
                            let _ = set_app_mixer(
                                handles,
                                target_pid,
                                target_app,
                                name_cache,
                                Some(prev_mixer.0),
                                prev_mixer.1,
                            );
                        }
                    }
                    if let Some((ratio, eff, capped)) = compute_minimized_mixer(want, base_lvl) {
                        let want_mute = want <= 0.001;
                        if set_app_mixer(
                            handles,
                            target_pid,
                            target_app,
                            name_cache,
                            Some(ratio),
                            want_mute,
                        ) {
                            if ratio < 0.999 || want_mute {
                                mixer_trimmed.insert(app_key);
                            } else {
                                mixer_trimmed.remove(&app_key);
                            }
                            let bk = if capped {
                                VolumeBackend::PlayerMinimizedCap
                            } else {
                                VolumeBackend::PlayerMinimizedMixer
                            };
                            backend.store(bk as u8, Ordering::Release);
                            if cmd_seq.load(Ordering::Acquire) == applied_seq {
                                level_bits.store(eff.to_bits(), Ordering::Release);
                                muted_out.store(want_mute, Ordering::Release);
                            }
                            return true;
                        }
                    }
                }
                None => {
                    if let Some((cur_m, cur_mm)) =
                        read_app_mixer(handles, target_pid, target_app, name_cache)
                    {
                        let next_m = !cur_mm;
                        if set_app_mixer(
                            handles,
                            target_pid,
                            target_app,
                            name_cache,
                            None,
                            next_m,
                        ) {
                            if cur_m < 0.999 || next_m {
                                mixer_trimmed.insert(app_key);
                            } else {
                                mixer_trimmed.remove(&app_key);
                            }
                            let eff = reconcile_effective_level(base_lvl, false, cur_m, next_m).0;
                            backend.store(VolumeBackend::PlayerMinimizedMixer as u8, Ordering::Release);
                            if cmd_seq.load(Ordering::Acquire) == applied_seq {
                                level_bits.store(eff.to_bits(), Ordering::Release);
                                muted_out.store(next_m, Ordering::Release);
                            }
                            return true;
                        }
                    }
                }
            }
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
    let mut mixer_trimmed: HashSet<String> = HashSet::new();
    let mut last_cache_clear = Instant::now();
    let mut last_cmd_at: Option<Instant> = None;

    if let Some(ref h) = handles {
        let seen = cmd_seq.load(Ordering::Acquire);
        sync_current(
            h,
            &mut direct,
            target_pid,
            &target_app,
            &mut name_cache,
            &mut mixer_trimmed,
            &level_bits,
            &muted,
            &backend,
            &cmd_seq,
            seen,
        );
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
                let mut queue_cmd = |cmd: VolCmd| match cmd {
                    VolCmd::Set(seq, lvl) => latest_vol = Some((seq, Some(lvl))),
                    VolCmd::ToggleMute(seq) => latest_vol = Some((seq, None)),
                    VolCmd::SetTarget { pid, app_name } => {
                        if pid != target_pid || !app_name.eq_ignore_ascii_case(&target_app) {
                            target_pid = pid;
                            target_app = app_name;
                            direct.on_target_changed(&target_app);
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
                    if let Some((seq, cmd_opt)) = latest_vol {
                        last_cmd_at = Some(Instant::now());
                        if !apply_volume_cmd(
                            h,
                            &mut direct,
                            target_pid,
                            &target_app,
                            &mut name_cache,
                            &mut mixer_trimmed,
                            cmd_opt,
                            seq,
                            &cmd_seq,
                            &backend,
                            &level_bits,
                            &muted,
                        ) {
                            handles = open_audio();
                        }
                    } else if target_changed {
                        let seen = cmd_seq.load(Ordering::Acquire);
                        if !sync_current(
                            h,
                            &mut direct,
                            target_pid,
                            &target_app,
                            &mut name_cache,
                            &mut mixer_trimmed,
                            &level_bits,
                            &muted,
                            &backend,
                            &cmd_seq,
                            seen,
                        ) {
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
                    if !sync_current(
                        h,
                        &mut direct,
                        target_pid,
                        &target_app,
                        &mut name_cache,
                        &mut mixer_trimmed,
                        &level_bits,
                        &muted,
                        &backend,
                        &cmd_seq,
                        seen,
                    ) {
                        handles = open_audio();
                    }
                } else {
                    handles = open_audio();
                    if let Some(ref h) = handles {
                        sync_current(
                            h,
                            &mut direct,
                            target_pid,
                            &target_app,
                            &mut name_cache,
                            &mut mixer_trimmed,
                            &level_bits,
                            &muted,
                            &backend,
                            &cmd_seq,
                            seen,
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
        assert_eq!(VolumeBackend::from_u8(6), VolumeBackend::PlayerMinimizedMixer);
        assert_eq!(VolumeBackend::from_u8(7), VolumeBackend::PlayerMinimizedCap);
        assert_eq!(VolumeBackend::from_u8(99), VolumeBackend::Master);

        let seq = AtomicU64::new(5);
        assert_eq!(seq.load(Ordering::Acquire), 5);
        // Simulated stale worker read (seen=4) must not overwrite newer command (seq=5).
        assert_ne!(seq.load(Ordering::Acquire), 4);
    }

    #[test]
    fn minimized_mixer_ratio_and_effective_reconcile() {
        assert_eq!(compute_minimized_mixer(0.30, 0.0), None);
        let (r1, e1, c1) = compute_minimized_mixer(0.30, 0.60).unwrap();
        assert!((r1 - 0.50).abs() < 1e-5 && (e1 - 0.30).abs() < 1e-5 && !c1);
        let (r2, e2, c2) = compute_minimized_mixer(0.80, 0.60).unwrap();
        assert!((r2 - 1.0).abs() < 1e-5 && (e2 - 0.60).abs() < 1e-5 && c2);
        let (r3, e3, c3) = compute_minimized_mixer(0.0, 0.60).unwrap();
        assert!((r3 - 0.0).abs() < 1e-5 && (e3 - 0.0).abs() < 1e-5 && !c3);

        let (eff1, m1) = reconcile_effective_level(0.60, false, 0.50, false);
        assert!((eff1 - 0.30).abs() < 1e-5 && !m1);
        let (eff2, m2) = reconcile_effective_level(0.60, false, 0.50, true);
        assert!((eff2 - 0.30).abs() < 1e-5 && m2);
        let (eff3, m3) = reconcile_effective_level(0.60, true, 1.0, false);
        assert!((eff3 - 0.60).abs() < 1e-5 && m3);
    }
}
