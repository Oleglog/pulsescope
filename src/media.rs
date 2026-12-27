use crate::theme::{hsv_to_rgb, rgb_to_hsv, CustomColors, SourceFilter};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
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

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::One,
            Self::One => Self::All,
            Self::All => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Prev,
    PlayPause,
    Next,
    CycleRepeat,
    Seek(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    pub app_name: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub repeat_mode: RepeatMode,
    pub repeat_is_local: bool,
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
            repeat_mode: RepeatMode::Off,
            repeat_is_local: false,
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

    #[allow(dead_code)]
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

    /// Header-friendly display string that leads with the track title so long app names never bury it.
    pub fn format_header_display(&self) -> String {
        let track = match (self.title.trim(), self.artist.trim()) {
            ("", "") => String::new(),
            (t, "") => t.to_string(),
            ("", a) => a.to_string(),
            (t, a) => format!("{t} — {a}"),
        };
        let app = self.app_name.trim();
        match (track.as_str(), app) {
            ("", "") => String::new(),
            ("", a) => a.to_string(),
            (t, "") => t.to_string(),
            (t, a) => format!("{t} · {a}"),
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
        ("yandex music", "Яндекс Музыка"),
        ("youtube music", "YouTube Music"),
        ("youtubemusic", "YouTube Music"),
        ("pear desktop", "YouTube Music"),
        ("liner", "Liner"),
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
        ("potplayer", "PotPlayer"),
        ("mpc-hc", "MPC-HC"),
        ("mpv", "mpv"),
        ("foobar2000", "foobar2000"),
        ("aimp", "AIMP"),
        ("zune", "Media Player"),
        ("wmplayer", "Windows Media Player"),
        ("musicbee", "MusicBee"),
        ("itunes", "iTunes"),
        ("applemusic", "Apple Music"),
        ("vk", "VK Музыка"),
        ("zvuk", "Звук"),
        ("tidal", "Tidal"),
        ("deezer", "Deezer"),
        ("qobuz", "Qobuz"),
        ("soundcloud", "SoundCloud"),
        ("winamp", "Winamp"),
        ("dopamine", "Dopamine"),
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

pub(crate) fn process_friendly_app(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok != 0 && len > 0 {
            let exe_path = String::from_utf16_lossy(&buf[..len as usize]);
            let app = friendly_app_name(&exe_path);
            if !app.is_empty() {
                return Some(app);
            }
        }
    }
    None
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
    if let Some(app) = process_friendly_app(pid) {
        if !app.eq_ignore_ascii_case("pulsescope") {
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

pub fn is_music_player(app_name: &str) -> bool {
    matches!(
        app_name.trim().to_lowercase().as_str(),
        "spotify"
            | "яндекс музыка"
            | "youtube music"
            | "liner"
            | "apple music"
            | "itunes"
            | "foobar2000"
            | "aimp"
            | "musicbee"
            | "vk музыка"
            | "звук"
            | "tidal"
            | "deezer"
            | "qobuz"
            | "soundcloud"
            | "winamp"
            | "dopamine"
            | "media player"
            | "windows media player"
    )
}

pub fn select_best_session(
    sessions: &[MediaInfo],
    preferred_app: Option<&str>,
    current_app: Option<&str>,
    source_filter: SourceFilter,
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

    let allowed = |s: &MediaInfo| -> bool {
        match source_filter {
            SourceFilter::Auto => true,
            SourceFilter::MusicOnly => is_music_player(&s.app_name),
            SourceFilter::VideoOnly => !is_music_player(&s.app_name),
        }
    };

    // 1. Actively playing dedicated music players ALWAYS beat browsers/video apps (when allowed)
    if source_filter != SourceFilter::VideoOnly {
        if let Some(best) = sessions
            .iter()
            .filter(|s| allowed(s) && s.is_playing && is_music_player(&s.app_name) && s.is_visible && !s.title.trim().is_empty())
            .min_by_key(|s| s.z_rank)
        {
            return best.clone();
        }
        if let Some(cur) = current_app {
            if let Some(best) = sessions.iter().find(|s| {
                allowed(s)
                    && s.is_playing
                    && is_music_player(&s.app_name)
                    && !s.title.trim().is_empty()
                    && s.app_name.eq_ignore_ascii_case(cur)
            }) {
                return best.clone();
            }
        }
        if let Some(best) = sessions
            .iter()
            .find(|s| allowed(s) && s.is_playing && is_music_player(&s.app_name) && !s.title.trim().is_empty())
        {
            return best.clone();
        }
        if let Some(best) = sessions
            .iter()
            .find(|s| allowed(s) && s.is_playing && is_music_player(&s.app_name))
        {
            return best.clone();
        }
    }

    // 2. Fallback to any other allowed actively playing source
    if let Some(best) = sessions
        .iter()
        .filter(|s| allowed(s) && s.is_playing && s.is_visible && !s.title.trim().is_empty())
        .min_by_key(|s| s.z_rank)
    {
        return best.clone();
    }
    if let Some(cur) = current_app {
        if let Some(best) = sessions.iter().find(|s| {
            allowed(s)
                && s.is_playing
                && !s.title.trim().is_empty()
                && s.app_name.eq_ignore_ascii_case(cur)
        }) {
            return best.clone();
        }
    }
    if let Some(best) = sessions
        .iter()
        .find(|s| allowed(s) && s.is_playing && !s.title.trim().is_empty())
    {
        return best.clone();
    }
    if let Some(best) = sessions.iter().find(|s| allowed(s) && s.is_playing) {
        return best.clone();
    }

    // 3. Nothing is playing: prefer paused music player with a track, then visible paused app
    if source_filter != SourceFilter::VideoOnly {
        if let Some(best) = sessions
            .iter()
            .filter(|s| allowed(s) && is_music_player(&s.app_name) && !s.title.trim().is_empty())
            .min_by_key(|s| (!s.is_visible, s.z_rank))
        {
            return best.clone();
        }
    }
    if let Some(best) = sessions
        .iter()
        .filter(|s| allowed(s) && s.is_visible && !s.title.trim().is_empty())
        .min_by_key(|s| s.z_rank)
    {
        return best.clone();
    }

    // 4. Windows current session or first allowed session with a title
    if let Some(cur) = current_app {
        if let Some(best) = sessions
            .iter()
            .find(|s| allowed(s) && s.app_name.eq_ignore_ascii_case(cur) && !s.title.trim().is_empty())
        {
            return best.clone();
        }
    }

    sessions
        .iter()
        .find(|s| allowed(s) && !s.title.trim().is_empty())
        .or_else(|| sessions.iter().find(|s| allowed(s)))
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

    const BINS: usize = 36;
    let mut buckets = [Bucket::default(); BINS];
    let step_x = (wu / 64).max(1);
    let step_y = (hu / 64).max(1);

    let mut total_pixels = 0.0f32;
    let mut chrom_weight = 0.0f32;
    let mut gray_lum_sum = 0.0f32;
    let mut gray_wt_sum = 0.0f32;

    let cx = (wu as f32 - 1.0) * 0.5;
    let cy = (hu as f32 - 1.0) * 0.5;
    let inv_rx = if cx > 0.5 { 1.0 / cx } else { 0.0 };
    let inv_ry = if cy > 0.5 { 1.0 / cy } else { 0.0 };

    let mut y = 0usize;
    while y < hu {
        let ny = if inv_ry > 0.0 { (y as f32 - cy) * inv_ry } else { 0.0 };
        let row = y * wu * 4;
        let mut x = 0usize;
        while x < wu {
            let nx = if inv_rx > 0.0 { (x as f32 - cx) * inv_rx } else { 0.0 };
            let idx = row + x * 4;
            let a = rgba[idx + 3];
            if a >= 128 {
                let r = rgba[idx];
                let g = rgba[idx + 1];
                let b = rgba[idx + 2];
                let (hue, sat, val) = rgb_to_hsv((r, g, b));
                // Gently favor core artwork over white/black letterboxing edges
                let r2 = (nx * nx + ny * ny).min(2.0);
                let center_wt = 1.0 - 0.16 * r2;
                total_pixels += center_wt;

                let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0;
                gray_lum_sum += lum * center_wt;
                gray_wt_sum += center_wt;

                let near_pure_white = val > 0.97 && sat < 0.08;
                if val >= 0.10 && sat >= 0.10 && !near_pure_white {
                    // Balanced weight: large dominant areas beat tiny neon specks,
                    // while vivid accents still register cleanly.
                    let wt = (0.35 + 0.65 * sat.powf(0.85))
                        * (0.30 + 0.70 * val.powf(0.65))
                        * center_wt;
                    let bi = ((hue / (360.0 / BINS as f32)).floor() as usize).min(BINS - 1);
                    let rad = hue.to_radians();
                    let bk = &mut buckets[bi];
                    bk.weight += wt;
                    bk.sin_sum += rad.sin() * wt;
                    bk.cos_sum += rad.cos() * wt;
                    bk.sat_sum += sat * wt;
                    bk.val_sum += val * wt;
                    chrom_weight += wt;
                }
            }
            x += step_x;
        }
        y += step_y;
    }

    if total_pixels <= 0.0 {
        return None;
    }

    // Honest neutral fallback for black-and-white / monochrome covers
    if chrom_weight < total_pixels * 0.03 {
        let avg = (gray_lum_sum / gray_wt_sum.max(1e-4)).clamp(0.18, 0.85);
        let lo = ((avg * 0.72).clamp(0.26, 0.62) * 255.0).round() as u8;
        let mid = ((avg.max(0.56)).clamp(0.56, 0.82) * 255.0).round() as u8;
        let hi = ((avg.max(0.72) + 0.16).clamp(0.78, 0.96) * 255.0).round() as u8;
        return Some(CustomColors {
            stop_a: (lo, lo, lo.saturating_add(4)),
            stop_b: (mid, mid, mid.saturating_add(4)),
            stop_c: (hi, hi, hi),
        });
    }

    // Merge immediate neighboring bins into smoothed hue clusters (triangular 3-bin kernel)
    let mut ranked: Vec<(f32, f32, f32, f32)> = Vec::new();
    for i in 0..BINS {
        let prev = buckets[(i + BINS - 1) % BINS];
        let cur = buckets[i];
        let next = buckets[(i + 1) % BINS];
        let sw = prev.weight * 0.35 + cur.weight + next.weight * 0.35;
        if sw <= 0.02 || cur.weight <= 0.01 {
            continue;
        }
        let sin_s = prev.sin_sum * 0.35 + cur.sin_sum + next.sin_sum * 0.35;
        let cos_s = prev.cos_sum * 0.35 + cur.cos_sum + next.cos_sum * 0.35;
        let sat_s = prev.sat_sum * 0.35 + cur.sat_sum + next.sat_sum * 0.35;
        let val_s = prev.val_sum * 0.35 + cur.val_sum + next.val_sum * 0.35;
        let hue = sin_s.atan2(cos_s).to_degrees().rem_euclid(360.0);
        // Preserve authentic saturation/mood without forcing pastel/muted covers into neon
        let sat = (sat_s / sw).clamp(0.28, 0.92);
        let val = (val_s / sw).clamp(0.62, 0.96);
        ranked.push((sw, hue, sat, val));
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));

    let &(top_w, h_b, s_b, v_b) = ranked.first()?;

    let hue_dist = |a: f32, b: f32| -> f32 {
        let d = (a - b).abs().rem_euclid(360.0);
        d.min(360.0 - d)
    };

    // Only accept secondary hues that carry real visual weight (>= 10% of dominant cluster)
    let min_sec = top_w * 0.10;
    let sec_a = ranked
        .iter()
        .skip(1)
        .find(|&&(w, h, _, _)| w >= min_sec && hue_dist(h, h_b) >= 26.0)
        .map(|&(_, h, s, v)| (h, s, v));

    let (h_a, s_a, v_a) = sec_a.unwrap_or_else(|| {
        // Monochromatic artwork: derive deeper tonal anchor of the same hue
        (h_b, (s_b * 1.05).clamp(0.32, 0.92), (v_b * 0.66).clamp(0.42, 0.78))
    });

    let sec_c = ranked
        .iter()
        .skip(1)
        .find(|&&(w, h, _, _)| {
            w >= min_sec && hue_dist(h, h_b) >= 26.0 && hue_dist(h, h_a) >= 26.0
        })
        .map(|&(_, h, s, v)| (h, s, v));

    let (h_c, s_c, v_c) = sec_c.unwrap_or_else(|| {
        if sec_a.is_some() {
            // Two distinct cover colors: bridge into a bright highlight tint of the primary
            (h_b, (s_b * 0.72).clamp(0.22, 0.80), (v_b * 1.12).clamp(0.80, 0.98))
        } else {
            // Single-hue cover: derive airy highlight tonal stop of the same hue
            (h_b, (s_b * 0.65).clamp(0.18, 0.74), (v_b * 1.18).clamp(0.82, 0.98))
        }
    });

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

type PendingNativeRepeat = Arc<Mutex<Option<(String, RepeatMode, Instant)>>>;

pub struct MediaMonitor {
    raw: Arc<Mutex<RawPoll>>,
    local_repeat: Arc<Mutex<Option<String>>>,
    poll_rev: Arc<AtomicU64>,
    fast_poll: Arc<AtomicBool>,
    cmd_tx: mpsc::Sender<(MediaCommand, Option<String>)>,
}

impl MediaMonitor {
    pub fn start() -> Self {
        let raw = Arc::new(Mutex::new(RawPoll::default()));
        let local_repeat = Arc::new(Mutex::new(None));
        let poll_rev = Arc::new(AtomicU64::new(0));
        let fast_poll = Arc::new(AtomicBool::new(true));
        let pending_native_repeat: PendingNativeRepeat = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&raw);
        let shared_rep = Arc::clone(&local_repeat);
        let shared_rev = Arc::clone(&poll_rev);
        let shared_fast = Arc::clone(&fast_poll);
        let (cmd_tx, cmd_rx) = mpsc::channel();

        let _ = thread::Builder::new()
            .name("pulsescope-smtc".to_string())
            .spawn(move || {
                poll_loop(
                    shared,
                    shared_rep,
                    pending_native_repeat,
                    shared_rev,
                    shared_fast,
                    cmd_rx,
                )
            });

        Self {
            raw,
            local_repeat,
            poll_rev,
            fast_poll,
            cmd_tx,
        }
    }

    pub fn set_active(&self, active: bool) {
        self.fast_poll.store(active, Ordering::Relaxed);
    }

    pub fn poll_rev(&self) -> u64 {
        self.poll_rev.load(Ordering::Acquire)
    }

    pub fn send_command(&self, cmd: MediaCommand, target_app: Option<String>) {
        let _ = self.cmd_tx.send((cmd, target_app));
    }

    pub fn snapshot_if_changed(
        &self,
        last_rev: &mut u64,
        force: bool,
        preferred_app: Option<&str>,
        source_filter: SourceFilter,
    ) -> Option<MediaSnapshot> {
        let rev = self.poll_rev();
        if !force && rev == *last_rev {
            return None;
        }
        *last_rev = rev;
        Some(self.snapshot(preferred_app, source_filter))
    }

    pub fn snapshot(&self, preferred_app: Option<&str>, source_filter: SourceFilter) -> MediaSnapshot {
        let Ok(guard) = self.raw.lock() else {
            return MediaSnapshot::default();
        };
        let mut current = select_best_session(
            &guard.sessions,
            preferred_app,
            guard.windows_current_app.as_deref(),
            source_filter,
        );
        if is_music_player(&current.app_name) {
            if let Ok(rep_guard) = self.local_repeat.lock() {
                if rep_guard
                    .as_deref()
                    .is_some_and(|app| app.eq_ignore_ascii_case(&current.app_name))
                {
                    current.repeat_mode = RepeatMode::One;
                    current.repeat_is_local = true;
                }
            }
        } else {
            current.repeat_mode = RepeatMode::Off;
            current.repeat_is_local = false;
        }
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
    cover_cache: &mut HashMap<String, (Option<CustomColors>, u8)>,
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

    let (is_playing, repeat_mode) = session
        .GetPlaybackInfo()
        .ok()
        .map(|pi| {
            let playing = pi
                .PlaybackStatus()
                .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);
            let rep = pi
                .AutoRepeatMode()
                .and_then(|r| r.Value())
                .map(|m| match m {
                    MediaPlaybackAutoRepeatMode::List => RepeatMode::All,
                    MediaPlaybackAutoRepeatMode::Track => RepeatMode::One,
                    _ => RepeatMode::Off,
                })
                .unwrap_or(RepeatMode::Off);
            (playing, rep)
        })
        .unwrap_or((false, RepeatMode::Off));

    let media_props = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.get().ok());
    let (title, artist) = media_props
        .as_ref()
        .map(|props| {
            let t = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
            let mut a = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
            if a.trim().is_empty() {
                a = props.AlbumArtist().map(|s| s.to_string_lossy()).unwrap_or_default();
            }
            (t, a)
        })
        .unwrap_or_default();

    let (raw_pos_ms, duration_ms, last_updated_100ns) = session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let start_100ns = tl.StartTime().map(|t| t.Duration.max(0)).unwrap_or(0);
            let pos_100ns = tl.Position().map(|t| t.Duration.max(0)).unwrap_or(0);
            let end_100ns = tl.EndTime().map(|t| t.Duration.max(0)).unwrap_or(0);
            let (pos, dur) = if start_100ns > 0 && end_100ns >= start_100ns {
                (
                    (pos_100ns.saturating_sub(start_100ns) as u64) / 10_000,
                    ((end_100ns - start_100ns) as u64) / 10_000,
                )
            } else {
                ((pos_100ns as u64) / 10_000, (end_100ns as u64) / 10_000)
            };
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
        let cache_entry = cover_cache.get(&track_key).copied();
        match cache_entry {
            Some((Some(cols), _)) => Some(cols),
            Some((None, tries)) if tries >= 10 => None,
            prev => {
                let extracted = media_props.as_ref().and_then(read_thumbnail_palette);
                if cover_cache.len() > 64 {
                    cover_cache.clear();
                }
                let next_tries = prev.map(|(_, t)| t.saturating_add(1)).unwrap_or(1);
                cover_cache.insert(track_key.clone(), (extracted, next_tries));
                extracted
            }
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
        repeat_mode,
        repeat_is_local: false,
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

fn execute_media_command(
    cmd: MediaCommand,
    target_app: Option<&str>,
    local_repeat: &Arc<Mutex<Option<String>>>,
    pending_native: &PendingNativeRepeat,
) {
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
    let sess_app = session
        .SourceAppUserModelId()
        .map(|id| friendly_app_name(&id.to_string_lossy()))
        .unwrap_or_default();
    match cmd {
        MediaCommand::Prev => {
            let _ = session.TrySkipPreviousAsync().and_then(|o| o.get());
        }
        MediaCommand::PlayPause => {
            let _ = session.TryTogglePlayPauseAsync().and_then(|o| o.get());
        }
        MediaCommand::Next => {
            let _ = session.TrySkipNextAsync().and_then(|o| o.get());
        }
        MediaCommand::CycleRepeat => {
            if !is_music_player(&sess_app) {
                if let Ok(mut g) = local_repeat.lock() {
                    *g = None;
                }
                if let Ok(mut p) = pending_native.lock() {
                    *p = None;
                }
                return;
            }
            // Try native SMTC repeat first (Off -> Track -> List -> Off); fall back to local Repeat-One
            let (native_ok, cur_native) = session
                .GetPlaybackInfo()
                .ok()
                .map(|pi| {
                    let enabled = pi
                        .Controls()
                        .and_then(|c| c.IsRepeatEnabled())
                        .unwrap_or(false);
                    let cur = pi
                        .AutoRepeatMode()
                        .and_then(|r| r.Value())
                        .map(|m| match m {
                            MediaPlaybackAutoRepeatMode::Track => RepeatMode::One,
                            MediaPlaybackAutoRepeatMode::List => RepeatMode::All,
                            _ => RepeatMode::Off,
                        })
                        .unwrap_or(RepeatMode::Off);
                    (enabled, cur)
                })
                .unwrap_or((false, RepeatMode::Off));

            let local_on = local_repeat
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .is_some_and(|a| a.eq_ignore_ascii_case(&sess_app));

            if native_ok && !local_on {
                let target_rep = cur_native.next();
                let next_mode = match target_rep {
                    RepeatMode::One => MediaPlaybackAutoRepeatMode::Track,
                    RepeatMode::All => MediaPlaybackAutoRepeatMode::List,
                    RepeatMode::Off => MediaPlaybackAutoRepeatMode::None,
                };
                let applied = session
                    .TryChangeAutoRepeatModeAsync(next_mode)
                    .and_then(|o| o.get())
                    .unwrap_or(false);
                if applied {
                    if let Ok(mut g) = local_repeat.lock() {
                        *g = None;
                    }
                    // Verify on subsequent polls in case the player returned true as a silent no-op
                    if let Ok(mut p) = pending_native.lock() {
                        *p = Some((sess_app, target_rep, Instant::now()));
                    }
                    return;
                }
                // Some players report IsRepeatEnabled=true yet reject List; retry None
                if next_mode == MediaPlaybackAutoRepeatMode::List
                    && session
                        .TryChangeAutoRepeatModeAsync(MediaPlaybackAutoRepeatMode::None)
                        .and_then(|o| o.get())
                        .unwrap_or(false)
                {
                    if let Ok(mut g) = local_repeat.lock() {
                        *g = None;
                    }
                    if let Ok(mut p) = pending_native.lock() {
                        *p = Some((sess_app, RepeatMode::Off, Instant::now()));
                    }
                    return;
                }
            }

            if let Ok(mut p) = pending_native.lock() {
                *p = None;
            }
            if let Ok(mut g) = local_repeat.lock() {
                if local_on {
                    *g = None;
                } else {
                    *g = Some(sess_app);
                }
            }
        }
        MediaCommand::Seek(pos_ms) => {
            let ticks = pos_ms.saturating_mul(10_000).min(i64::MAX as u64) as i64;
            let _ = session
                .TryChangePlaybackPositionAsync(ticks)
                .and_then(|o| o.get());
        }
    }
}

fn poll_once(
    cached_mgr: &mut Option<GlobalSystemMediaTransportControlsSessionManager>,
    anchors: &mut HashMap<String, TimelineAnchor>,
    cover_cache: &mut HashMap<String, (Option<CustomColors>, u8)>,
) -> Option<RawPoll> {
    let scan = collect_window_app_info();

    if cached_mgr.is_none() {
        *cached_mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok());
    }
    let manager = cached_mgr.as_ref()?;

    let current_res = manager.GetCurrentSession();
    let sessions_res = manager.GetSessions();
    if current_res.is_err() && sessions_res.is_err() {
        *cached_mgr = None;
        return None;
    }

    let windows_current_app = current_res
        .as_ref()
        .ok()
        .and_then(|s| s.SourceAppUserModelId().ok())
        .map(|id| friendly_app_name(&id.to_string_lossy()));

    let mut sessions = Vec::new();
    if let Ok(list) = sessions_res {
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
        if let Ok(session) = current_res {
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

fn reconcile_pending_native_repeat(
    sessions: &[MediaInfo],
    local_repeat: &Arc<Mutex<Option<String>>>,
    pending_native: &PendingNativeRepeat,
) {
    let check = {
        let Ok(guard) = pending_native.lock() else {
            return;
        };
        guard.clone()
    };
    let Some((app, expected, sent_at)) = check else {
        return;
    };
    if let Some(sess) = sessions
        .iter()
        .find(|s| s.app_name.eq_ignore_ascii_case(&app))
    {
        if sess.repeat_mode == expected {
            if let Ok(mut p) = pending_native.lock() {
                *p = None;
            }
            return;
        }
    }
    if sent_at.elapsed() >= Duration::from_millis(1200) {
        if let Ok(mut p) = pending_native.lock() {
            *p = None;
        }
        if expected != RepeatMode::Off {
            if let Ok(mut g) = local_repeat.lock() {
                *g = Some(app);
            }
        }
    }
}

fn poll_loop(
    shared: Arc<Mutex<RawPoll>>,
    local_repeat: Arc<Mutex<Option<String>>>,
    pending_native: PendingNativeRepeat,
    poll_rev: Arc<AtomicU64>,
    fast_poll: Arc<AtomicBool>,
    cmd_rx: mpsc::Receiver<(MediaCommand, Option<String>)>,
) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let mut cached_mgr: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut anchors: HashMap<String, TimelineAnchor> = HashMap::new();
    let mut cover_cache: HashMap<String, (Option<CustomColors>, u8)> = HashMap::new();
    loop {
        let next = poll_once(&mut cached_mgr, &mut anchors, &mut cover_cache).unwrap_or_default();
        reconcile_pending_native_repeat(&next.sessions, &local_repeat, &pending_native);
        if let Ok(mut guard) = shared.lock() {
            *guard = next;
        }
        poll_rev.fetch_add(1, Ordering::Release);
        let timeout_ms = if fast_poll.load(Ordering::Relaxed) {
            750
        } else {
            2_000
        };
        match cmd_rx.recv_timeout(Duration::from_millis(timeout_ms)) {
            Ok((cmd, target_app)) => {
                execute_media_command(cmd, target_app.as_deref(), &local_repeat, &pending_native);
                while let Ok((c2, t2)) = cmd_rx.try_recv() {
                    execute_media_command(c2, t2.as_deref(), &local_repeat, &pending_native);
                }
                poll_rev.fetch_add(1, Ordering::Release);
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
    fn repeat_mode_cycles_cleanly() {
        assert_eq!(RepeatMode::Off.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::Off);
    }

    #[test]
    fn friendly_app_names_map_known_players() {
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_name("Yandex Music.exe"), "Яндекс Музыка");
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

        // Minimized playing music player ALWAYS beats visible playing browser in Auto mode
        assert_eq!(
            select_best_session(&sessions, None, Some("Thorium"), SourceFilter::Auto),
            hidden_playing
        );

        // MusicOnly excludes browsers completely; VideoOnly excludes music players completely
        assert_eq!(
            select_best_session(&sessions, None, Some("Thorium"), SourceFilter::MusicOnly),
            hidden_playing
        );
        assert_eq!(
            select_best_session(&sessions, None, Some("Spotify"), SourceFilter::VideoOnly),
            visible_playing
        );
        assert_eq!(
            select_best_session(std::slice::from_ref(&hidden_playing), None, None, SourceFilter::VideoOnly),
            MediaInfo::default()
        );
        assert_eq!(
            select_best_session(std::slice::from_ref(&visible_playing), None, None, SourceFilter::MusicOnly),
            MediaInfo::default()
        );

        // When music player is paused, actively playing browser takes over in Auto
        let mut paused_spotify = hidden_playing.clone();
        paused_spotify.is_playing = false;
        let fallback_sessions = vec![paused_spotify.clone(), visible_paused.clone(), visible_playing.clone()];
        assert_eq!(
            select_best_session(&fallback_sessions, None, Some("Spotify"), SourceFilter::Auto),
            visible_playing
        );

        // When both are paused, music player beats browser in Auto
        let both_paused = vec![paused_spotify.clone(), visible_paused];
        assert_eq!(
            select_best_session(&both_paused, None, Some("Chrome"), SourceFilter::Auto),
            paused_spotify
        );

        // Explicit user override still wins even when paused
        assert_eq!(
            select_best_session(&fallback_sessions, Some("Spotify"), Some("Thorium"), SourceFilter::Auto),
            paused_spotify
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
        let is_neutral = |c: (u8, u8, u8)| {
            (c.0 as i32 - c.1 as i32).abs() <= 6 && (c.1 as i32 - c.2 as i32).abs() <= 6
        };
        assert!(is_neutral(gray_pal.stop_a));
        assert!(is_neutral(gray_pal.stop_b));
        assert!(is_neutral(gray_pal.stop_c));

        // Dominant deep red cover with a tiny green sticker keeps red as primary stop_b
        let mut red_dom = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                if x == 0 && y == 0 {
                    red_dom.extend_from_slice(&[0, 255, 40, 255]);
                } else {
                    red_dom.extend_from_slice(&[190, 42, 48, 255]);
                }
            }
        }
        let red_pal = extract_cover_palette(&red_dom, w, h).expect("red dominant");
        assert!(red_pal.stop_b.0 > red_pal.stop_b.1 + 60);
        assert!(red_pal.stop_b.0 > red_pal.stop_b.2 + 50);
    }
}
