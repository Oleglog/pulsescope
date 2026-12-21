use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};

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

pub fn friendly_app_name(aumid: &str) -> String {
    let lower = aumid.to_lowercase();
    let mappings: &[(&str, &str)] = &[
        ("spotify", "Spotify"),
        ("yandexmusic", "Яндекс Музыка"),
        ("yandex.music", "Яндекс Музыка"),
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
        String::new()
    } else {
        cleaned.to_string()
    }
}

pub struct MediaMonitor {
    info: Arc<Mutex<MediaInfo>>,
}

impl MediaMonitor {
    pub fn start() -> Self {
        let info = Arc::new(Mutex::new(MediaInfo::default()));
        let shared = Arc::clone(&info);

        let _ = thread::Builder::new()
            .name("pulsescope-smtc".to_string())
            .spawn(move || poll_loop(shared));

        Self { info }
    }

    pub fn snapshot(&self) -> MediaInfo {
        self.info
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

fn poll_once() -> Option<MediaInfo> {
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .get()
        .ok()?;
    let session = manager.GetCurrentSession().ok()?;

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

    Some(MediaInfo {
        app_name,
        title,
        artist,
        is_playing,
    })
}

fn poll_loop(shared: Arc<Mutex<MediaInfo>>) {
    loop {
        let next = poll_once().unwrap_or_default();
        if let Ok(mut guard) = shared.lock() {
            *guard = next;
        }
        thread::sleep(Duration::from_millis(1200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_app_names_map_known_players() {
        assert_eq!(friendly_app_name("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(friendly_app_name("Chrome._crx_abc"), "Chrome");
        assert_eq!(friendly_app_name("MSEdge"), "Edge");
        assert_eq!(friendly_app_name("org.videolan.vlc"), "VLC");
        assert_eq!(friendly_app_name("Telegram.TelegramDesktop"), "Telegram");
        assert_eq!(friendly_app_name("CustomPlayer.exe"), "CustomPlayer");
        assert_eq!(friendly_app_name("Some.Pkg!App"), "Some.Pkg");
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
