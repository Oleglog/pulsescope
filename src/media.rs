use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    pub app_name: String,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
}

impl MediaInfo {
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

pub fn select_best_session(
    sessions: &[MediaInfo],
    preferred_app: Option<&str>,
    current_app: Option<&str>,
) -> MediaInfo {
    if sessions.is_empty() {
        return MediaInfo::default();
    }

    if let Some(pref) = preferred_app.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = sessions
            .iter()
            .find(|s| s.app_name.eq_ignore_ascii_case(pref) && s.is_playing)
            .or_else(|| sessions.iter().find(|s| s.app_name.eq_ignore_ascii_case(pref)))
        {
            return found.clone();
        }
    }

    // Auto mode: prefer actively playing sessions with a non-empty title
    if let Some(cur) = current_app {
        if let Some(found) = sessions
            .iter()
            .find(|s| s.is_playing && !s.title.trim().is_empty() && s.app_name.eq_ignore_ascii_case(cur))
        {
            return found.clone();
        }
    }

    if let Some(found) = sessions
        .iter()
        .find(|s| s.is_playing && !s.title.trim().is_empty())
    {
        return found.clone();
    }

    if let Some(found) = sessions.iter().find(|s| s.is_playing) {
        return found.clone();
    }

    if let Some(cur) = current_app {
        if let Some(found) = sessions
            .iter()
            .find(|s| s.app_name.eq_ignore_ascii_case(cur) && !s.title.trim().is_empty())
        {
            return found.clone();
        }
    }

    sessions
        .iter()
        .find(|s| !s.title.trim().is_empty())
        .or_else(|| sessions.first())
        .cloned()
        .unwrap_or_default()
}

pub struct MediaMonitor {
    raw: Arc<Mutex<RawPoll>>,
}

impl MediaMonitor {
    pub fn start() -> Self {
        let raw = Arc::new(Mutex::new(RawPoll::default()));
        let shared = Arc::clone(&raw);

        let _ = thread::Builder::new()
            .name("pulsescope-smtc".to_string())
            .spawn(move || poll_loop(shared));

        Self { raw }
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

fn read_session(session: &GlobalSystemMediaTransportControlsSession) -> MediaInfo {
    let aumid = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let app_name = friendly_app_name(&aumid);

    let is_playing = session
        .GetPlaybackInfo()
        .and_then(|pi| pi.PlaybackStatus())
        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (title, artist) = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.get().ok())
        .map(|props| {
            let t = props.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
            let a = props.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
            (t, a)
        })
        .unwrap_or_default();

    MediaInfo {
        app_name,
        title,
        artist,
        is_playing,
    }
}

fn poll_once() -> Option<RawPoll> {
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
            let info = read_session(&session);
            if !info.app_name.is_empty() || !info.title.is_empty() {
                sessions.push(info);
            }
        }
    }

    // Fallback if GetSessions returned empty but GetCurrentSession exists
    if sessions.is_empty() {
        if let Ok(session) = manager.GetCurrentSession() {
            let info = read_session(&session);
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

fn poll_loop(shared: Arc<Mutex<RawPoll>>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    loop {
        let next = poll_once().unwrap_or_default();
        if let Ok(mut guard) = shared.lock() {
            *guard = next;
        }
        thread::sleep(Duration::from_millis(600));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_app_names_map_known_players() {
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(friendly_app_name("thorium.exe"), "Thorium");
        assert_eq!(friendly_app_name("Chrome._crx_abc"), "Chrome");
        assert_eq!(friendly_app_name("MSEdge"), "Edge");
        assert_eq!(friendly_app_name("org.videolan.vlc"), "VLC");
        assert_eq!(friendly_app_name("Telegram.TelegramDesktop"), "Telegram");
        assert_eq!(friendly_app_name("customPlayer.exe"), "CustomPlayer");
        assert_eq!(friendly_app_name("some.Pkg!App"), "Some.Pkg");
    }

    #[test]
    fn select_best_session_prefers_playing_and_respects_override() {
        let paused_browser = MediaInfo {
            app_name: "Thorium".to_string(),
            artist: "Stream".to_string(),
            title: "Paused Video".to_string(),
            is_playing: false,
        };
        let playing_spotify = MediaInfo {
            app_name: "Spotify".to_string(),
            artist: "Artist".to_string(),
            title: "Playing Song".to_string(),
            is_playing: true,
        };
        let sessions = vec![paused_browser.clone(), playing_spotify.clone()];

        // Auto mode picks actively playing Spotify even though Thorium is Windows current
        let auto = select_best_session(&sessions, None, Some("Thorium"));
        assert_eq!(auto, playing_spotify);

        // Explicit user lock picks Thorium even if paused
        let locked = select_best_session(&sessions, Some("Thorium"), Some("Spotify"));
        assert_eq!(locked, paused_browser);
    }

    #[test]
    fn format_display_handles_missing_fields() {
        let full = MediaInfo {
            app_name: "Spotify".to_string(),
            artist: "Artist".to_string(),
            title: "Track".to_string(),
            is_playing: true,
        };
        assert_eq!(full.format_display(), "Spotify · Artist — Track");

        let no_artist = MediaInfo {
            app_name: "Chrome".to_string(),
            artist: String::new(),
            title: "Video Title".to_string(),
            is_playing: true,
        };
        assert_eq!(no_artist.format_display(), "Chrome · Video Title");

        let empty = MediaInfo::default();
        assert_eq!(empty.format_display(), "");
    }
}
