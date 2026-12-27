use crate::media::RepeatMode;
use crate::theme::SourceFilter;
use crate::volume::{clamp_volume, step_volume};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const BRIDGE_PORT: u16 = 47321;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024;
const MAX_CONCURRENT_CONNS: usize = 16;
const STALE_TAB_TTL: Duration = Duration::from_millis(2_500);
const CMD_OPTIMISTIC_HOLD: Duration = Duration::from_millis(450);

static BRIDGE_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static ACTIVE_CONNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static BRIDGE_TOKEN: std::sync::OnceLock<Mutex<String>> = std::sync::OnceLock::new();

fn token_cell() -> &'static Mutex<String> {
    BRIDGE_TOKEN.get_or_init(|| Mutex::new(String::new()))
}

pub fn set_enabled(enabled: bool) {
    BRIDGE_ENABLED.store(enabled, std::sync::atomic::Ordering::Release);
}

pub fn is_enabled() -> bool {
    BRIDGE_ENABLED.load(std::sync::atomic::Ordering::Acquire)
}

pub fn set_token(token: &str) {
    if let Ok(mut g) = token_cell().lock() {
        *g = token.trim().to_string();
    }
}

fn current_token() -> String {
    token_cell().lock().map(|g| g.clone()).unwrap_or_default()
}

struct ConnGuard;

impl ConnGuard {
    fn try_acquire() -> Option<Self> {
        let mut cur = ACTIVE_CONNS.load(std::sync::atomic::Ordering::Relaxed);
        loop {
            if cur >= MAX_CONCURRENT_CONNS {
                return None;
            }
            match ACTIVE_CONNS.compare_exchange_weak(
                cur,
                cur + 1,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self),
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        ACTIVE_CONNS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

fn const_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn host_allowed(host: Option<&str>) -> bool {
    match host.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(h) => {
            let low = h.to_ascii_lowercase();
            low == format!("127.0.0.1:{BRIDGE_PORT}")
                || low == format!("localhost:{BRIDGE_PORT}")
                || low == format!("[::1]:{BRIDGE_PORT}")
        }
    }
}

fn content_type_is_json(ct: Option<&str>) -> bool {
    ct.map(str::trim)
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("application/json"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct BridgeSnapshot {
    pub tab_id: String,
    pub site: String,
    pub title: String,
    pub volume: f32,
    pub muted: bool,
    pub is_playing: bool,
    pub can_repeat: bool,
    pub repeat_mode: RepeatMode,
    pub volume_mode: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BridgeCommand {
    pub seq: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set_volume: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set_muted: Option<bool>,
    #[serde(default)]
    pub toggle_repeat: bool,
}

#[derive(Debug, Deserialize)]
struct SyncRequest {
    tab_id: String,
    #[serde(default)]
    site: String,
    #[serde(default)]
    host: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    volume: f32,
    #[serde(default)]
    muted: bool,
    #[serde(default)]
    is_playing: bool,
    #[serde(default)]
    can_repeat: bool,
    #[serde(default)]
    repeat_mode: String,
    #[serde(default)]
    volume_mode: String,
    #[serde(default)]
    ack_seq: u64,
}

#[derive(Debug, Serialize)]
struct SyncResponse {
    ok: bool,
    command: Option<BridgeCommand>,
}

struct TabRecord {
    tab_id: String,
    site: String,
    host: String,
    title: String,
    volume: f32,
    muted: bool,
    is_playing: bool,
    can_repeat: bool,
    repeat_mode: RepeatMode,
    volume_mode: String,
    updated_at: Instant,
    last_cmd_at: Option<Instant>,
}

struct BridgeInner {
    tabs: HashMap<String, TabRecord>,
    pending: HashMap<String, BridgeCommand>,
    next_seq: u64,
}

impl BridgeInner {
    fn new() -> Self {
        Self {
            tabs: HashMap::new(),
            pending: HashMap::new(),
            next_seq: 1,
        }
    }

    fn prune_stale(&mut self) {
        self.tabs
            .retain(|_, t| t.updated_at.elapsed() <= Duration::from_secs(12));
        self.pending.retain(|id, _| self.tabs.contains_key(id));
    }

    fn select_tab(
        &self,
        media_app: &str,
        media_title: &str,
        source_filter: SourceFilter,
    ) -> Option<BridgeSnapshot> {
        let tab_allowed = |t: &TabRecord| -> bool {
            match source_filter {
                SourceFilter::Auto => true,
                SourceFilter::MusicOnly => is_music_host(&t.host),
                SourceFilter::VideoOnly => !is_music_host(&t.host),
            }
        };
        let is_browser = is_browser_app(media_app);
        let no_media = media_app.trim().is_empty();
        if !is_browser && !no_media {
            // Do not hijack a desktop music player with an unrelated browser tab
            return self
                .tabs
                .values()
                .filter(|t| t.updated_at.elapsed() <= STALE_TAB_TTL && t.is_playing && tab_allowed(t))
                .filter(|t| titles_match(&t.title, media_title))
                .max_by_key(|t| t.updated_at)
                .map(record_to_snapshot);
        }

        let fresh: Vec<&TabRecord> = self
            .tabs
            .values()
            .filter(|t| t.updated_at.elapsed() <= STALE_TAB_TTL && tab_allowed(t))
            .collect();
        if fresh.is_empty() {
            return None;
        }

        let matched_playing = fresh
            .iter()
            .copied()
            .filter(|t| t.is_playing && titles_match(&t.title, media_title))
            .max_by_key(|t| t.updated_at);
        if let Some(t) = matched_playing {
            return Some(record_to_snapshot(t));
        }

        let any_playing = fresh
            .iter()
            .copied()
            .filter(|t| t.is_playing)
            .max_by_key(|t| t.updated_at);
        if let Some(t) = any_playing {
            return Some(record_to_snapshot(t));
        }

        let matched_paused = fresh
            .iter()
            .copied()
            .filter(|t| titles_match(&t.title, media_title))
            .max_by_key(|t| t.updated_at);
        if let Some(t) = matched_paused {
            return Some(record_to_snapshot(t));
        }

        fresh
            .iter()
            .copied()
            .max_by_key(|t| t.updated_at)
            .map(record_to_snapshot)
    }

    fn apply_sync(&mut self, req: SyncRequest) -> Option<BridgeCommand> {
        self.prune_stale();
        let tab_id = req.tab_id.trim().to_string();
        if tab_id.is_empty() || tab_id.len() > 128 {
            return None;
        }
        let parsed_rep = parse_repeat_mode(&req.repeat_mode);
        let now = Instant::now();
        let hold_active = self
            .tabs
            .get(&tab_id)
            .and_then(|t| t.last_cmd_at)
            .is_some_and(|t| t.elapsed() < CMD_OPTIMISTIC_HOLD);

        let entry = self.tabs.entry(tab_id.clone()).or_insert_with(|| TabRecord {
            tab_id: tab_id.clone(),
            site: String::new(),
            host: String::new(),
            title: String::new(),
            volume: clamp_volume(req.volume),
            muted: req.muted,
            is_playing: req.is_playing,
            can_repeat: req.can_repeat,
            repeat_mode: parsed_rep,
            volume_mode: String::new(),
            updated_at: now,
            last_cmd_at: None,
        });
        entry.site = clean_field(&req.site, 64);
        entry.host = clean_field(&req.host, 128);
        entry.title = clean_field(&req.title, 256);
        entry.is_playing = req.is_playing;
        entry.can_repeat = req.can_repeat;
        entry.volume_mode = clean_field(&req.volume_mode, 32);
        entry.updated_at = now;
        if !hold_active {
            entry.volume = clamp_volume(req.volume);
            entry.muted = req.muted;
            entry.repeat_mode = parsed_rep;
        }

        if let Some(cmd) = self.pending.get(&tab_id) {
            if req.ack_seq >= cmd.seq {
                self.pending.remove(&tab_id);
                return None;
            }
            return Some(cmd.clone());
        }
        None
    }

    fn enqueue_volume(&mut self, tab_id: &str, level: f32, muted: bool) -> (f32, bool) {
        let c = clamp_volume(level);
        if let Some(tab) = self.tabs.get_mut(tab_id) {
            tab.volume = c;
            tab.muted = muted;
            tab.last_cmd_at = Some(Instant::now());
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        let entry = self
            .pending
            .entry(tab_id.to_string())
            .or_insert(BridgeCommand {
                seq,
                set_volume: None,
                set_muted: None,
                toggle_repeat: false,
            });
        entry.seq = seq;
        entry.set_volume = Some(c);
        entry.set_muted = Some(muted);
        (c, muted)
    }

    fn enqueue_mute_toggle(&mut self, tab_id: &str) -> Option<(f32, bool)> {
        let (vol, next_m) = {
            let tab = self.tabs.get_mut(tab_id)?;
            tab.muted = !tab.muted;
            tab.last_cmd_at = Some(Instant::now());
            (tab.volume, tab.muted)
        };
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        let entry = self
            .pending
            .entry(tab_id.to_string())
            .or_insert(BridgeCommand {
                seq,
                set_volume: None,
                set_muted: None,
                toggle_repeat: false,
            });
        entry.seq = seq;
        entry.set_muted = Some(next_m);
        Some((vol, next_m))
    }

    fn enqueue_toggle_repeat(&mut self, tab_id: &str) -> bool {
        let Some(tab) = self.tabs.get_mut(tab_id) else {
            return false;
        };
        if !tab.can_repeat {
            return false;
        }
        tab.repeat_mode = tab.repeat_mode.next();
        tab.last_cmd_at = Some(Instant::now());
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1).max(1);
        let entry = self
            .pending
            .entry(tab_id.to_string())
            .or_insert(BridgeCommand {
                seq,
                set_volume: None,
                set_muted: None,
                toggle_repeat: false,
            });
        entry.seq = seq;
        entry.toggle_repeat = true;
        true
    }
}

pub struct MediaBridge {
    inner: Arc<Mutex<BridgeInner>>,
}

impl MediaBridge {
    pub fn start() -> Self {
        let inner = Arc::new(Mutex::new(BridgeInner::new()));
        let shared = Arc::clone(&inner);
        let _ = thread::Builder::new()
            .name("pulsescope-bridge".to_string())
            .spawn(move || server_loop(shared));
        Self { inner }
    }

    pub fn status_summary(&self) -> (usize, Option<String>, bool) {
        let Ok(mut g) = self.inner.lock() else {
            return (0, None, false);
        };
        g.prune_stale();
        let count = g.tabs.len();
        if count == 0 {
            return (0, None, false);
        }
        let active = g.select_tab("", "", SourceFilter::Auto);
        match active {
            Some(t) => (count, Some(t.site), t.is_playing),
            None => (count, None, false),
        }
    }

    pub fn active_tab(
        &self,
        media_app: &str,
        media_title: &str,
        source_filter: SourceFilter,
    ) -> Option<BridgeSnapshot> {
        self.inner
            .lock()
            .ok()?
            .select_tab(media_app, media_title, source_filter)
    }

    pub fn set_volume(&self, tab_id: &str, level: f32) -> (f32, bool) {
        let c = clamp_volume(level);
        let muted = c <= 0.001;
        if let Ok(mut g) = self.inner.lock() {
            return g.enqueue_volume(tab_id, c, muted);
        }
        (c, muted)
    }

    pub fn adjust_volume(&self, tab_id: &str, delta: f32) -> Option<(f32, bool)> {
        let mut g = self.inner.lock().ok()?;
        let (cur, is_muted) = g.tabs.get(tab_id).map(|t| (t.volume, t.muted))?;
        let next = step_volume(cur, delta);
        let new_mute = if delta > 0.0 {
            false
        } else if next <= 0.001 {
            true
        } else {
            is_muted
        };
        Some(g.enqueue_volume(tab_id, next, new_mute))
    }

    pub fn toggle_mute(&self, tab_id: &str) -> Option<(f32, bool)> {
        self.inner.lock().ok()?.enqueue_mute_toggle(tab_id)
    }

    pub fn toggle_repeat(&self, tab_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|mut g| g.enqueue_toggle_repeat(tab_id))
    }
}

fn is_music_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h.contains("music.yandex.")
        || h == "music.youtube.com"
        || h.contains("open.spotify.com")
        || h.contains("soundcloud.com")
        || h.contains("bandcamp.com")
        || h.contains("deezer.com")
        || h.contains("tidal.com")
        || h.contains("zvuk.com")
        || h == "music.apple.com"
}

pub fn is_browser_app(app_name: &str) -> bool {
    matches!(
        app_name.trim().to_lowercase().as_str(),
        "chrome"
            | "google chrome"
            | "thorium"
            | "edge"
            | "microsoft edge"
            | "firefox"
            | "opera"
            | "brave"
            | "vivaldi"
            | "chromium"
            | "yandex browser"
            | "arc"
    )
}

fn record_to_snapshot(t: &TabRecord) -> BridgeSnapshot {
    BridgeSnapshot {
        tab_id: t.tab_id.clone(),
        site: if t.site.is_empty() {
            t.host.clone()
        } else {
            t.site.clone()
        },
        title: t.title.clone(),
        volume: t.volume,
        muted: t.muted,
        is_playing: t.is_playing,
        can_repeat: t.can_repeat,
        repeat_mode: t.repeat_mode,
        volume_mode: t.volume_mode.clone(),
    }
}

fn clean_field(s: &str, max_chars: usize) -> String {
    s.trim().chars().take(max_chars).collect()
}

fn parse_repeat_mode(s: &str) -> RepeatMode {
    match s.trim().to_ascii_lowercase().as_str() {
        "one" | "track" => RepeatMode::One,
        "all" | "list" => RepeatMode::All,
        _ => RepeatMode::Off,
    }
}

fn titles_match(tab_title: &str, media_title: &str) -> bool {
    let a = tab_title.trim().to_lowercase();
    let b = media_title.trim().to_lowercase();
    if a.len() < 3 || b.len() < 3 {
        return false;
    }
    a.contains(&b) || b.contains(&a)
}

fn origin_allowed(origin: Option<&str>) -> bool {
    match origin.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(o) => {
            if o.bytes().any(|b| b <= 0x20 || b == 0x7f) {
                return false;
            }
            let low = o.to_ascii_lowercase();
            let rest = low
                .strip_prefix("chrome-extension://")
                .or_else(|| low.strip_prefix("moz-extension://"))
                .or_else(|| low.strip_prefix("extension://"));
            rest.is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 80
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        }
    }
}

fn server_loop(inner: Arc<Mutex<BridgeInner>>) {
    let addr = format!("127.0.0.1:{BRIDGE_PORT}");
    let Ok(listener) = TcpListener::bind(&addr) else {
        return;
    };
    for mut stream in listener.incoming().flatten() {
        if !is_enabled() {
            write_http(&mut stream, "503 Service Unavailable", None, "{\"ok\":false,\"error\":\"disabled\"}");
            continue;
        }
        let Some(guard) = ConnGuard::try_acquire() else {
            write_http(&mut stream, "503 Service Unavailable", None, "{\"ok\":false,\"error\":\"busy\"}");
            continue;
        };
        let shared = Arc::clone(&inner);
        let _ = thread::Builder::new()
            .name("pulsescope-bridge-req".to_string())
            .spawn(move || {
                let _guard = guard;
                handle_client(stream, shared);
            });
    }
}

fn handle_client(mut stream: TcpStream, inner: Arc<Mutex<BridgeInner>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);

    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 || req_line.len() > MAX_HEADER_BYTES {
        return;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let mut header_bytes = req_line.len();
    let mut content_len: usize = 0;
    let mut origin: Option<String> = None;
    let mut host: Option<String> = None;
    let mut content_type: Option<String> = None;
    let mut req_token: Option<String> = None;

    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        header_bytes += n;
        if header_bytes > MAX_HEADER_BYTES {
            write_http(&mut stream, "431 Request Header Fields Too Large", None, "{\"ok\":false}");
            return;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("content-length") {
                content_len = val.parse::<usize>().unwrap_or(0);
            } else if key.eq_ignore_ascii_case("origin") {
                origin = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("host") {
                host = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("content-type") {
                content_type = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("x-pulsescope-token") {
                req_token = Some(val.to_string());
            }
        }
    }

    if !host_allowed(host.as_deref()) || !origin_allowed(origin.as_deref()) {
        write_http(&mut stream, "403 Forbidden", None, "{\"ok\":false}");
        return;
    }
    let allow_origin = origin.as_deref();

    if method == "OPTIONS" {
        write_http(&mut stream, "204 No Content", allow_origin, "");
        return;
    }

    let expected_tok = current_token();
    if !expected_tok.is_empty() {
        let got = req_token.as_deref().unwrap_or("");
        if !const_time_eq(got.as_bytes(), expected_tok.as_bytes()) {
            write_http(&mut stream, "401 Unauthorized", allow_origin, "{\"ok\":false}");
            return;
        }
    }

    if method == "GET" && path == "/bridge/status" {
        let active = inner
            .lock()
            .ok()
            .and_then(|g| g.select_tab("", "", SourceFilter::Auto));
        let body = if let Some(t) = active {
            serde_json::json!({
                "ok": true,
                "app": "PulseScope",
                "active": {
                    "site": t.site,
                    "title": t.title,
                    "volume": t.volume,
                    "muted": t.muted,
                    "is_playing": t.is_playing,
                    "volume_mode": t.volume_mode,
                }
            })
            .to_string()
        } else {
            "{\"ok\":true,\"app\":\"PulseScope\",\"active\":null}".to_string()
        };
        write_http(&mut stream, "200 OK", allow_origin, &body);
        return;
    }

    if method == "POST" && path == "/bridge/sync" {
        if !content_type_is_json(content_type.as_deref()) {
            write_http(&mut stream, "415 Unsupported Media Type", allow_origin, "{\"ok\":false}");
            return;
        }
        if content_len > MAX_BODY_BYTES {
            write_http(&mut stream, "413 Payload Too Large", allow_origin, "{\"ok\":false}");
            return;
        }
        let mut body_buf = vec![0u8; content_len];
        if content_len > 0 && reader.read_exact(&mut body_buf).is_err() {
            write_http(&mut stream, "400 Bad Request", allow_origin, "{\"ok\":false}");
            return;
        }
        let Ok(req) = serde_json::from_slice::<SyncRequest>(&body_buf) else {
            write_http(&mut stream, "400 Bad Request", allow_origin, "{\"ok\":false}");
            return;
        };
        let command = inner.lock().ok().and_then(|mut g| g.apply_sync(req));
        let resp = SyncResponse { ok: true, command };
        if let Ok(json) = serde_json::to_string(&resp) {
            write_http(&mut stream, "200 OK", allow_origin, &json);
        }
        return;
    }

    write_http(&mut stream, "404 Not Found", allow_origin, "{\"ok\":false}");
}

fn write_http(stream: &mut TcpStream, status: &str, allow_origin: Option<&str>, body: &str) {
    let cors = match allow_origin {
        Some(o) => format!(
            "Access-Control-Allow-Origin: {o}\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, X-PulseScope-Token\r\n"
        ),
        None => String::new(),
    };
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{cors}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_guard_allows_only_extensions_or_empty() {
        assert!(origin_allowed(None));
        assert!(origin_allowed(Some("")));
        assert!(origin_allowed(Some("chrome-extension://abcdef123456")));
        assert!(origin_allowed(Some("moz-extension://1111-2222")));
        assert!(!origin_allowed(Some("chrome-extension://evil/path")));
        assert!(!origin_allowed(Some("chrome-extension://bad id")));
        assert!(!origin_allowed(Some("https://evil.example")));
        assert!(!origin_allowed(Some("http://127.0.0.1:8080")));
        assert!(host_allowed(None));
        assert!(host_allowed(Some("127.0.0.1:47321")));
        assert!(host_allowed(Some("localhost:47321")));
        assert!(!host_allowed(Some("evil.example:47321")));
        assert!(content_type_is_json(Some("application/json; charset=utf-8")));
        assert!(!content_type_is_json(Some("text/plain")));
        assert!(const_time_eq(b"secret", b"secret"));
        assert!(!const_time_eq(b"secret", b"secrex"));
        assert!(!const_time_eq(b"secret", b"short"));
    }

    #[test]
    fn tab_selection_prefers_matching_playing_and_respects_desktop_player() {
        let mut inner = BridgeInner::new();
        inner.apply_sync(SyncRequest {
            tab_id: "yt".to_string(),
            site: "YouTube".to_string(),
            host: "www.youtube.com".to_string(),
            title: "Cool Video - YouTube".to_string(),
            volume: 0.35,
            muted: false,
            is_playing: false,
            can_repeat: true,
            repeat_mode: "off".to_string(),
            volume_mode: "player_api".to_string(),
            ack_seq: 0,
        });
        inner.apply_sync(SyncRequest {
            tab_id: "tw".to_string(),
            site: "Twitch".to_string(),
            host: "www.twitch.tv".to_string(),
            title: "Streamer Live - Twitch".to_string(),
            volume: 0.6,
            muted: false,
            is_playing: true,
            can_repeat: false,
            repeat_mode: "off".to_string(),
            volume_mode: "player_ui".to_string(),
            ack_seq: 0,
        });

        let picked = inner
            .select_tab("Chrome", "Streamer Live", SourceFilter::Auto)
            .expect("twitch tab");
        assert_eq!(picked.site, "Twitch");
        assert!((picked.volume - 0.6).abs() < 1e-6);

        // MusicOnly skips Twitch/YouTube; VideoOnly picks Twitch
        assert!(inner
            .select_tab("Chrome", "", SourceFilter::MusicOnly)
            .is_none());
        assert_eq!(
            inner
                .select_tab("Chrome", "", SourceFilter::VideoOnly)
                .expect("video tab")
                .site,
            "Twitch"
        );

        // Desktop music player should not be hijacked by an unrelated browser tab
        assert!(inner
            .select_tab("Spotify", "Some Track", SourceFilter::Auto)
            .is_none());
    }

    #[test]
    fn command_coalescing_and_optimistic_hold_work() {
        let mut inner = BridgeInner::new();
        inner.apply_sync(SyncRequest {
            tab_id: "tw".to_string(),
            site: "Twitch".to_string(),
            host: "www.twitch.tv".to_string(),
            title: "Live".to_string(),
            volume: 0.8,
            muted: false,
            is_playing: true,
            can_repeat: false,
            repeat_mode: "off".to_string(),
            volume_mode: "player_ui".to_string(),
            ack_seq: 0,
        });
        let (lvl, muted) = inner.enqueue_volume("tw", 0.25, false);
        assert!((lvl - 0.25).abs() < 1e-6 && !muted);
        let cmd = inner
            .apply_sync(SyncRequest {
                tab_id: "tw".to_string(),
                site: "Twitch".to_string(),
                host: "www.twitch.tv".to_string(),
                title: "Live".to_string(),
                volume: 0.8, // stale in-flight poll should be held back
                muted: false,
                is_playing: true,
                can_repeat: false,
                repeat_mode: "off".to_string(),
                volume_mode: "player_ui".to_string(),
                ack_seq: 0,
            })
            .expect("pending command");
        assert_eq!(cmd.set_volume, Some(0.25));
        assert!((inner.tabs["tw"].volume - 0.25).abs() < 1e-6);

        let cleared = inner.apply_sync(SyncRequest {
            tab_id: "tw".to_string(),
            site: "Twitch".to_string(),
            host: "www.twitch.tv".to_string(),
            title: "Live".to_string(),
            volume: 0.25,
            muted: false,
            is_playing: true,
            can_repeat: false,
            repeat_mode: "off".to_string(),
            volume_mode: "player_ui".to_string(),
            ack_seq: cmd.seq,
        });
        assert!(cleared.is_none());
    }

    #[test]
    fn status_summary_tracks_live_tab_count_and_active_site() {
        let bridge = MediaBridge {
            inner: Arc::new(Mutex::new(BridgeInner::new())),
        };
        assert_eq!(bridge.status_summary(), (0, None, false));
        {
            let mut g = bridge.inner.lock().unwrap();
            g.apply_sync(SyncRequest {
                tab_id: "yt".to_string(),
                site: "YouTube".to_string(),
                host: "www.youtube.com".to_string(),
                title: "Video".to_string(),
                volume: 0.5,
                muted: false,
                is_playing: false,
                can_repeat: false,
                repeat_mode: "off".to_string(),
                volume_mode: "player_api".to_string(),
                ack_seq: 0,
            });
            g.apply_sync(SyncRequest {
                tab_id: "tw".to_string(),
                site: "Twitch".to_string(),
                host: "www.twitch.tv".to_string(),
                title: "Stream".to_string(),
                volume: 0.7,
                muted: false,
                is_playing: true,
                can_repeat: false,
                repeat_mode: "off".to_string(),
                volume_mode: "player_ui".to_string(),
                ack_seq: 0,
            });
        }
        let (cnt, site, playing) = bridge.status_summary();
        assert_eq!(cnt, 2);
        assert_eq!(site.as_deref(), Some("Twitch"));
        assert!(playing);
    }

    #[test]
    fn volume_mode_propagates_and_defaults_for_legacy_payloads() {
        let legacy: SyncRequest = serde_json::from_str(
            r#"{"tab_id":"old","site":"Spotify","host":"open.spotify.com","volume":0.4,"is_playing":true}"#,
        )
        .expect("legacy payload should deserialize");
        assert_eq!(legacy.volume_mode, "");

        let mut inner = BridgeInner::new();
        inner.apply_sync(legacy);
        let snap = inner
            .select_tab("Chrome", "", SourceFilter::MusicOnly)
            .expect("spotify tab");
        assert_eq!(snap.volume_mode, "");

        let mut zv_inner = BridgeInner::new();
        let zv: SyncRequest = serde_json::from_str(
            r#"{"tab_id":"zv","site":"Звук","host":"zvuk.com","volume":0.6,"volume_mode":"player_ui","is_playing":true}"#,
        )
        .expect("zvuk payload should deserialize");
        zv_inner.apply_sync(zv);
        assert!(is_music_host("zvuk.com"));
        let picked = zv_inner
            .select_tab("Chrome", "", SourceFilter::MusicOnly)
            .expect("zvuk tab");
        assert_eq!(picked.volume_mode, "player_ui");
    }
}
