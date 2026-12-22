use crate::theme::{hsv_to_rgb, rgb_to_hsv, CustomColors};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IInputStream};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Prev,
    PlayPause,
    Next,
    Seek(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    pub app_name: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub is_visible: bool,
    pub z_rank: usize,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub timeline_ts_ms: u64,
    pub process_id: Option<u32>,
    pub window_rect: Option<(i32, i32, i32, i32)>,
    pub cover_colors: Option<CustomColors>,
}

const FILETIME_EPOCH_OFFSET_100NS: i64 = 116_444_736_000_000_000;

fn monotonic_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn now_filetime_100ns() -> i64 {
    let since_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    let unix_100ns = since_unix
        .as_secs()
        .saturating_mul(10_000_000)
        .saturating_add((since_unix.subsec_nanos() / 100) as u64);
    FILETIME_EPOCH_OFFSET_100NS.saturating_add(unix_100ns.min(i64::MAX as u64) as i64)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TimelineAnchor {
    track_key: String,
    raw_pos_ms: u64,
    last_updated_100ns: i64,
    is_playing: bool,
    anchor_pos_ms: u64,
    anchor_mono_ms: u64,
}

fn resolve_timeline(
    prev: Option<&TimelineAnchor>,
    track_key: &str,
    raw_pos_ms: u64,
    last_updated_100ns: i64,
    is_playing: bool,
    now_mono_ms: u64,
    now_ft_100ns: i64,
) -> (u64, u64, TimelineAnchor) {
    let stale_lut = prev.is_some_and(|p| {
        p.track_key == track_key
            && last_updated_100ns == p.last_updated_100ns
            && (raw_pos_ms != p.raw_pos_ms || is_playing != p.is_playing)
    });
    let lut_valid = !stale_lut
        && last_updated_100ns > FILETIME_EPOCH_OFFSET_100NS
        && now_ft_100ns >= last_updated_100ns
        && (((now_ft_100ns - last_updated_100ns) / 10_000) as u64) < 86_400_000;

    let (anchor_pos_ms, anchor_mono_ms) = if lut_valid {
        if let Some(p) = prev.filter(|p| {
            p.track_key == track_key
                && p.raw_pos_ms == raw_pos_ms
                && p.last_updated_100ns == last_updated_100ns
                && p.is_playing == is_playing
        }) {
            (p.anchor_pos_ms, p.anchor_mono_ms)
        } else {
            let age_ms = ((now_ft_100ns - last_updated_100ns) / 10_000) as u64;
            let pos = if is_playing {
                raw_pos_ms.saturating_add(age_ms)
            } else {
                raw_pos_ms
            };
            (pos, now_mono_ms)
        }
    } else if let Some(p) = prev.filter(|p| p.track_key == track_key && raw_pos_ms == p.raw_pos_ms)
    {
        if is_playing == p.is_playing {
            (p.anchor_pos_ms, p.anchor_mono_ms)
        } else if !is_playing && p.is_playing {
            let elapsed = now_mono_ms.saturating_sub(p.anchor_mono_ms);
            (p.anchor_pos_ms.saturating_add(elapsed), now_mono_ms)
        } else {
            (p.anchor_pos_ms, now_mono_ms)
        }
    } else {
        (raw_pos_ms, now_mono_ms)
    };

    let next_anchor = TimelineAnchor {
        track_key: track_key.to_string(),
        raw_pos_ms,
        last_updated_100ns,
        is_playing,
        anchor_pos_ms,
        anchor_mono_ms,
    };
    (anchor_pos_ms, anchor_mono_ms, next_anchor)
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            app_name: String::new(),
            title: String::new(),
            artist: String::new(),
            is_playing: false,
            is_visible: false,
            z_rank: usize::MAX,
            position_ms: 0,
            duration_ms: 0,
            timeline_ts_ms: 0,
            process_id: None,
            window_rect: None,
            cover_colors: None,
        }
    }
}

impl MediaInfo {
    pub fn estimated_position_ms(&self) -> u64 {
        let pos = if self.is_playing && self.timeline_ts_ms > 0 {
            let elapsed = monotonic_ms().saturating_sub(self.timeline_ts_ms);
            self.position_ms.saturating_add(elapsed)
        } else {
            self.position_ms
        };
        if self.duration_ms > 0 {
            pos.min(self.duration_ms)
        } else {
            pos
        }
    }

    pub fn format_display(&self) -> String {
        let track = match (self.artist.trim(), self.title.trim()) {
            ("", "") => String::new(),
            ("", t) => t.to_string(),
            (a, "") => a.to_string(),
            (a, t) => format!("{a} — {t}"),
        };

        let app = self.app_name.trim();
        match (app, track.as_str()) {
            ("", "") => String::new(),
            (a, "") => a.to_string(),
            ("", t) => t.to_string(),
            (a, t) => format!("{a} · {t}"),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MediaSnapshot {
    pub current: MediaInfo,
    pub sessions: Vec<MediaInfo>,
}

#[derive(Default)]
struct RawPoll {
    sessions: Vec<MediaInfo>,
    windows_current_app: Option<String>,
}

pub fn friendly_app_name(aumid: &str) -> String {
    let lower = aumid.to_lowercase();
    let mappings: &[(&str, &str)] = &[
        ("spotify", "Spotify"),
        ("yandexmusic", "Яндекс Музыка"),
        ("yandex.music", "Яндекс Музыка"),
        ("thorium", "Thorium"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("opera", "Opera"),
        ("brave", "Brave"),
        ("vivaldi", "Vivaldi"),
        ("telegram", "Telegram"),
        ("discord", "Discord"),
        ("vlc", "VLC"),
        ("foobar2000", "foobar2000"),
        ("aimp", "AIMP"),
        ("zune", "Media Player"),
        ("wmplayer", "Windows Media Player"),
        ("musicbee", "MusicBee"),
        ("itunes", "iTunes"),
        ("applemusic", "Apple Music"),
        ("vk", "VK Музыка"),
        ("zvuk", "Звук"),
    ];

    for &(needle, label) in mappings {
        if lower.contains(needle) {
            return label.to_string();
        }
    }

    let cleaned = aumid
        .rsplit('\\')
        .next()
        .unwrap_or(aumid)
        .split('!')
        .next()
        .unwrap_or(aumid);
    let cleaned = cleaned
        .strip_suffix(".exe")
        .or_else(|| cleaned.strip_suffix(".EXE"))
        .unwrap_or(cleaned)
        .trim();

    if cleaned.is_empty() {
        return String::new();
    }

    let mut chars = cleaned.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

struct WindowScan {
    visible_ranks: Vec<String>,
    app_pids: HashMap<String, u32>,
    app_rects: HashMap<String, (i32, i32, i32, i32)>,
}

unsafe extern "system" fn enum_visible_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    if GetWindowTextLengthW(hwnd) <= 0 {
        return 1;
    }
    let minimized = IsIconic(hwnd) != 0;
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return 1;
    }
    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if handle.is_null() {
        return 1;
    }
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
    CloseHandle(handle);

    if ok != 0 && len > 0 {
        let exe_path = String::from_utf16_lossy(&buf[..len as usize]);
        let app = friendly_app_name(&exe_path);
        if !app.is_empty() && !app.eq_ignore_ascii_case("pulsescope") {
            let scan = &mut *(lparam as *mut WindowScan);
            let key = app.to_lowercase();
            scan.app_pids.entry(key.clone()).or_insert(pid);
            if !minimized {
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &mut rc) != 0 && rc.right - rc.left >= 200 && rc.bottom - rc.top >= 120 {
                    scan.app_rects
                        .entry(key)
                        .or_insert((rc.left, rc.top, rc.right, rc.bottom));
                }
                if !scan.visible_ranks.iter().any(|n| n.eq_ignore_ascii_case(&app)) {
                    scan.visible_ranks.push(app);
                }
            }
        }
    }
    1
}

/// Returns friendly app names of visible top-level windows in Z-order plus app_name->PID/RECT maps.
fn collect_window_app_info() -> WindowScan {
    let mut scan = WindowScan {
        visible_ranks: Vec::new(),
        app_pids: HashMap::new(),
        app_rects: HashMap::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_visible_cb),
            (&mut scan as *mut WindowScan as *mut c_void) as LPARAM,
        );
    }
    scan
}

pub fn select_best_session(
    sessions: &[MediaInfo],
    preferred_app: Option<&str>,
    current_app: Option<&str>,
) -> MediaInfo {
    if sessions.is_empty() {
        return MediaInfo::default();
    }

    if let Some(pref) = preferred_app.map(str::trim).filter(|s| !s.is_empty()) {
        let mut matches: Vec<&MediaInfo> = sessions
            .iter()
            .filter(|s| s.app_name.eq_ignore_ascii_case(pref))
            .collect();
        matches.sort_by_key(|s| (!s.is_playing, !s.is_visible, s.z_rank));
        if let Some(best) = matches.first() {
            return (*best).clone();
        }
    }

    // 1. Actively playing AND visible window on screen (topmost Z-order wins!)
    if let Some(best) = sessions
        .iter()
        .filter(|s| s.is_playing && s.is_visible && !s.title.trim().is_empty())
        .min_by_key(|s| s.z_rank)
    {
        return best.clone();
    }

    // 2. Actively playing (even if minimized / background)
    if let Some(cur) = current_app {
        if let Some(best) = sessions
            .iter()
            .find(|s| s.is_playing && !s.title.trim().is_empty() && s.app_name.eq_ignore_ascii_case(cur))
        {
            return best.clone();
        }
    }
    if let Some(best) = sessions
        .iter()
        .find(|s| s.is_playing && !s.title.trim().is_empty())
    {
        return best.clone();
    }
    if let Some(best) = sessions.iter().find(|s| s.is_playing) {
        return best.clone();
    }

    // 3. Visible paused window with a track title (frontmost wins)
    if let Some(best) = sessions
        .iter()
        .filter(|s| s.is_visible && !s.title.trim().is_empty())
        .min_by_key(|s| s.z_rank)
    {
        return best.clone();
    }

    // 4. Windows current session or first with a title
    if let Some(cur) = current_app {
        if let Some(best) = sessions
            .iter()
            .find(|s| s.app_name.eq_ignore_ascii_case(cur) && !s.title.trim().is_empty())
        {
            return best.clone();
        }
    }

    sessions
        .iter()
        .find(|s| !s.title.trim().is_empty())
        .or_else(|| sessions.first())
        .cloned()
        .unwrap_or_default()
}

pub fn extract_cover_palette(rgba: &[u8], w: u32, h: u32) -> Option<CustomColors> {
    let wu = w as usize;
    let hu = h as usize;
    if wu == 0 || hu == 0 || rgba.len() < wu * hu * 4 {
        return None;
    }

    #[derive(Clone, Copy, Default)]
    struct Bucket {
        weight: f32,
        sin_sum: f32,
        cos_sum: f32,
        sat_sum: f32,
        val_sum: f32,
    }

    let mut buckets = [Bucket::default(); 12];
    let step_x = (wu / 32).max(1);
    let step_y = (hu / 32).max(1);

    let mut y = 0usize;
    while y < hu {
        let row = y * wu * 4;
        let mut x = 0usize;
        while x < wu {
            let idx = row + x * 4;
            let a = rgba[idx + 3];
            if a >= 128 {
                let r = rgba[idx];
                let g = rgba[idx + 1];
                let b = rgba[idx + 2];
                let (hue, sat, val) = rgb_to_hsv((r, g, b));
                if val >= 0.14 && !(val > 0.96 && sat < 0.10) && sat >= 0.12 {
                    let wt = sat.powf(1.4) * (0.25 + 0.75 * val);
                    let bi = ((hue / 30.0).floor() as usize).min(11);
                    let rad = hue.to_radians();
                    let bk = &mut buckets[bi];
                    bk.weight += wt;
                    bk.sin_sum += rad.sin() * wt;
                    bk.cos_sum += rad.cos() * wt;
                    bk.sat_sum += sat * wt;
                    bk.val_sum += val * wt;
                }
            }
            x += step_x;
        }
        y += step_y;
    }

    let mut ranked: Vec<(f32, f32, f32, f32)> = buckets
        .iter()
        .filter(|b| b.weight > 0.01)
        .map(|b| {
            let hue = b.sin_sum.atan2(b.cos_sum).to_degrees().rem_euclid(360.0);
            let sat = (b.sat_sum / b.weight).clamp(0.58, 0.92);
            let val = (b.val_sum / b.weight).clamp(0.76, 0.98);
            (b.weight, hue, sat, val)
        })
        .collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

    let Some(&(top_w, h_b, s_b, v_b)) = ranked.first() else {
        return Some(CustomColors {
            stop_a: (148, 163, 184),
            stop_b: (203, 213, 225),
            stop_c: (125, 211, 252),
        });
    };
    if top_w < 0.5 {
        return Some(CustomColors {
            stop_a: (148, 163, 184),
            stop_b: (203, 213, 225),
            stop_c: (125, 211, 252),
        });
    }

    let hue_dist = |a: f32, b: f32| -> f32 {
        let d = (a - b).abs().rem_euclid(360.0);
        d.min(360.0 - d)
    };

    let (h_a, s_a, v_a) = ranked
        .iter()
        .skip(1)
        .find(|&&(_, h, _, _)| hue_dist(h, h_b) >= 38.0)
        .map(|&(_, h, s, v)| (h, s, v))
        .unwrap_or(((h_b - 42.0).rem_euclid(360.0), s_b, (v_b * 0.95).clamp(0.76, 0.98)));

    let (h_c, s_c, v_c) = ranked
        .iter()
        .skip(1)
        .find(|&&(_, h, _, _)| hue_dist(h, h_b) >= 38.0 && hue_dist(h, h_a) >= 38.0)
        .map(|&(_, h, s, v)| (h, s, v))
        .unwrap_or(((h_b + 48.0).rem_euclid(360.0), (s_b * 0.94).clamp(0.58, 0.92), v_b));

    Some(CustomColors {
        stop_a: hsv_to_rgb(h_a, s_a, v_a),
        stop_b: hsv_to_rgb(h_b, s_b, v_b),
        stop_c: hsv_to_rgb(h_c, s_c, v_c),
    })
}

fn read_thumbnail_palette(
    props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<CustomColors> {
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let input: IInputStream = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let _ = reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let avail = reader.UnconsumedBufferLength().ok()? as usize;
    if avail == 0 {
        return None;
    }
    let mut bytes = vec![0u8; avail];
    reader.ReadBytes(&mut bytes).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    extract_cover_palette(img.as_raw(), img.width(), img.height())
}

pub struct MediaMonitor {
    raw: Arc<Mutex<RawPoll>>,
    cmd_tx: mpsc::Sender<(MediaCommand, Option<String>)>,
}

impl MediaMonitor {
    pub fn start() -> Self {
        let raw = Arc::new(Mutex::new(RawPoll::default()));
        let shared = Arc::clone(&raw);
        let (cmd_tx, cmd_rx) = mpsc::channel();

        let _ = thread::Builder::new()
            .name("pulsescope-smtc".to_string())
            .spawn(move || poll_loop(shared, cmd_rx));

        Self { raw, cmd_tx }
    }

    pub fn send_command(&self, cmd: MediaCommand, target_app: Option<String>) {
        let _ = self.cmd_tx.send((cmd, target_app));
    }

    pub fn snapshot(&self, preferred_app: Option<&str>) -> MediaSnapshot {
        let Ok(guard) = self.raw.lock() else {
            return MediaSnapshot::default();
        };
        let current = select_best_session(
            &guard.sessions,
            preferred_app,
            guard.windows_current_app.as_deref(),
        );
        MediaSnapshot {
            current,
            sessions: guard.sessions.clone(),
        }
    }
}

fn read_session(
    session: &GlobalSystemMediaTransportControlsSession,
    visible_ranks: &[String],
    app_pids: &HashMap<String, u32>,
    app_rects: &HashMap<String, (i32, i32, i32, i32)>,
    anchors: &mut HashMap<String, TimelineAnchor>,
    cover_cache: &mut HashMap<String, Option<CustomColors>>,
) -> MediaInfo {
    let aumid = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let app_name = friendly_app_name(&aumid);

    let z_pos = visible_ranks
        .iter()
        .position(|v| v.eq_ignore_ascii_case(&app_name));
    let (is_visible, z_rank) = match z_pos {
        Some(idx) => (true, idx),
        None => (false, usize::MAX),
    };

    let is_playing = session
        .GetPlaybackInfo()
        .and_then(|pi| pi.PlaybackStatus())
        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let media_props = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.get().ok());
    let (title, artist) = media_props
        .as_ref()
        .map(|props| {
            let t = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
            let a = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
            (t, a)
        })
        .unwrap_or_default();

    let (raw_pos_ms, duration_ms, last_updated_100ns) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let pos = tl
                .Position()
                .map(|t| (t.Duration.max(0) as u64) / 10_000)
                .unwrap_or(0);
            let dur = tl
                .EndTime()
                .map(|t| (t.Duration.max(0) as u64) / 10_000)
                .unwrap_or(0);
            let updated = tl
                .LastUpdatedTime()
                .map(|dt| dt.UniversalTime)
                .unwrap_or(0);
            (pos, dur, updated)
        })
        .unwrap_or((0, 0, 0));

    let anchor_key = app_name.to_lowercase();
    let track_key = format!("{}||{}", artist.trim().to_lowercase(), title.trim().to_lowercase());
    let cover_colors = if !title.trim().is_empty() || !artist.trim().is_empty() {
        if let Some(&cached) = cover_cache.get(&track_key) {
            cached
        } else {
            let extracted = media_props.as_ref().and_then(read_thumbnail_palette);
            if cover_cache.len() > 64 {
                cover_cache.clear();
            }
            cover_cache.insert(track_key.clone(), extracted);
            extracted
        }
    } else {
        None
    };
    let (position_ms, timeline_ts_ms, next_anchor) = resolve_timeline(
        anchors.get(&anchor_key),
        &track_key,
        raw_pos_ms,
        last_updated_100ns,
        is_playing,
        monotonic_ms(),
        now_filetime_100ns(),
    );
    let process_id = app_pids.get(&anchor_key).copied();
    let window_rect = app_rects.get(&anchor_key).copied();
    anchors.insert(anchor_key, next_anchor);

    MediaInfo {
        app_name,
        title,
        artist,
        is_playing,
        is_visible,
        z_rank,
        position_ms,
        duration_ms,
        timeline_ts_ms,
        process_id,
        window_rect,
        cover_colors,
    }
}

fn execute_media_command(cmd: MediaCommand, target_app: Option<&str>) {
    let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return;
    };
    let Ok(manager) = op.get() else {
        return;
    };
    let mut target: Option<GlobalSystemMediaTransportControlsSession> = None;
    if let Some(pref) = target_app.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(list) = manager.GetSessions() {
            for s in list {
                let name = s
                    .SourceAppUserModelId()
                    .map(|id| friendly_app_name(&id.to_string_lossy()))
                    .unwrap_or_default();
                if name.eq_ignore_ascii_case(pref) {
                    target = Some(s);
                    break;
                }
            }
        }
    }
    let Some(session) = target.or_else(|| manager.GetCurrentSession().ok()) else {
        return;
    };
    let _ = match cmd {
        MediaCommand::Prev => session.TrySkipPreviousAsync().and_then(|o| o.get()),
        MediaCommand::PlayPause => session.TryTogglePlayPauseAsync().and_then(|o| o.get()),
        MediaCommand::Next => session.TrySkipNextAsync().and_then(|o| o.get()),
        MediaCommand::Seek(pos_ms) => {
            let ticks = pos_ms.saturating_mul(10_000).min(i64::MAX as u64) as i64;
            session
                .TryChangePlaybackPositionAsync(ticks)
                .and_then(|o| o.get())
        }
    };
}

fn poll_once(
    anchors: &mut HashMap<String, TimelineAnchor>,
    cover_cache: &mut HashMap<String, Option<CustomColors>>,
) -> Option<RawPoll> {
    let scan = collect_window_app_info();

    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .get()
        .ok()?;

    let windows_current_app = manager
        .GetCurrentSession()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|id| friendly_app_name(&id.to_string_lossy()));

    let mut sessions = Vec::new();
    if let Ok(list) = manager.GetSessions() {
        for session in list {
            let info = read_session(
                &session,
                &scan.visible_ranks,
                &scan.app_pids,
                &scan.app_rects,
                anchors,
                cover_cache,
            );
            if !info.app_name.is_empty() || !info.title.is_empty() {
                sessions.push(info);
            }
        }
    }

    if sessions.is_empty() {
        if let Ok(session) = manager.GetCurrentSession() {
            let info = read_session(
                &session,
                &scan.visible_ranks,
                &scan.app_pids,
                &scan.app_rects,
                anchors,
                cover_cache,
            );
            if !info.app_name.is_empty() || !info.title.is_empty() {
                sessions.push(info);
            }
        }
    }

    Some(RawPoll {
        sessions,
        windows_current_app,
    })
}

fn poll_loop(
    shared: Arc<Mutex<RawPoll>>,
    cmd_rx: mpsc::Receiver<(MediaCommand, Option<String>)>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut anchors: HashMap<String, TimelineAnchor> = HashMap::new();
    let mut cover_cache: HashMap<String, Option<CustomColors>> = HashMap::new();
    loop {
        let next = poll_once(&mut anchors, &mut cover_cache).unwrap_or_default();
        if let Ok(mut guard) = shared.lock() {
            *guard = next;
        }
        match cmd_rx.recv_timeout(Duration::from_millis(400)) {
            Ok((cmd, target_app)) => {
                execute_media_command(cmd, target_app.as_deref());
                while let Ok((c2, t2)) = cmd_rx.try_recv() {
                    execute_media_command(c2, t2.as_deref());
                }
                thread::sleep(Duration::from_millis(60));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_app_names_map_known_players() {
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_name("thorium.exe"), "Thorium");
        assert_eq!(friendly_app_name("Chrome._crx_abc"), "Chrome");
        assert_eq!(friendly_app_name("customPlayer.exe"), "CustomPlayer");
    }

    #[test]
    fn select_best_session_prefers_visible_playing_window() {
        let hidden_playing = MediaInfo {
            app_name: "Spotify".to_string(),
            artist: "Bg".to_string(),
            title: "Minimized Song".to_string(),
            is_playing: true,
            is_visible: false,
            z_rank: usize::MAX,
            ..Default::default()
        };
        let visible_paused = MediaInfo {
            app_name: "Chrome".to_string(),
            artist: "Pause".to_string(),
            title: "Paused Video".to_string(),
            is_playing: false,
            is_visible: true,
            z_rank: 0,
            ..Default::default()
        };
        let visible_playing = MediaInfo {
            app_name: "Thorium".to_string(),
            artist: "Live".to_string(),
            title: "Active Stream".to_string(),
            is_playing: true,
            is_visible: true,
            z_rank: 1,
            ..Default::default()
        };

        let sessions = vec![
            hidden_playing.clone(),
            visible_paused.clone(),
            visible_playing.clone(),
        ];

        // Visible + Playing beats both minimized playing and foreground paused
        assert_eq!(
            select_best_session(&sessions, None, Some("Spotify")),
            visible_playing
        );

        // Explicit user override still wins
        assert_eq!(
            select_best_session(&sessions, Some("Spotify"), Some("Thorium")),
            hidden_playing
        );
    }

    #[test]
    fn resolve_timeline_advances_with_valid_last_updated_time() {
        let base_ft = FILETIME_EPOCH_OFFSET_100NS + 1_700_000_000_000_000;
        let now_ft = base_ft + 12_500 * 10_000; // 12.5s elapsed since LastUpdatedTime

        let (pos, ts, _) = resolve_timeline(None, "a||t", 10_000, base_ft, true, 5_000, now_ft);
        assert_eq!(pos, 22_500);
        assert_eq!(ts, 5_000);

        let (paused_pos, paused_ts, _) =
            resolve_timeline(None, "a||t", 10_000, base_ft, false, 5_000, now_ft);
        assert_eq!(paused_pos, 10_000);
        assert_eq!(paused_ts, 5_000);
    }

    #[test]
    fn resolve_timeline_keeps_anchor_when_raw_position_unchanged() {
        let (pos0, ts0, a0) = resolve_timeline(None, "a||t", 0, 0, true, 1_000, 0);
        assert_eq!((pos0, ts0), (0, 1_000));

        // Subsequent 400ms polls with unchanged raw position and invalid LastUpdatedTime
        let (pos1, ts1, a1) = resolve_timeline(Some(&a0), "a||t", 0, 0, true, 1_400, 0);
        assert_eq!((pos1, ts1), (0, 1_000));

        let (pos2, ts2, _) = resolve_timeline(Some(&a1), "a||t", 0, 0, true, 1_800, 0);
        assert_eq!((pos2, ts2), (0, 1_000));

        // Pausing freezes the accumulated elapsed time
        let (p_pos, p_ts, p_anchor) = resolve_timeline(Some(&a1), "a||t", 0, 0, false, 2_200, 0);
        assert_eq!((p_pos, p_ts), (1_200, 2_200));

        // Resuming restarts the monotonic clock from the frozen position
        let (r_pos, r_ts, _) = resolve_timeline(Some(&p_anchor), "a||t", 0, 0, true, 3_000, 0);
        assert_eq!((r_pos, r_ts), (1_200, 3_000));
    }

    #[test]
    fn resolve_timeline_resets_on_seek_and_track_change() {
        let (_, _, a0) = resolve_timeline(None, "a||t1", 5_000, 0, true, 1_000, 0);

        // Seek on the same track
        let (seek_pos, seek_ts, a1) =
            resolve_timeline(Some(&a0), "a||t1", 45_000, 0, true, 2_000, 0);
        assert_eq!((seek_pos, seek_ts), (45_000, 2_000));

        // Track change resets anchor even if raw_pos_ms matches previous track
        let (next_pos, next_ts, _) =
            resolve_timeline(Some(&a1), "a||t2", 45_000, 0, true, 3_000, 0);
        assert_eq!((next_pos, next_ts), (45_000, 3_000));
    }

    #[test]
    fn resolve_timeline_does_not_jump_after_pause_with_stale_last_updated_time() {
        let base_ft = FILETIME_EPOCH_OFFSET_100NS + 1_700_000_000_000_000;
        let (_, _, a0) = resolve_timeline(None, "a||t", 10_000, base_ft, true, 1_000, base_ft);

        // Player paused at 15s (now_mono = 6_000) without updating LastUpdatedTime
        let (p_pos, p_ts, a1) = resolve_timeline(
            Some(&a0),
            "a||t",
            10_000,
            base_ft,
            false,
            6_000,
            base_ft + 5_000 * 10_000,
        );
        assert_eq!((p_pos, p_ts), (15_000, 6_000));

        // Player resumed 20s later (now_mono = 26_000) still with stale LastUpdatedTime
        let (r_pos, r_ts, _) = resolve_timeline(
            Some(&a1),
            "a||t",
            10_000,
            base_ft,
            true,
            26_000,
            base_ft + 25_000 * 10_000,
        );
        assert_eq!((r_pos, r_ts), (15_000, 26_000));
    }

    #[test]
    fn extract_cover_palette_handles_vivid_and_grayscale_images() {
        assert_eq!(extract_cover_palette(&[], 0, 0), None);

        let w = 16u32;
        let h = 16u32;
        let mut vivid = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                if x < 10 && y < 12 {
                    vivid.extend_from_slice(&[240, 50, 120, 255]); // vivid magenta-red
                } else {
                    vivid.extend_from_slice(&[35, 200, 245, 255]); // vivid cyan
                }
            }
        }
        let pal = extract_cover_palette(&vivid, w, h).expect("vivid palette");
        assert_ne!(pal.stop_a, pal.stop_b);
        assert_ne!(pal.stop_b, pal.stop_c);

        let gray: Vec<u8> = [120u8, 120, 120, 255].repeat((w * h) as usize);
        let gray_pal = extract_cover_palette(&gray, w, h).expect("grayscale fallback");
        assert_eq!(gray_pal.stop_b, (203, 213, 225));
    }
}
