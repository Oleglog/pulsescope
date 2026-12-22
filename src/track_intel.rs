use crate::lyrics::LyricStructure;
use crate::theme::MusicAiConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_TRACKS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TrackGuidance {
    pub known_peak_db: Option<f32>,
    pub known_peak_low_db: Option<f32>,
    pub known_bpm: Option<f32>,
    pub known_bpm_conf: f32,
    pub in_instrumental: bool,
    pub instrumental_eta_sec: Option<f32>,
    pub silero_speech_prob: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackMemoryEntry {
    pub key: String,
    pub artist: String,
    pub title: String,
    pub duration_ms: u64,
    pub last_played_unix: u64,
    pub listens: u32,
    pub sample_count: u32,
    pub learned_bpm: Option<f32>,
    pub bpm_confidence: f32,
    pub peak_db: f32,
    pub peak_low_db: f32,
}

impl Default for TrackMemoryEntry {
    fn default() -> Self {
        Self {
            key: String::new(),
            artist: String::new(),
            title: String::new(),
            duration_ms: 0,
            last_played_unix: 0,
            listens: 0,
            sample_count: 0,
            learned_bpm: None,
            bpm_confidence: 0.0,
            peak_db: -60.0,
            peak_low_db: -60.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TrackSample {
    pub total_db: f32,
    pub low_db: f32,
    pub bpm: f32,
    pub bpm_conf: f32,
    pub music_confidence: f32,
    pub is_silent: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct TrackMemoryFile {
    #[serde(default)]
    tracks: HashMap<String, TrackMemoryEntry>,
}

pub struct TrackMemoryStore {
    tracks: HashMap<String, TrackMemoryEntry>,
    path: PathBuf,
}

pub fn normalize_track_key(artist: &str, title: &str) -> String {
    let a = artist.trim().to_lowercase();
    let t = title.trim().to_lowercase();
    if t.is_empty() {
        String::new()
    } else {
        format!("{a}||{t}")
    }
}

fn unix_now_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl TrackMemoryStore {
    pub fn default_path() -> PathBuf {
        if let Some(appdata) = env::var_os("APPDATA") {
            PathBuf::from(appdata)
                .join("pulsescope")
                .join("track_memory.json")
        } else {
            PathBuf::from("pulsescope_track_memory.json")
        }
    }

    pub fn load_default() -> Self {
        Self::load_from_path(Self::default_path())
    }

    pub fn load_from_path(path: PathBuf) -> Self {
        let tracks = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<TrackMemoryFile>(&raw).ok())
            .map(|f| f.tracks)
            .unwrap_or_default();
        Self { tracks, path }
    }

    pub fn save_default(&mut self) -> io::Result<()> {
        let path = self.path.clone();
        self.save_to_path(&path)
    }

    pub fn save_to_path(&mut self, path: &Path) -> io::Result<()> {
        self.evict_excess();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let payload = TrackMemoryFile {
            tracks: self.tracks.clone(),
        };
        let json = serde_json::to_string(&payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp_name = format!(
            ".{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("track_memory.json")
        );
        let tmp_path = path.with_file_name(tmp_name);
        fs::write(&tmp_path, json)?;
        if path.exists() {
            let _ = fs::remove_file(path);
        }
        fs::rename(&tmp_path, path)
    }

    fn evict_excess(&mut self) {
        if self.tracks.len() <= MAX_TRACKS {
            return;
        }
        let mut keys_by_age: Vec<(String, u64)> = self
            .tracks
            .iter()
            .map(|(k, v)| (k.clone(), v.last_played_unix))
            .collect();
        keys_by_age.sort_by_key(|(_, ts)| *ts);
        let remove_n = self.tracks.len() - MAX_TRACKS;
        for (k, _) in keys_by_age.into_iter().take(remove_n) {
            self.tracks.remove(&k);
        }
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn on_track_started(&mut self, key: &str, artist: &str, title: &str, duration_ms: u64) {
        if key.is_empty() || title.trim().is_empty() {
            return;
        }
        let now = unix_now_sec();
        if let Some(entry) = self.tracks.get_mut(key) {
            if entry.sample_count >= 15 {
                entry.listens = entry.listens.saturating_add(1);
            }
            entry.last_played_unix = now;
            if duration_ms > 0 {
                entry.duration_ms = duration_ms;
            }
            if !artist.trim().is_empty() {
                entry.artist = artist.trim().to_string();
            }
            entry.title = title.trim().to_string();
        }
    }

    pub fn record_sample(
        &mut self,
        key: &str,
        artist: &str,
        title: &str,
        duration_ms: u64,
        s: TrackSample,
    ) {
        if key.is_empty()
            || title.trim().is_empty()
            || duration_ms < 20_000
            || s.is_silent
            || s.music_confidence < 0.35
        {
            return;
        }
        let now = unix_now_sec();
        let entry = self
            .tracks
            .entry(key.to_string())
            .or_insert_with(|| TrackMemoryEntry {
                key: key.to_string(),
                artist: artist.trim().to_string(),
                title: title.trim().to_string(),
                duration_ms,
                last_played_unix: now,
                ..Default::default()
            });
        entry.last_played_unix = now;
        entry.sample_count = entry.sample_count.saturating_add(1);
        if duration_ms > entry.duration_ms {
            entry.duration_ms = duration_ms;
        }
        if s.total_db > -45.0 && s.total_db.is_finite() {
            entry.peak_db = entry.peak_db.max(s.total_db.min(6.0));
        }
        if s.low_db > -50.0 && s.low_db.is_finite() {
            entry.peak_low_db = entry.peak_low_db.max(s.low_db.min(6.0));
        }
        if s.bpm_conf >= 0.42 && (72.0..=185.0).contains(&s.bpm) {
            if let Some(prev_bpm) = entry.learned_bpm {
                let alpha = (0.18 * s.bpm_conf).clamp(0.05, 0.25);
                entry.learned_bpm = Some(prev_bpm + (s.bpm - prev_bpm) * alpha);
                entry.bpm_confidence = entry.bpm_confidence.max(s.bpm_conf).min(1.0);
            } else {
                entry.learned_bpm = Some(s.bpm);
                entry.bpm_confidence = s.bpm_conf.clamp(0.42, 1.0);
            }
        }
    }

    pub fn build_guidance(
        &self,
        key: &str,
        pos_ms: u64,
        lyric_struct: Option<&LyricStructure>,
        silero_prob: Option<f32>,
        cfg: &MusicAiConfig,
    ) -> TrackGuidance {
        let mut g = TrackGuidance {
            silero_speech_prob: if cfg.silero_vad { silero_prob } else { None },
            ..Default::default()
        };

        if cfg.track_memory {
            if let Some(e) = self.tracks.get(key) {
                if e.sample_count >= 10 || e.listens >= 1 {
                    if e.peak_db > -50.0 {
                        g.known_peak_db = Some(e.peak_db);
                    }
                    if e.peak_low_db > -50.0 {
                        g.known_peak_low_db = Some(e.peak_low_db);
                    }
                    if let Some(bpm) = e.learned_bpm {
                        g.known_bpm = Some(bpm.clamp(72.0, 185.0));
                        g.known_bpm_conf = e.bpm_confidence.clamp(0.0, 1.0);
                    }
                }
            }
        }

        if cfg.lrclib_structure {
            if let Some(ls) = lyric_struct.filter(|l| l.has_synced && l.track_key == key) {
                let m = ls.moment_at(pos_ms);
                g.in_instrumental = m.in_instrumental;
                g.instrumental_eta_sec = m.instrumental_eta_sec;
            }
        }

        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_memory_roundtrip_and_lru_cap() {
        let path = env::temp_dir().join(format!("pulsescope_mem_{}.json", std::process::id()));
        let mut store = TrackMemoryStore::load_from_path(path.clone());
        for i in 0..215usize {
            let key = format!("artist||track {i}");
            store.tracks.insert(
                key.clone(),
                TrackMemoryEntry {
                    key,
                    artist: "Artist".to_string(),
                    title: format!("Track {i}"),
                    duration_ms: 180_000,
                    last_played_unix: i as u64 + 1,
                    listens: 1,
                    sample_count: 20,
                    learned_bpm: Some(128.0),
                    bpm_confidence: 0.75,
                    peak_db: -8.5,
                    peak_low_db: -11.0,
                },
            );
        }
        store.save_to_path(&path).unwrap();
        let reloaded = TrackMemoryStore::load_from_path(path.clone());
        let _ = fs::remove_file(&path);
        assert_eq!(reloaded.track_count(), MAX_TRACKS);
        assert!(!reloaded.tracks.contains_key("artist||track 0"));
        assert!(reloaded.tracks.contains_key("artist||track 214"));
    }

    #[test]
    fn track_memory_calibrates_loudness_and_bpm_without_drop_prediction() {
        let mut store = TrackMemoryStore::load_from_path(PathBuf::from("unused_test_mem.json"));
        let key = normalize_track_key("DJ", "Banger");
        for sec in 0..20u64 {
            let sample = TrackSample {
                total_db: if sec >= 12 { -6.0 } else { -18.0 },
                low_db: if sec >= 12 { -8.0 } else { -24.0 },
                bpm: 140.0,
                bpm_conf: 0.80,
                music_confidence: 0.90,
                is_silent: false,
            };
            store.record_sample(&key, "DJ", "Banger", 180_000, sample);
        }
        store.on_track_started(&key, "DJ", "Banger", 180_000);

        let cfg = MusicAiConfig::default();
        let g = store.build_guidance(&key, 10_000, None, None, &cfg);
        assert!(g.known_peak_db.is_some_and(|db| (db + 6.0).abs() < 0.5));
        assert!(g.known_peak_low_db.is_some_and(|db| (db + 8.0).abs() < 0.5));
        assert!(g.known_bpm.is_some_and(|b| (b - 140.0).abs() < 1.0));
    }

    #[test]
    fn legacy_track_memory_json_ignores_removed_fields() {
        let legacy = r#"{"tracks":{"a||b":{"key":"a||b","artist":"A","title":"B","duration_ms":180000,"last_played_unix":10,"listens":2,"learned_bpm":128.0,"bpm_confidence":0.8,"peak_db":-7.5,"peak_low_db":-10.0,"drop_markers_ms":[32000],"bins":[{"e":100,"d":50,"l":-12,"n":1}],"ai_profile":{"genre":"phonk"}}}}"#;
        let parsed: TrackMemoryFile = serde_json::from_str(legacy).unwrap();
        let e = parsed.tracks.get("a||b").unwrap();
        assert_eq!(e.learned_bpm, Some(128.0));
        assert!((e.peak_db + 7.5).abs() < 0.01);
    }
}
