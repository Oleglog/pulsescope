use crate::lyrics::LyricStructure;
use crate::theme::{MusicAiConfig, SttProvider};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_TRACKS: usize = 200;
const MAX_BINS: usize = 900;
const MAX_DROP_MARKERS: usize = 24;
const AI_PROMPT_DELAY: Duration = Duration::from_millis(2200);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackGuidance {
    pub known_peak_db: Option<f32>,
    pub known_peak_low_db: Option<f32>,
    pub known_bpm: Option<f32>,
    pub known_bpm_conf: f32,
    pub drop_eta_sec: Option<f32>,
    pub drop_eta_confident: bool,
    pub in_chorus: bool,
    pub chorus_eta_sec: Option<f32>,
    pub in_instrumental: bool,
    pub instrumental_eta_sec: Option<f32>,
    pub future_energy_delta: f32,
    pub drop_sensitivity: f32,
    pub speed_bias: f32,
    pub silero_speech_prob: Option<f32>,
    pub ai_energy_class: Option<u8>,
}

impl Default for TrackGuidance {
    fn default() -> Self {
        Self {
            known_peak_db: None,
            known_peak_low_db: None,
            known_bpm: None,
            known_bpm_conf: 0.0,
            drop_eta_sec: None,
            drop_eta_confident: false,
            in_chorus: false,
            chorus_eta_sec: None,
            in_instrumental: false,
            instrumental_eta_sec: None,
            future_energy_delta: 0.0,
            drop_sensitivity: 1.0,
            speed_bias: 1.0,
            silero_speech_prob: None,
            ai_energy_class: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TimelineSnapshot {
    pub track_key: String,
    pub duration_ms: u64,
    pub bins: Vec<(u8, u8)>,
    pub drop_markers_ms: Vec<u64>,
    pub chorus_spans: Vec<(u64, u64)>,
    pub instrumental_gaps: Vec<(u64, u64)>,
}

impl TimelineSnapshot {
    pub fn from_sources(
        track_key: &str,
        entry: Option<&TrackMemoryEntry>,
        lyric: Option<&LyricStructure>,
        fallback_duration_ms: u64,
    ) -> Self {
        let dur_mem = entry.map(|e| e.duration_ms).unwrap_or(0);
        let duration_ms = fallback_duration_ms.max(dur_mem);
        let bins = entry
            .map(|e| e.bins.iter().map(|b| (b.e, b.d)).collect())
            .unwrap_or_default();
        let drop_markers_ms = entry
            .map(|e| e.drop_markers_ms.clone())
            .unwrap_or_default();
        let (chorus_spans, instrumental_gaps) = lyric
            .filter(|l| l.has_synced && l.track_key == track_key)
            .map(|l| (l.chorus_spans.clone(), l.instrumental_gaps.clone()))
            .unwrap_or_default();
        Self {
            track_key: track_key.to_string(),
            duration_ms,
            bins,
            drop_markers_ms,
            chorus_spans,
            instrumental_gaps,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiTrackProfile {
    pub genre: String,
    pub energy_class: String,
    pub drop_sensitivity: f32,
    pub speed_bias: f32,
    pub est_bpm: Option<f32>,
    pub climax_sec: Vec<f32>,
}

impl Default for AiTrackProfile {
    fn default() -> Self {
        Self {
            genre: String::new(),
            energy_class: "medium".to_string(),
            drop_sensitivity: 1.0,
            speed_bias: 1.0,
            est_bpm: None,
            climax_sec: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackBin {
    pub e: u8,
    pub d: u8,
    pub l: i8,
    pub n: u8,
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
    pub learned_bpm: Option<f32>,
    pub bpm_confidence: f32,
    pub peak_db: f32,
    pub peak_low_db: f32,
    pub drop_markers_ms: Vec<u64>,
    pub bins: Vec<TrackBin>,
    pub ai_profile: Option<AiTrackProfile>,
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
            learned_bpm: None,
            bpm_confidence: 0.0,
            peak_db: -60.0,
            peak_low_db: -60.0,
            drop_markers_ms: Vec::new(),
            bins: Vec::new(),
            ai_profile: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TrackSample {
    pub energy: f32,
    pub drop_intensity: f32,
    pub drop_erupted: bool,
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

    pub fn get_entry(&self, key: &str) -> Option<&TrackMemoryEntry> {
        self.tracks.get(key)
    }

    pub fn has_ai_profile(&self, key: &str) -> bool {
        self.tracks
            .get(key)
            .is_some_and(|e| e.ai_profile.is_some())
    }

    pub fn set_ai_profile(
        &mut self,
        key: &str,
        artist: &str,
        title: &str,
        duration_ms: u64,
        profile: AiTrackProfile,
    ) {
        if key.is_empty() {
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
        if duration_ms > entry.duration_ms {
            entry.duration_ms = duration_ms;
        }
        entry.ai_profile = Some(profile);
        self.evict_excess();
    }

    pub fn on_track_started(&mut self, key: &str, artist: &str, title: &str, duration_ms: u64) {
        if key.is_empty() || title.trim().is_empty() {
            return;
        }
        let now = unix_now_sec();
        if let Some(entry) = self.tracks.get_mut(key) {
            let populated = entry.bins.iter().filter(|b| b.n > 0).count();
            if populated >= 15 {
                entry.listens = entry.listens.saturating_add(1);
                let curve_drops = Self::extract_curve_drops(&entry.bins);
                for ms in curve_drops {
                    merge_drop_marker(&mut entry.drop_markers_ms, ms);
                }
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
        pos_ms: u64,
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
        let sec = (pos_ms / 1000) as usize;
        if sec >= MAX_BINS {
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
        if duration_ms > entry.duration_ms {
            entry.duration_ms = duration_ms;
        }
        if entry.bins.len() <= sec {
            entry.bins.resize(sec + 1, TrackBin::default());
        }

        let bin = &mut entry.bins[sec];
        let e_val = (s.energy.clamp(0.0, 1.0) * 255.0).round() as u8;
        let d_val = (s.drop_intensity.clamp(0.0, 1.0) * 255.0).round() as u8;
        let l_val = s.low_db.round().clamp(-60.0, 0.0) as i8;
        if bin.n == 0 {
            bin.e = e_val;
            bin.d = d_val;
            bin.l = l_val;
            bin.n = 1;
        } else {
            let n_next = bin.n.saturating_add(1);
            let w = (n_next as f32).min(12.0);
            let mix_u8 = |old: u8, new: u8| -> u8 {
                let old_f = old as f32;
                let new_f = new as f32;
                (old_f + (new_f - old_f) / w).round().clamp(0.0, 255.0) as u8
            };
            bin.e = mix_u8(bin.e, e_val);
            bin.d = mix_u8(bin.d, d_val);
            let l_f = bin.l as f32;
            bin.l = (l_f + (l_val as f32 - l_f) / w).round().clamp(-60.0, 0.0) as i8;
            bin.n = n_next;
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
        if s.drop_erupted {
            merge_drop_marker(&mut entry.drop_markers_ms, pos_ms);
        }
    }

    pub fn extract_curve_drops(bins: &[TrackBin]) -> Vec<u64> {
        let mut drops: Vec<u64> = Vec::new();
        for i in 3..bins.len() {
            if bins[i].n == 0 || bins[i].d < 165 {
                continue;
            }
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for prev in &bins[i - 3..i] {
                if prev.n > 0 {
                    sum += prev.d as u32;
                    cnt += 1;
                }
            }
            if cnt >= 2 && (sum / cnt) < 95 {
                let ms = (i as u64) * 1000;
                if drops.last().is_none_or(|&last| ms.saturating_sub(last) >= 6_000) {
                    drops.push(ms);
                }
            }
        }
        drops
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

        let entry = self.tracks.get(key);
        if cfg.track_memory {
            if let Some(e) = entry {
                let populated = e.bins.iter().filter(|b| b.n > 0).count();
                if populated >= 10 || e.listens >= 1 {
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

                // Empirical upcoming/just-hit drop ETA (-0.20..=3.2 s)
                let mut best_eta: Option<f32> = None;
                for &dm in &e.drop_markers_ms {
                    let diff_ms = dm as i64 - pos_ms as i64;
                    if (-200..=3_200).contains(&diff_ms) {
                        let eta = diff_ms as f32 / 1000.0;
                        if best_eta.is_none_or(|prev| eta.abs() < prev.abs()) {
                            best_eta = Some(eta);
                        }
                    }
                }
                if let Some(eta) = best_eta {
                    g.drop_eta_sec = Some(eta);
                    g.drop_eta_confident = true;
                }

                // Future energy delta over next 1..3 s vs recent -2..0 s
                let sec = (pos_ms / 1000) as usize;
                let cur_avg = window_energy_avg(&e.bins, sec.saturating_sub(2), sec);
                let fut_avg = window_energy_avg(&e.bins, sec.saturating_add(1), sec.saturating_add(3));
                if let (Some(c), Some(f)) = (cur_avg, fut_avg) {
                    g.future_energy_delta = (f - c).clamp(-1.0, 1.0);
                }
            }
        }

        if cfg.lrclib_structure {
            if let Some(ls) = lyric_struct.filter(|l| l.has_synced && l.track_key == key) {
                let m = ls.moment_at(pos_ms);
                g.in_chorus = m.in_chorus;
                g.chorus_eta_sec = m.chorus_eta_sec;
                g.in_instrumental = m.in_instrumental;
                g.instrumental_eta_sec = m.instrumental_eta_sec;
            }
        }

        if cfg.ai_track_profile {
            if let Some(ai) = entry.and_then(|e| e.ai_profile.as_ref()) {
                g.drop_sensitivity = ai.drop_sensitivity.clamp(0.65, 1.35);
                g.speed_bias = ai.speed_bias.clamp(0.70, 1.30);
                g.ai_energy_class = Some(match ai.energy_class.as_str() {
                    "calm" => 0,
                    "hype" => 2,
                    _ => 1,
                });
                if g.known_bpm.is_none() {
                    if let Some(bpm) = ai.est_bpm {
                        g.known_bpm = Some(bpm.clamp(72.0, 185.0));
                        g.known_bpm_conf = 0.35;
                    }
                }
                if g.drop_eta_sec.is_none() {
                    let pos_s = pos_ms as f32 / 1000.0;
                    let mut best_soft: Option<f32> = None;
                    for &cx in &ai.climax_sec {
                        let eta = cx - pos_s;
                        if (-0.20..=3.2).contains(&eta)
                            && best_soft.is_none_or(|prev| eta.abs() < prev.abs())
                        {
                            best_soft = Some(eta);
                        }
                    }
                    if let Some(eta) = best_soft {
                        g.drop_eta_sec = Some(eta);
                        g.drop_eta_confident = false;
                    }
                }
            }
        }

        g
    }
}

fn merge_drop_marker(markers: &mut Vec<u64>, pos_ms: u64) {
    if let Some(existing) = markers
        .iter_mut()
        .find(|m| (**m).abs_diff(pos_ms) <= 6_000)
    {
        *existing = (*existing + pos_ms) / 2;
        return;
    }
    if markers.len() < MAX_DROP_MARKERS {
        markers.push(pos_ms);
        markers.sort_unstable();
    }
}

fn window_energy_avg(bins: &[TrackBin], start: usize, end_incl: usize) -> Option<f32> {
    if start >= bins.len() {
        return None;
    }
    let hi = end_incl.min(bins.len() - 1);
    let mut sum = 0.0f32;
    let mut cnt = 0usize;
    for b in &bins[start..=hi] {
        if b.n > 0 {
            sum += b.e as f32 / 255.0;
            cnt += 1;
        }
    }
    if cnt == 0 {
        None
    } else {
        Some(sum / cnt as f32)
    }
}

pub fn parse_ai_profile_json(raw: &str, duration_ms: u64) -> Option<AiTrackProfile> {
    let trimmed = raw.trim();
    let stripped = if let Some(after_open) = trimmed.strip_prefix("```") {
        let body = after_open
            .strip_prefix("json")
            .or_else(|| after_open.strip_prefix("JSON"))
            .unwrap_or(after_open)
            .trim();
        body.strip_suffix("```").unwrap_or(body).trim()
    } else {
        trimmed
    };
    let json_slice = if let (Some(i), Some(j)) = (stripped.find('{'), stripped.rfind('}')) {
        if j >= i {
            &stripped[i..=j]
        } else {
            stripped
        }
    } else {
        return None;
    };

    let val: Value = serde_json::from_str(json_slice).ok()?;
    let genre = val
        .get("genre")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let energy_class = val
        .get("energy_class")
        .and_then(Value::as_str)
        .unwrap_or("medium")
        .trim()
        .to_lowercase();
    let drop_sensitivity = val
        .get("drop_sensitivity")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .unwrap_or(1.0)
        .clamp(0.65, 1.35);
    let speed_bias = val
        .get("speed_bias")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .unwrap_or(1.0)
        .clamp(0.70, 1.30);
    let est_bpm = val
        .get("est_bpm")
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .filter(|v| v.is_finite() && (70.0..=190.0).contains(v));

    let max_sec = if duration_ms > 0 {
        (duration_ms as f32 / 1000.0).min(1800.0)
    } else {
        1800.0
    };
    let mut climax_sec: Vec<f32> = val
        .get("climax_sec")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_f64)
                .map(|v| v as f32)
                .filter(|v| v.is_finite() && *v >= 0.0 && *v <= max_sec)
                .collect()
        })
        .unwrap_or_default();
    climax_sec.sort_by(f32::total_cmp);
    climax_sec.truncate(12);

    Some(AiTrackProfile {
        genre,
        energy_class,
        drop_sensitivity,
        speed_bias,
        est_bpm,
        climax_sec,
    })
}

struct PendingProfileRequest {
    key: String,
    artist: String,
    title: String,
    duration_ms: u64,
    prompt_lines: Vec<(u64, String)>,
    ready_at: Instant,
}

struct ProfilerShared {
    enabled: bool,
    provider: SttProvider,
    gemini_key: String,
    groq_key: String,
    pending: Option<PendingProfileRequest>,
    completed: Vec<(String, String, String, u64, AiTrackProfile)>,
}

impl Default for ProfilerShared {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: SttProvider::Groq,
            gemini_key: String::new(),
            groq_key: String::new(),
            pending: None,
            completed: Vec::new(),
        }
    }
}

pub struct AiTrackProfiler {
    state: Arc<Mutex<ProfilerShared>>,
}

impl AiTrackProfiler {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(ProfilerShared::default()));
        let bg = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("pulsescope-track-ai".to_string())
            .spawn(move || profiler_loop(bg));
        Self { state }
    }

    pub fn configure(&self, enabled: bool, provider: SttProvider, gemini_key: &str, groq_key: &str) {
        if let Ok(mut g) = self.state.lock() {
            g.enabled = enabled;
            g.provider = provider;
            g.gemini_key = gemini_key.trim().to_string();
            g.groq_key = groq_key.trim().to_string();
            if !enabled {
                g.pending = None;
            }
        }
    }

    pub fn request_track(
        &self,
        key: String,
        artist: String,
        title: String,
        duration_ms: u64,
        prompt_lines: Vec<(u64, String)>,
    ) {
        if key.is_empty() || title.trim().is_empty() {
            return;
        }
        if let Ok(mut g) = self.state.lock() {
            if !g.enabled {
                return;
            }
            let same_pending = g
                .pending
                .as_ref()
                .is_some_and(|p| p.key == key);
            if same_pending {
                if let Some(p) = g.pending.as_mut() {
                    if !prompt_lines.is_empty() && p.prompt_lines.is_empty() {
                        p.prompt_lines = prompt_lines;
                        p.ready_at = Instant::now();
                    }
                    if duration_ms > p.duration_ms {
                        p.duration_ms = duration_ms;
                    }
                }
            } else {
                let ready_at = if prompt_lines.is_empty() {
                    Instant::now() + AI_PROMPT_DELAY
                } else {
                    Instant::now()
                };
                g.pending = Some(PendingProfileRequest {
                    key,
                    artist,
                    title,
                    duration_ms,
                    prompt_lines,
                    ready_at,
                });
            }
        }
    }

    pub fn take_completed(&self) -> Vec<(String, String, String, u64, AiTrackProfile)> {
        let Ok(mut g) = self.state.lock() else {
            return Vec::new();
        };
        std::mem::take(&mut g.completed)
    }
}

fn effective_env_key(configured: &str, env_name: &str) -> String {
    let t = configured.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    env::var(env_name)
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn build_profiler_prompt(req: &PendingProfileRequest) -> String {
    let dur_s = req.duration_ms / 1000;
    let mut out = format!(
        "Analyze this music track for a real-time audio visualizer reaction profile.\n\
Artist: {}\nTitle: {}\nDurationSec: {dur_s}\n\
Return STRICT JSON with keys:\n\
- genre (string)\n\
- energy_class (\"calm\" | \"medium\" | \"hype\")\n\
- drop_sensitivity (number 0.65..1.35; lower for slow ballads, higher for EDM/phonk/trap/rock bangers)\n\
- speed_bias (number 0.70..1.30; animation tempo bias)\n\
- est_bpm (number 70..190 or null)\n\
- climax_sec (array of up to 12 timestamps in seconds where choruses/drops start, empty if unsure)\n",
        req.artist.trim(),
        req.title.trim()
    );
    if !req.prompt_lines.is_empty() {
        out.push_str("Synced lyrics excerpts:\n");
        for (ms, text) in &req.prompt_lines {
            out.push_str(&format!("[{}s] {text}\n", ms / 1000));
        }
    }
    out
}

fn profiler_loop(state: Arc<Mutex<ProfilerShared>>) {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    let mut attempted_keys: HashSet<String> = HashSet::new();
    let mut use_groq_fallback = false;
    let mut use_gemini_fallback = false;

    loop {
        thread::sleep(Duration::from_millis(400));
        let job = state.lock().ok().and_then(|mut g| {
            if !g.enabled {
                return None;
            }
            let ready = g
                .pending
                .as_ref()
                .is_some_and(|p| Instant::now() >= p.ready_at);
            if !ready {
                return None;
            }
            let req = g.pending.take()?;
            if attempted_keys.contains(&req.key) {
                return None;
            }
            let key = match g.provider {
                SttProvider::Groq => effective_env_key(&g.groq_key, "GROQ_API_KEY"),
                SttProvider::Gemini => effective_env_key(&g.gemini_key, "GEMINI_API_KEY"),
            };
            if key.is_empty() {
                return None;
            }
            Some((g.provider, key, req))
        });

        let Some((provider, api_key, req)) = job else {
            continue;
        };
        if attempted_keys.len() > 256 {
            attempted_keys.clear();
        }
        attempted_keys.insert(req.key.clone());

        let prompt = build_profiler_prompt(&req);
        let raw_text = match provider {
            SttProvider::Groq => {
                let model = if use_groq_fallback {
                    "llama-3.1-8b-instant"
                } else {
                    "llama-3.3-70b-versatile"
                };
                let body = json!({
                    "model": model,
                    "response_format": { "type": "json_object" },
                    "temperature": 0.1,
                    "max_tokens": 280,
                    "messages": [
                        { "role": "system", "content": "You output only compact valid JSON matching the requested schema." },
                        { "role": "user", "content": prompt }
                    ]
                });
                let auth = format!("Bearer {api_key}");
                match agent
                    .post("https://api.groq.com/openai/v1/chat/completions")
                    .set("Authorization", &auth)
                    .set("Content-Type", "application/json")
                    .send_json(body)
                {
                    Ok(resp) => resp
                        .into_json::<Value>()
                        .ok()
                        .and_then(|v| {
                            v.get("choices")
                                .and_then(Value::as_array)
                                .and_then(|a| a.first())
                                .and_then(|c| c.get("message"))
                                .and_then(|m| m.get("content"))
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        }),
                    Err(ureq::Error::Status(400 | 404, _)) if !use_groq_fallback => {
                        use_groq_fallback = true;
                        attempted_keys.remove(&req.key);
                        None
                    }
                    Err(_) => None,
                }
            }
            SttProvider::Gemini => {
                let model = if use_gemini_fallback {
                    "gemini-4-hydrogen"
                } else {
                    "gemini-3.8-flash"
                };
                let body = json!({
                    "model": model,
                    "input": prompt,
                    "response_format": {
                        "type": "text",
                        "mime_type": "application/json",
                        "schema": {
                            "type": "object",
                            "properties": {
                                "genre": { "type": "string" },
                                "energy_class": { "type": "string" },
                                "drop_sensitivity": { "type": "number" },
                                "speed_bias": { "type": "number" },
                                "est_bpm": { "type": ["number", "null"] },
                                "climax_sec": {
                                    "type": "array",
                                    "items": { "type": "number" }
                                }
                            },
                            "required": ["genre", "energy_class", "drop_sensitivity", "speed_bias", "climax_sec"]
                        }
                    }
                });
                match agent
                    .post("https://generativelanguage.googleapis.com/v1beta/interactions")
                    .set("x-goog-api-key", &api_key)
                    .set("Api-Revision", "2026-05-20")
                    .set("Content-Type", "application/json")
                    .send_json(body)
                {
                    Ok(resp) => resp
                        .into_json::<Value>()
                        .ok()
                        .map(|v| crate::gemini_stt::parse_interaction_text(&v))
                        .filter(|s| !s.is_empty()),
                    Err(ureq::Error::Status(400 | 404, _)) if !use_gemini_fallback => {
                        use_gemini_fallback = true;
                        attempted_keys.remove(&req.key);
                        None
                    }
                    Err(_) => None,
                }
            }
        };

        if let Some(profile) = raw_text
            .as_deref()
            .and_then(|txt| parse_ai_profile_json(txt, req.duration_ms))
        {
            if let Ok(mut g) = state.lock() {
                g.completed.push((
                    req.key,
                    req.artist,
                    req.title,
                    req.duration_ms,
                    profile,
                ));
            }
        }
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
                    learned_bpm: Some(128.0),
                    bpm_confidence: 0.75,
                    peak_db: -8.5,
                    peak_low_db: -11.0,
                    drop_markers_ms: vec![32_000],
                    bins: vec![TrackBin { e: 120, d: 180, l: -12, n: 2 }],
                    ai_profile: None,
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
    fn track_memory_learns_drops_and_emits_lookahead_guidance() {
        let mut store = TrackMemoryStore::load_from_path(PathBuf::from("unused_test_mem.json"));
        let key = normalize_track_key("DJ", "Banger");
        for sec in 0..38u64 {
            let is_drop = sec >= 32;
            let sample = TrackSample {
                energy: if is_drop { 0.92 } else { 0.25 },
                drop_intensity: if is_drop { 0.90 } else { 0.12 },
                drop_erupted: sec == 32,
                total_db: if is_drop { -6.0 } else { -18.0 },
                low_db: if is_drop { -8.0 } else { -24.0 },
                bpm: 140.0,
                bpm_conf: 0.80,
                music_confidence: 0.90,
                is_silent: false,
            };
            store.record_sample(&key, "DJ", "Banger", 180_000, sec * 1000, sample);
        }
        store.on_track_started(&key, "DJ", "Banger", 180_000);

        let cfg = MusicAiConfig::default();
        let g_before = store.build_guidance(&key, 30_500, None, None, &cfg);
        assert!(g_before.known_peak_db.is_some_and(|db| (db + 6.0).abs() < 0.5));
        assert!(g_before.known_bpm.is_some_and(|b| (b - 140.0).abs() < 1.0));
        assert!(g_before.drop_eta_confident);
        assert!(
            g_before.drop_eta_sec.is_some_and(|e| (e - 1.5).abs() < 0.1),
            "eta={:?}",
            g_before.drop_eta_sec
        );
        assert!(
            g_before.future_energy_delta > 0.35,
            "future_energy_delta={}",
            g_before.future_energy_delta
        );
    }

    #[test]
    fn ai_profile_json_parser_clamps_and_strips_fences() {
        let plain = r#"{"genre":"phonk","energy_class":"hype","drop_sensitivity":2.5,"speed_bias":0.2,"est_bpm":138,"climax_sec":[90,25.5,400,-5]}"#;
        let p = parse_ai_profile_json(plain, 180_000).unwrap();
        assert_eq!(p.genre, "phonk");
        assert!((p.drop_sensitivity - 1.35).abs() < 1e-4);
        assert!((p.speed_bias - 0.70).abs() < 1e-4);
        assert_eq!(p.est_bpm, Some(138.0));
        assert_eq!(p.climax_sec, vec![25.5, 90.0]);

        let fenced = "```json\n{\"genre\":\"ballad\",\"energy_class\":\"calm\",\"drop_sensitivity\":0.75,\"speed_bias\":0.85,\"est_bpm\":null,\"climax_sec\":[]}\n```";
        let p2 = parse_ai_profile_json(fenced, 200_000).unwrap();
        assert_eq!(p2.genre, "ballad");
        assert_eq!(p2.est_bpm, None);
        assert!(p2.climax_sec.is_empty());

        assert!(parse_ai_profile_json("not json at all", 180_000).is_none());
    }
}
