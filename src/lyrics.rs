use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LYRICS_CACHE_VERSION: u32 = 1;
const LYRICS_CACHE_MAX_FILES: usize = 250;
const LYRICS_FOUND_TTL_SECS: u64 = 30 * 86_400;
const LYRICS_MISS_TTL_SECS: u64 = 2 * 86_400;

#[derive(Debug, Clone, Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "trackName")]
    track_name: Option<String>,
    #[serde(rename = "artistName")]
    artist_name: Option<String>,
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    duration: Option<f64>,
    instrumental: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedLine {
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub text: String,
    pub words: Vec<(u64, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricsWindow {
    pub prev: String,
    pub current: String,
    pub next: String,
    pub line_id: u64,
    pub progress: f32,
    pub words_progress: Vec<(String, f32)>,
    pub active_word_idx: usize,
    pub word_pulse: f32,
    pub has_word_timing: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
enum TrackLyrics {
    #[default]
    Empty,
    Synced {
        lines: Vec<SyncedLine>,
        ms_per_unit: f32,
    },
    Plain {
        lines: Vec<String>,
        fallback_duration_ms: u64,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricStructure {
    pub track_key: String,
    pub has_synced: bool,
    pub instrumental_gaps: Vec<(u64, u64)>,
    pub chorus_spans: Vec<(u64, u64)>,
    pub line_starts_ms: Vec<u64>,
    pub prompt_lines: Vec<(u64, String)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LyricMoment {
    pub has_synced: bool,
    pub in_chorus: bool,
    pub chorus_eta_sec: Option<f32>,
    pub in_instrumental: bool,
    pub instrumental_eta_sec: Option<f32>,
    pub vocal_density: f32,
}

impl LyricStructure {
    pub fn from_synced_lines(track_key: String, lines: &[SyncedLine], duration_ms: u64) -> Self {
        if lines.is_empty() {
            return Self {
                track_key,
                ..Default::default()
            };
        }
        let ms_per_unit = compute_track_ms_per_unit(lines);
        let mut instrumental_gaps = Vec::new();
        let mut line_starts_ms = Vec::with_capacity(lines.len());
        let mut norm_lines: Vec<String> = Vec::with_capacity(lines.len());

        for (i, line) in lines.iter().enumerate() {
            line_starts_ms.push(line.start_ms);
            let tokens = tokenize_lower(&line.text);
            let norm = if tokens.len() >= 2 && line.text.chars().count() >= 8 {
                tokens.join(" ")
            } else {
                String::new()
            };
            norm_lines.push(norm);

            let next_start = lines.get(i + 1).map(|l| l.start_ms);
            if let Some(next_ms) = next_start {
                if let Some(explicit_end) = line.end_ms {
                    if next_ms.saturating_sub(explicit_end) >= 5_000 {
                        instrumental_gaps.push((explicit_end, next_ms));
                    }
                } else {
                    let span = next_ms.saturating_sub(line.start_ms);
                    let sing_dur =
                        adaptive_singing_duration_ms(&line.text, span, None, line.start_ms, ms_per_unit);
                    let est_end = line.start_ms.saturating_add(sing_dur).min(next_ms);
                    if next_ms.saturating_sub(est_end) >= 6_500 {
                        instrumental_gaps.push((est_end, next_ms));
                    }
                }
            } else if duration_ms > line.start_ms {
                let rem = duration_ms.saturating_sub(line.start_ms);
                let sing_dur =
                    adaptive_singing_duration_ms(&line.text, rem, line.end_ms, line.start_ms, ms_per_unit);
                let est_end = line
                    .end_ms
                    .unwrap_or_else(|| line.start_ms.saturating_add(sing_dur))
                    .min(duration_ms);
                if duration_ms.saturating_sub(est_end) >= 10_000 {
                    instrumental_gaps.push((est_end, duration_ms));
                }
            }
        }

        // Detect repeated multi-line or repeated-hook chorus spans (>= 15s apart).
        let mut occurrences: HashMap<&str, (u64, u64, usize)> = HashMap::new();
        for (idx, norm) in norm_lines.iter().enumerate() {
            if norm.is_empty() {
                continue;
            }
            let start = lines[idx].start_ms;
            occurrences
                .entry(norm.as_str())
                .and_modify(|entry| {
                    entry.0 = entry.0.min(start);
                    entry.1 = entry.1.max(start);
                    entry.2 += 1;
                })
                .or_insert((start, start, 1));
        }
        let is_repeated: Vec<bool> = norm_lines
            .iter()
            .map(|norm| {
                if norm.is_empty() {
                    return false;
                }
                occurrences
                    .get(norm.as_str())
                    .is_some_and(|&(min_s, max_s, cnt)| cnt >= 2 && max_s.saturating_sub(min_s) >= 15_000)
            })
            .collect();

        let mut chorus_spans = Vec::new();
        let mut run_start: Option<u64> = None;
        let mut run_last_start: u64 = 0;
        let mut run_end: u64 = 0;
        let mut run_count: usize = 0;

        let flush_run = |spans: &mut Vec<(u64, u64)>, rs: &mut Option<u64>, re: u64, cnt: &mut usize| {
            if let Some(s) = rs.take() {
                if *cnt >= 2 || re.saturating_sub(s) >= 6_000 {
                    spans.push((s, re));
                }
            }
            *cnt = 0;
        };

        for (i, &rep) in is_repeated.iter().enumerate() {
            if !rep {
                continue;
            }
            let start = lines[i].start_ms;
            let next_end = lines[i]
                .end_ms
                .or_else(|| lines.get(i + 1).map(|l| l.start_ms))
                .unwrap_or_else(|| start.saturating_add(3_500));
            let line_end = next_end.min(start.saturating_add(8_000)).max(start.saturating_add(1_000));
            if let Some(_rs) = run_start {
                if start.saturating_sub(run_last_start) <= 8_000 {
                    run_last_start = start;
                    run_end = run_end.max(line_end);
                    run_count += 1;
                } else {
                    flush_run(&mut chorus_spans, &mut run_start, run_end, &mut run_count);
                    run_start = Some(start);
                    run_last_start = start;
                    run_end = line_end;
                    run_count = 1;
                }
            } else {
                run_start = Some(start);
                run_last_start = start;
                run_end = line_end;
                run_count = 1;
            }
        }
        flush_run(&mut chorus_spans, &mut run_start, run_end, &mut run_count);

        // Evenly sample up to 40 lines for optional AI track profiling.
        let max_prompt = 40usize;
        let mut prompt_lines = Vec::with_capacity(lines.len().min(max_prompt));
        if lines.len() <= max_prompt {
            for line in lines {
                prompt_lines.push((line.start_ms, truncate_chars(&line.text, 80)));
            }
        } else {
            let last_idx = lines.len() - 1;
            for slot in 0..max_prompt {
                let idx = (slot * last_idx) / (max_prompt - 1);
                let line = &lines[idx];
                prompt_lines.push((line.start_ms, truncate_chars(&line.text, 80)));
            }
        }

        Self {
            track_key,
            has_synced: true,
            instrumental_gaps,
            chorus_spans,
            line_starts_ms,
            prompt_lines,
        }
    }

    pub fn moment_at(&self, pos_ms: u64) -> LyricMoment {
        if !self.has_synced {
            return LyricMoment::default();
        }
        let mut in_chorus = false;
        let mut chorus_eta_sec: Option<f32> = None;
        for &(s, e) in &self.chorus_spans {
            if pos_ms >= s && pos_ms < e {
                in_chorus = true;
                break;
            }
            if s > pos_ms {
                let diff = s - pos_ms;
                if diff <= 3_500 {
                    let eta = diff as f32 / 1000.0;
                    chorus_eta_sec = Some(chorus_eta_sec.map_or(eta, |prev| prev.min(eta)));
                }
            }
        }

        let mut in_instrumental = false;
        let mut instrumental_eta_sec: Option<f32> = None;
        for &(s, e) in &self.instrumental_gaps {
            if pos_ms >= s && pos_ms < e {
                in_instrumental = true;
                break;
            }
            if s > pos_ms {
                let diff = s - pos_ms;
                if diff <= 3_000 {
                    let eta = diff as f32 / 1000.0;
                    instrumental_eta_sec =
                        Some(instrumental_eta_sec.map_or(eta, |prev| prev.min(eta)));
                }
            }
        }

        let lo = pos_ms.saturating_sub(3_000);
        let hi = pos_ms.saturating_add(3_000);
        let i0 = self.line_starts_ms.partition_point(|&t| t < lo);
        let i1 = self.line_starts_ms.partition_point(|&t| t <= hi);
        let count = i1.saturating_sub(i0);
        let vocal_density = (count as f32 / 4.0).clamp(0.0, 1.0);

        LyricMoment {
            has_synced: true,
            in_chorus,
            chorus_eta_sec,
            in_instrumental,
            instrumental_eta_sec,
            vocal_density,
        }
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{out}…")
    } else {
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LyricsSourceStatus {
    #[default]
    Idle,
    Searching,
    Synced,
    SyncedCached,
    Plain,
    PlainCached,
    NotFound,
    NotFoundCached,
}

impl LyricsSourceStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Ожидание трека",
            Self::Searching => "Поиск в LRCLIB…",
            Self::Synced => "LRCLIB: синхронно",
            Self::SyncedCached => "Кэш: синхронно",
            Self::Plain => "LRCLIB: обычный текст",
            Self::PlainCached => "Кэш: обычный текст",
            Self::NotFound => "LRCLIB: не найдено",
            Self::NotFoundCached => "Кэш: не найдено",
        }
    }
}

struct SharedState {
    enabled: bool,
    desired_raw_key: String,
    desired_cache_key: String,
    desired_artist: String,
    desired_title: String,
    desired_duration_ms: u64,
    active_key: String,
    active_lyrics: TrackLyrics,
    structure: LyricStructure,
    structure_rev: u64,
    status: LyricsSourceStatus,
    clear_cache_rev: u64,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            enabled: true,
            desired_raw_key: String::new(),
            desired_cache_key: String::new(),
            desired_artist: String::new(),
            desired_title: String::new(),
            desired_duration_ms: 0,
            active_key: String::new(),
            active_lyrics: TrackLyrics::Empty,
            structure: LyricStructure::default(),
            structure_rev: 0,
            status: LyricsSourceStatus::Idle,
            clear_cache_rev: 0,
        }
    }
}

pub struct LyricsMonitor {
    state: Arc<Mutex<SharedState>>,
}

impl LyricsMonitor {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(SharedState::default()));
        let bg = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("pulsescope-lrclib".to_string())
            .spawn(move || worker_loop(bg));
        Self { state }
    }

    pub fn update_track(&self, artist: &str, title: &str, duration_ms: u64, enabled: bool) {
        let a = artist.trim();
        let t = title.trim();
        let raw_key = if t.is_empty() {
            String::new()
        } else {
            format!("{}||{}", a.to_lowercase(), t.to_lowercase())
        };
        let (norm_artist, norm_title) = normalize_track_identity(a, t);
        let cache_key = if norm_title.is_empty() {
            String::new()
        } else {
            format!(
                "{}||{}",
                fold_cyrillic(&primary_artist(&norm_artist)),
                fold_cyrillic(&clean_track_title(&norm_title))
            )
        };
        if let Ok(mut guard) = self.state.lock() {
            guard.enabled = enabled;
            if guard.desired_raw_key != raw_key {
                let same_norm = !cache_key.is_empty() && guard.desired_cache_key == cache_key;
                guard.desired_raw_key = raw_key;
                guard.desired_cache_key = cache_key;
                guard.desired_artist = norm_artist;
                guard.desired_title = norm_title;
                guard.desired_duration_ms = duration_ms;
                if !same_norm {
                    guard.active_lyrics = TrackLyrics::Empty;
                    guard.structure = LyricStructure::default();
                    guard.status = if guard.desired_cache_key.is_empty() {
                        LyricsSourceStatus::Idle
                    } else {
                        LyricsSourceStatus::Searching
                    };
                } else {
                    guard.structure.track_key = guard.desired_raw_key.clone();
                }
                guard.structure_rev = guard.structure_rev.wrapping_add(1);
            } else if duration_ms > 0 && guard.desired_duration_ms == 0 {
                guard.desired_duration_ms = duration_ms;
            }
        }
    }

    pub fn status(&self) -> LyricsSourceStatus {
        self.state
            .lock()
            .map(|g| {
                if !g.enabled || g.desired_cache_key.is_empty() {
                    LyricsSourceStatus::Idle
                } else {
                    g.status
                }
            })
            .unwrap_or(LyricsSourceStatus::Idle)
    }

    pub fn clear_disk_cache(&self) -> usize {
        let dir = lyrics_cache_dir();
        let mut removed = 0usize;
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("json")
                    && fs::remove_file(&p).is_ok()
                {
                    removed += 1;
                }
            }
        }
        if let Ok(mut g) = self.state.lock() {
            g.clear_cache_rev = g.clear_cache_rev.wrapping_add(1);
            if !g.desired_cache_key.is_empty() {
                g.status = LyricsSourceStatus::Searching;
            }
        }
        removed
    }

    pub fn retry_current_track(&self) {
        let key_opt = self.state.lock().ok().and_then(|mut g| {
            if !g.enabled || g.desired_cache_key.is_empty() {
                return None;
            }
            let key = g.desired_cache_key.clone();
            g.status = LyricsSourceStatus::Searching;
            g.clear_cache_rev = g.clear_cache_rev.wrapping_add(1);
            Some(key)
        });
        if let Some(key) = key_opt {
            let path = lyrics_cache_dir().join(lyrics_cache_filename(&key));
            let _ = fs::remove_file(&path);
        }
    }

    pub fn structure_if_changed(&self, last_rev: &mut u64) -> Option<LyricStructure> {
        let guard = self.state.lock().ok()?;
        if guard.structure_rev == *last_rev {
            return None;
        }
        *last_rev = guard.structure_rev;
        Some(guard.structure.clone())
    }

    pub fn current_window(&self, pos_ms: u64, duration_ms: u64, offset_ms: i32) -> LyricsWindow {
        let Ok(guard) = self.state.lock() else {
            return LyricsWindow::default();
        };
        if !guard.enabled {
            return LyricsWindow::default();
        }
        let adjusted_pos = (pos_ms as i64 + offset_ms as i64).max(0) as u64;
        match &guard.active_lyrics {
            TrackLyrics::Empty => LyricsWindow::default(),
            TrackLyrics::Synced { lines, ms_per_unit } => {
                active_lrc_window(lines, *ms_per_unit, adjusted_pos, duration_ms)
            }
            TrackLyrics::Plain {
                lines,
                fallback_duration_ms,
            } => {
                let effective_dur = if duration_ms >= 10_000 {
                    duration_ms
                } else {
                    *fallback_duration_ms
                };
                active_plain_window(lines, adjusted_pos, effective_dur)
            }
        }
    }
}

enum FetchOutcome {
    Found { lyrics: TrackLyrics, has_synced: bool, had_duration: bool },
    NotFound { had_duration: bool },
    TransientError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskLyricsEntry {
    version: u32,
    key: String,
    cached_at_unix: u64,
    has_synced: bool,
    had_duration: bool,
    lyrics: TrackLyrics,
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn lyrics_cache_dir() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata).join("pulsescope").join("lyrics_cache")
    } else {
        PathBuf::from("pulsescope_lyrics_cache")
    }
}

fn lyrics_cache_filename(cache_key: &str) -> String {
    // Deterministic FNV-1a 64-bit hex hash avoids invalid Windows path chars.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in cache_key.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}.json")
}

fn is_disk_entry_fresh(entry: &DiskLyricsEntry, expected_key: &str, now_unix: u64) -> bool {
    if entry.version != LYRICS_CACHE_VERSION || entry.key != expected_key {
        return false;
    }
    let ttl = match entry.lyrics {
        TrackLyrics::Empty => LYRICS_MISS_TTL_SECS,
        _ => LYRICS_FOUND_TTL_SECS,
    };
    now_unix.saturating_sub(entry.cached_at_unix) < ttl
}

fn load_disk_cache_in(dir: &Path, cache_key: &str, now_unix: u64) -> Option<(TrackLyrics, bool, bool)> {
    let path = dir.join(lyrics_cache_filename(cache_key));
    let raw = fs::read_to_string(&path).ok()?;
    let entry: DiskLyricsEntry = serde_json::from_str(&raw).ok()?;
    if !is_disk_entry_fresh(&entry, cache_key, now_unix) {
        let _ = fs::remove_file(&path);
        return None;
    }
    Some((entry.lyrics, entry.has_synced, entry.had_duration))
}

fn prune_disk_cache_dir(dir: &Path, max_files: usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let modified = e.metadata().ok()?.modified().ok().unwrap_or(UNIX_EPOCH);
            Some((modified, p))
        })
        .collect();
    if files.len() <= max_files {
        return;
    }
    files.sort_by_key(|(m, _)| *m);
    let drop_n = files.len() - max_files;
    for (_, p) in files.into_iter().take(drop_n) {
        let _ = fs::remove_file(p);
    }
}

fn save_disk_cache_in(
    dir: &Path,
    cache_key: &str,
    lyrics: &TrackLyrics,
    has_synced: bool,
    had_duration: bool,
    now_unix: u64,
) {
    if cache_key.is_empty() {
        return;
    }
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let entry = DiskLyricsEntry {
        version: LYRICS_CACHE_VERSION,
        key: cache_key.to_string(),
        cached_at_unix: now_unix,
        has_synced,
        had_duration,
        lyrics: lyrics.clone(),
    };
    let Ok(json) = serde_json::to_string(&entry) else {
        return;
    };
    let fname = lyrics_cache_filename(cache_key);
    let target = dir.join(&fname);
    let tmp = dir.join(format!(".{fname}.tmp"));
    if fs::write(&tmp, json).is_ok() {
        if target.exists() {
            let _ = fs::remove_file(&target);
        }
        let _ = fs::rename(&tmp, &target);
        prune_disk_cache_dir(dir, LYRICS_CACHE_MAX_FILES);
    }
}

fn worker_loop(state: Arc<Mutex<SharedState>>) {
    let mut cache: HashMap<String, (TrackLyrics, bool, bool)> = HashMap::new();
    let disk_dir = lyrics_cache_dir();
    let mut last_fetched_cache_key = String::new();
    let mut last_fetched_had_dur = false;
    let mut last_fetched_synced = false;
    let mut last_clear_rev = 0u64;

    loop {
        let req = state.lock().ok().and_then(|mut g| {
            if g.clear_cache_rev != last_clear_rev {
                last_clear_rev = g.clear_cache_rev;
                cache.clear();
                last_fetched_cache_key.clear();
                last_fetched_had_dur = false;
                last_fetched_synced = false;
            }
            if !g.enabled || g.desired_cache_key.is_empty() {
                return None;
            }
            let has_dur = g.desired_duration_ms >= 10_000;
            let same_key = g.desired_cache_key == last_fetched_cache_key;
            // Retry once real duration arrives if previous attempt lacked duration and didn't find synced lyrics
            let retry_for_dur = same_key && has_dur && !last_fetched_had_dur && !last_fetched_synced;
            if same_key && !retry_for_dur {
                None
            } else {
                g.status = LyricsSourceStatus::Searching;
                Some((
                    g.desired_raw_key.clone(),
                    g.desired_cache_key.clone(),
                    g.desired_artist.clone(),
                    g.desired_title.clone(),
                    g.desired_duration_ms,
                    retry_for_dur,
                ))
            }
        });

        let Some((raw_key, cache_key, artist, title, dur_ms, retry_for_dur)) = req else {
            thread::sleep(Duration::from_millis(300));
            continue;
        };

        let has_dur = dur_ms >= 10_000;
        let mut from_cache = false;
        let cached_opt = if retry_for_dur {
            None
        } else {
            cache
                .get(&cache_key)
                .cloned()
                .filter(|(_, synced, had_dur)| *synced || *had_dur || !has_dur)
                .or_else(|| {
                    load_disk_cache_in(&disk_dir, &cache_key, unix_now_secs())
                        .filter(|(_, synced, had_dur)| *synced || *had_dur || !has_dur)
                        .inspect(|val| {
                            if cache.len() > 96 {
                                cache.clear();
                            }
                            cache.insert(cache_key.clone(), val.clone());
                        })
                })
        };

        let result_opt = if let Some((lyrics, synced, had_dur)) = cached_opt {
            from_cache = true;
            Some((lyrics, synced, had_dur))
        } else {
            match fetch_lrclib(&artist, &title, dur_ms) {
                FetchOutcome::Found {
                    lyrics,
                    has_synced,
                    had_duration,
                } => {
                    if cache.len() > 96 {
                        cache.clear();
                    }
                    cache.insert(cache_key.clone(), (lyrics.clone(), has_synced, had_duration));
                    save_disk_cache_in(
                        &disk_dir,
                        &cache_key,
                        &lyrics,
                        has_synced,
                        had_duration,
                        unix_now_secs(),
                    );
                    Some((lyrics, has_synced, had_duration))
                }
                FetchOutcome::NotFound { had_duration } => {
                    if cache.len() > 96 {
                        cache.clear();
                    }
                    cache.insert(cache_key.clone(), (TrackLyrics::Empty, false, had_duration));
                    save_disk_cache_in(
                        &disk_dir,
                        &cache_key,
                        &TrackLyrics::Empty,
                        false,
                        had_duration,
                        unix_now_secs(),
                    );
                    Some((TrackLyrics::Empty, false, had_duration))
                }
                FetchOutcome::TransientError => {
                    // Do not poison cache or lock out retry on transient HTTP failure
                    None
                }
            }
        };

        last_fetched_cache_key = cache_key.clone();
        last_fetched_had_dur = has_dur;

        let Some((result, synced, _)) = result_opt else {
            // Brief backoff before allowing retry after a transient error
            last_fetched_cache_key.clear();
            thread::sleep(Duration::from_millis(1200));
            continue;
        };
        last_fetched_synced = synced;

        if let Ok(mut g) = state.lock() {
            if g.desired_cache_key == cache_key {
                let effective_dur = g.desired_duration_ms.max(dur_ms);
                let struct_key = if g.desired_raw_key.is_empty() {
                    raw_key
                } else {
                    g.desired_raw_key.clone()
                };
                let structure = match &result {
                    TrackLyrics::Synced { lines, .. } => {
                        LyricStructure::from_synced_lines(struct_key.clone(), lines, effective_dur)
                    }
                    _ => LyricStructure {
                        track_key: struct_key.clone(),
                        ..Default::default()
                    },
                };
                let status = match (&result, from_cache) {
                    (TrackLyrics::Synced { .. }, true) => LyricsSourceStatus::SyncedCached,
                    (TrackLyrics::Synced { .. }, false) => LyricsSourceStatus::Synced,
                    (TrackLyrics::Plain { .. }, true) => LyricsSourceStatus::PlainCached,
                    (TrackLyrics::Plain { .. }, false) => LyricsSourceStatus::Plain,
                    (TrackLyrics::Empty, true) => LyricsSourceStatus::NotFoundCached,
                    (TrackLyrics::Empty, false) => LyricsSourceStatus::NotFound,
                };
                g.active_key = struct_key;
                g.active_lyrics = result;
                g.structure = structure;
                g.status = status;
                g.structure_rev = g.structure_rev.wrapping_add(1);
            }
        }
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn response_to_lyrics(resp: &LrcLibResponse) -> TrackLyrics {
    if let Some(synced) = resp.synced_lyrics.as_deref() {
        let lines = parse_lrc_lines(synced);
        if !lines.is_empty() {
            let ms_per_unit = compute_track_ms_per_unit(&lines);
            return TrackLyrics::Synced { lines, ms_per_unit };
        }
    }
    if let Some(plain) = resp.plain_lyrics.as_deref() {
        let lines: Vec<String> = plain
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !(l.starts_with('[') && l.ends_with(']')))
            .map(str::to_string)
            .collect();
        if !lines.is_empty() {
            let fallback_duration_ms = resp
                .duration
                .filter(|d| d.is_finite() && *d > 0.0)
                .map(|d| (d * 1000.0).round() as u64)
                .unwrap_or(0);
            return TrackLyrics::Plain {
                lines,
                fallback_duration_ms,
            };
        }
    }
    TrackLyrics::Empty
}

fn fold_cyrillic(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ё' | 'Ё' => 'е',
            other => other.to_lowercase().next().unwrap_or(other),
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_artist_noise(artist: &str) -> String {
    let mut a = artist.trim();
    for suffix in [" - Topic", " – Topic", " — Topic", " VEVO", "VEVO", " Official Channel", " Official"] {
        if let Some(stripped) = a.strip_suffix(suffix) {
            let t = stripped.trim();
            if !t.is_empty() {
                a = t;
            }
        }
    }
    a.to_string()
}

fn primary_artist(artist: &str) -> String {
    let cleaned = strip_artist_noise(artist);
    let mut cut = cleaned.len();
    for sep in [",", ";", " feat.", " feat ", " ft.", " ft ", " featuring ", " & ", " x ", " × ", " / ", "/"] {
        if let Some(pos) = find_ascii_ci(&cleaned, sep) {
            if pos > 0 && pos < cut {
                cut = pos;
            }
        }
    }
    let out = cleaned[..cut].trim();
    if out.is_empty() {
        cleaned
    } else {
        out.to_string()
    }
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let nb = needle.as_bytes();
    if nb.is_empty() {
        return Some(0);
    }
    let hb = haystack.as_bytes();
    hb.windows(nb.len()).position(|w| w.eq_ignore_ascii_case(nb))
}

fn normalize_track_identity(artist: &str, title: &str) -> (String, String) {
    let mut a = strip_artist_noise(artist);
    let mut t = title.trim().to_string();

    if a.is_empty() {
        for sep in [" — ", " – ", " - "] {
            if let Some((left, right)) = t.split_once(sep) {
                let l = left.trim();
                let r = right.trim();
                if !l.is_empty() && !r.is_empty() {
                    a = strip_artist_noise(l);
                    t = r.to_string();
                    break;
                }
            }
        }
    } else {
        // Handle players like Liner/browser tabs that prepend "Artist - " onto the title
        let a_fold = fold_cyrillic(&a);
        for sep in [" — ", " – ", " - "] {
            if let Some((left, right)) = t.split_once(sep) {
                let l_fold = fold_cyrillic(left);
                if !l_fold.is_empty() && (l_fold == a_fold || l_fold == fold_cyrillic(&primary_artist(&a))) && !right.trim().is_empty() {
                    t = right.trim().to_string();
                    break;
                }
            }
        }
    }
    (a, t)
}

fn clean_track_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    for ch in title.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' if depth_paren > 0 => depth_paren -= 1,
            '[' => depth_brack += 1,
            ']' if depth_brack > 0 => depth_brack -= 1,
            _ if depth_paren == 0 && depth_brack == 0 => out.push(ch),
            _ => {}
        }
    }
    let mut cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for marker in [" feat. ", " feat ", " ft. ", " ft "] {
        if let Some(pos) = find_ascii_ci(&cleaned, marker) {
            if pos > 0 {
                cleaned = cleaned[..pos].trim().to_string();
                break;
            }
        }
    }
    for sep in [" - ", " – ", " — "] {
        if let Some((base, suffix)) = cleaned.rsplit_once(sep) {
            let sl = suffix.to_lowercase();
            let noisy = [
                "remaster",
                "single version",
                "radio edit",
                "album version",
                "bonus track",
                "deluxe",
                "explicit",
                "clean",
                "from \"",
                "from '",
                "ost",
                "soundtrack",
                "prod.",
                "official",
                "music video",
                "lyric",
                "audio",
                "202",
                "201",
                "200",
                "199",
            ];
            if !base.trim().is_empty() && noisy.iter().any(|n| sl.contains(n)) {
                cleaned = base.trim().to_string();
                break;
            }
        }
    }
    if cleaned.is_empty() {
        title.trim().to_string()
    } else {
        cleaned
    }
}

fn tokenize_lower(s: &str) -> Vec<String> {
    fold_cyrillic(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

fn score_lrclib_candidate(item: &LrcLibResponse, artist: &str, title: &str, duration_ms: u64) -> i32 {
    if item.instrumental == Some(true)
        && item.synced_lyrics.as_deref().unwrap_or("").trim().is_empty()
        && item.plain_lyrics.as_deref().unwrap_or("").trim().is_empty()
    {
        return -10_000;
    }

    let mut score = 0i32;
    let req_title = fold_cyrillic(title);
    let req_title_tokens = tokenize_lower(&clean_track_title(title));
    let cand_title_raw = item.track_name.as_deref().unwrap_or("");
    let cand_title = fold_cyrillic(cand_title_raw);
    let cand_title_tokens = tokenize_lower(&clean_track_title(cand_title_raw));
    if !req_title_tokens.is_empty() && !cand_title_tokens.is_empty() {
        let matched = req_title_tokens
            .iter()
            .filter(|t| cand_title_tokens.contains(*t))
            .count();
        let ratio = matched as f32 / req_title_tokens.len() as f32;
        if ratio >= 0.99 {
            score += 75;
            if cand_title_tokens.len() == req_title_tokens.len() {
                score += 15;
            }
        } else if ratio >= 0.5 {
            score += 30;
        } else {
            score -= 140;
        }
    }

    let req_artist_tokens = tokenize_lower(artist);
    let req_primary_tokens = tokenize_lower(&primary_artist(artist));
    let cand_artist = fold_cyrillic(item.artist_name.as_deref().unwrap_or(""));
    let cand_artist_tokens = tokenize_lower(&cand_artist);
    if !req_artist_tokens.is_empty() && !cand_artist_tokens.is_empty() {
        let prim_matched = req_primary_tokens
            .iter()
            .filter(|t| cand_artist_tokens.contains(*t))
            .count();
        let any_matched = req_artist_tokens
            .iter()
            .filter(|t| cand_artist_tokens.contains(*t))
            .count();
        if !req_primary_tokens.is_empty() && prim_matched == req_primary_tokens.len() {
            score += 60;
        } else if any_matched > 0 {
            score += 42;
        } else {
            score -= 110;
        }
    }

    // Penalize mismatched edition tags (slowed/live/remix/nightcore/etc.)
    const VARIANTS: &[&str] = &[
        "remix",
        "live",
        "slowed",
        "sped up",
        "speed up",
        "acoustic",
        "karaoke",
        "instrumental",
        "nightcore",
    ];
    for v in VARIANTS {
        let in_cand = cand_title.contains(v);
        let in_req = req_title.contains(v);
        if in_cand && !in_req {
            score -= 110;
        }
    }

    // Duration matching is critical for synced subtitle accuracy
    if duration_ms >= 10_000 {
        if let Some(d) = item.duration.filter(|d| d.is_finite() && *d > 0.0) {
            let diff_ms = ((d * 1000.0).round() as i64 - duration_ms as i64).abs();
            if diff_ms <= 2_500 {
                score += 120;
            } else if diff_ms <= 5_000 {
                score += 80;
            } else if diff_ms <= 10_000 {
                score += 30;
            } else if diff_ms > 30_000 {
                score -= 220;
            } else if diff_ms > 15_000 {
                score -= 100;
            }
        }
    }

    if let Some(synced) = item.synced_lyrics.as_deref() {
        if !synced.trim().is_empty() {
            score += 100;
            if synced.contains('<') && synced.contains('>') {
                score += 40;
            }
        }
    } else if let Some(plain) = item.plain_lyrics.as_deref() {
        if !plain.trim().is_empty() {
            score += 20;
        }
    } else {
        score -= 500;
    }

    score
}

fn fetch_lrclib(artist: &str, title: &str, duration_ms: u64) -> FetchOutcome {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(6))
        .user_agent(concat!("PulseScope/", env!("CARGO_PKG_VERSION"), " (https://github.com/Oleglog/pulsescope)"))
        .build();

    let (norm_artist, norm_title) = normalize_track_identity(artist, title);
    let prim_artist = primary_artist(&norm_artist);
    let cleaned_title = clean_track_title(&norm_title);
    let had_duration = duration_ms >= 10_000;

    let mut candidates: Vec<LrcLibResponse> = Vec::new();
    let mut any_http_ok = false;

    let try_get = |cands: &mut Vec<LrcLibResponse>, ok_flag: &mut bool, tn: &str, ar: &str| {
        if tn.is_empty() || ar.is_empty() {
            return;
        }
        let mut url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            url_encode(tn),
            url_encode(ar),
        );
        if had_duration {
            url.push_str(&format!("&duration={}", duration_ms / 1000));
        }
        match agent.get(&url).call() {
            Ok(resp) => {
                *ok_flag = true;
                if let Ok(parsed) = resp.into_json::<LrcLibResponse>() {
                    cands.push(parsed);
                }
            }
            Err(ureq::Error::Status(404, _)) => {
                *ok_flag = true;
            }
            Err(_) => {}
        }
    };

    let try_search = |cands: &mut Vec<LrcLibResponse>, ok_flag: &mut bool, url: String| {
        match agent.get(&url).call() {
            Ok(resp) => {
                *ok_flag = true;
                if let Ok(items) = resp.into_json::<Vec<LrcLibResponse>>() {
                    cands.extend(items);
                }
            }
            Err(ureq::Error::Status(404, _)) => {
                *ok_flag = true;
            }
            Err(_) => {}
        }
    };

    // 1. Exact /api/get
    try_get(&mut candidates, &mut any_http_ok, &norm_title, &norm_artist);
    // 2. Cleaned title + primary artist /api/get (fixes Yandex "Artist1, Artist2" and "(Remastered)")
    if cleaned_title != norm_title || prim_artist != norm_artist {
        try_get(&mut candidates, &mut any_http_ok, &cleaned_title, &prim_artist);
    }

    let has_strong_synced = |cands: &[LrcLibResponse]| {
        cands.iter().any(|c| {
            c.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty())
                && score_lrclib_candidate(c, &norm_artist, &norm_title, duration_ms) >= 180
        })
    };

    // 3. Structured search by track_name + artist_name
    if !has_strong_synced(&candidates) && !cleaned_title.is_empty() && !prim_artist.is_empty() {
        let url = format!(
            "https://lrclib.net/api/search?track_name={}&artist_name={}",
            url_encode(&cleaned_title),
            url_encode(&prim_artist),
        );
        try_search(&mut candidates, &mut any_http_ok, url);
    }

    // 4. Broad q search with primary artist + cleaned title
    if !has_strong_synced(&candidates) {
        let query = if prim_artist.is_empty() {
            cleaned_title.clone()
        } else {
            format!("{prim_artist} {cleaned_title}")
        };
        if !query.trim().is_empty() {
            let url = format!("https://lrclib.net/api/search?q={}", url_encode(&query));
            try_search(&mut candidates, &mut any_http_ok, url);
        }
    }

    // 5. Fallback title-only search when artist strings differ across players (translit/feat)
    let has_any_synced = candidates
        .iter()
        .any(|c| c.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty()));
    if !has_any_synced && !prim_artist.is_empty() && !cleaned_title.is_empty() {
        let url = format!("https://lrclib.net/api/search?q={}", url_encode(&cleaned_title));
        try_search(&mut candidates, &mut any_http_ok, url);
    }

    candidates.sort_by_key(|c| -score_lrclib_candidate(c, &norm_artist, &norm_title, duration_ms));
    for cand in &candidates {
        let sc = score_lrclib_candidate(cand, &norm_artist, &norm_title, duration_ms);
        if sc < 0 {
            continue;
        }
        let lyr = response_to_lyrics(cand);
        if !matches!(lyr, TrackLyrics::Empty) {
            let has_synced = matches!(lyr, TrackLyrics::Synced { .. });
            return FetchOutcome::Found {
                lyrics: lyr,
                has_synced,
                had_duration,
            };
        }
    }

    if any_http_ok {
        FetchOutcome::NotFound { had_duration }
    } else {
        FetchOutcome::TransientError
    }
}

fn parse_inline_words(raw: &str, line_start_ms: u64, offset_ms: i64) -> (String, Vec<(u64, String)>) {
    let mut words: Vec<(u64, String)> = Vec::new();
    let mut clean = String::with_capacity(raw.len());
    let mut found_tag = false;
    let mut cur_ms = line_start_ms;
    let mut seg = String::new();
    let mut rest = raw;

    while let Some(open) = rest.find('<') {
        let before = &rest[..open];
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('>') else {
            break;
        };
        let tag = &after_open[..close];
        if let Some(raw_ms) = parse_lrc_timestamp(tag) {
            let ms = (raw_ms as i64 - offset_ms).max(0) as u64;
            if !before.is_empty() {
                seg.push_str(before);
                clean.push_str(before);
            }
            if found_tag || !seg.is_empty() {
                words.push((cur_ms, std::mem::take(&mut seg)));
            }
            found_tag = true;
            cur_ms = ms;
            rest = &after_open[close + 1..];
        } else {
            let chunk_end = open + 1 + close + 1;
            seg.push_str(&rest[..chunk_end]);
            clean.push_str(&rest[..chunk_end]);
            rest = &rest[chunk_end..];
        }
    }

    if !found_tag {
        return (raw.trim().to_string(), Vec::new());
    }

    if !rest.is_empty() {
        seg.push_str(rest);
        clean.push_str(rest);
    }
    words.push((cur_ms, seg));

    let normalized = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    (normalized, words)
}

fn parse_offset_tag(tag: &str) -> Option<i64> {
    let rest = tag.strip_prefix("offset:")?.trim();
    rest.parse::<i64>().ok()
}

fn validate_inline_words(words: Vec<(u64, String)>) -> Vec<(u64, String)> {
    let non_empty = words.iter().filter(|(_, s)| !s.trim().is_empty()).count();
    if non_empty < 2 {
        return Vec::new();
    }
    for pair in words.windows(2) {
        if pair[1].0 < pair[0].0 {
            return Vec::new();
        }
    }
    let first = words.first().map(|(t, _)| *t).unwrap_or(0);
    let last = words.last().map(|(t, _)| *t).unwrap_or(0);
    if last <= first.saturating_add(100) {
        return Vec::new();
    }
    words
}

pub fn parse_lrc_lines(raw: &str) -> Vec<SyncedLine> {
    let mut offset_ms: i64 = 0;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if let Some(val) = parse_offset_tag(inner) {
                offset_ms = val;
            }
        }
    }

    let shift_ts = |ms: u64| -> u64 { (ms as i64 - offset_ms).max(0) as u64 };

    let mut out = Vec::new();
    let mut breaks: Vec<u64> = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..end];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                stamps.push(shift_ts(ms));
                rest = rest[end + 1..].trim_start();
            } else {
                break;
            }
        }
        if stamps.is_empty() {
            continue;
        }
        let body = rest.trim();
        if body.is_empty() {
            breaks.extend(stamps);
            continue;
        }
        for ms in stamps {
            let (text, raw_words) = parse_inline_words(body, ms, offset_ms);
            if text.is_empty() {
                continue;
            }
            let words = validate_inline_words(raw_words);
            out.push(SyncedLine {
                start_ms: ms,
                end_ms: None,
                text,
                words,
            });
        }
    }
    out.sort_by_key(|line| line.start_ms);
    breaks.sort_unstable();

    for i in 0..out.len() {
        let start = out[i].start_ms;
        let next_start = out.get(i + 1).map(|l| l.start_ms).unwrap_or(u64::MAX);
        if let Some(&brk) = breaks.iter().find(|&&b| b > start && b < next_start) {
            out[i].end_ms = Some(brk);
        }
    }
    out
}

fn char_timing_weight(c: char) -> f32 {
    if c.is_whitespace() {
        0.45
    } else if matches!(c, ',' | ';' | ':' | '—' | '–' | '-') {
        1.6
    } else if matches!(c, '.' | '!' | '?' | '…') {
        1.2
    } else if c.is_alphanumeric() {
        1.0
    } else {
        0.6
    }
}

pub fn compute_track_ms_per_unit(lines: &[SyncedLine]) -> f32 {
    let mut rates: Vec<f32> = Vec::new();
    for i in 0..lines.len() {
        let units: f32 = lines[i].text.chars().map(char_timing_weight).sum();
        if units < 4.0 {
            continue;
        }
        let next_start = lines[i]
            .end_ms
            .or_else(|| lines.get(i + 1).map(|l| l.start_ms));
        let Some(end) = next_start else {
            continue;
        };
        let span = end.saturating_sub(lines[i].start_ms);
        if (700..=7_500).contains(&span) {
            rates.push(span as f32 / units);
        }
    }
    if rates.len() < 3 {
        return 125.0;
    }
    rates.sort_by(f32::total_cmp);
    rates[rates.len() / 2].clamp(60.0, 230.0)
}

fn adaptive_singing_duration_ms(
    text: &str,
    span_ms: u64,
    explicit_end: Option<u64>,
    start_ms: u64,
    ms_per_unit: f32,
) -> u64 {
    if let Some(end) = explicit_end {
        return end.saturating_sub(start_ms).max(400);
    }
    let units: f32 = text.chars().map(char_timing_weight).sum();
    if span_ms <= 7_500 {
        let est = (units * ms_per_unit * 1.18).clamp(800.0, 8_500.0) as u64;
        let gap_target = span_ms.saturating_mul(92) / 100;
        gap_target.min(est).max(400)
    } else {
        (units * ms_per_unit * 1.15).clamp(1_200.0, 6_500.0) as u64
    }
}

pub fn word_weighted_progress(text: &str, time_t: f32) -> f32 {
    let t = time_t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let total_chars = text.chars().count();
    if total_chars == 0 {
        return t;
    }
    let total_weight: f32 = text.chars().map(char_timing_weight).sum();
    if total_weight <= 1e-5 {
        return t;
    }
    let target_weight = total_weight * t;
    let mut acc_weight = 0.0f32;
    for (idx, ch) in text.chars().enumerate() {
        let w = char_timing_weight(ch);
        if acc_weight + w >= target_weight {
            let within = if w > 1e-5 {
                ((target_weight - acc_weight) / w).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return ((idx as f32 + within) / total_chars as f32).clamp(0.0, 1.0);
        }
        acc_weight += w;
    }
    1.0
}

fn enhanced_word_progress(words: &[(u64, String)], pos_ms: u64, line_end_ms: u64) -> f32 {
    let target = pos_ms.saturating_add(80);
    let total_chars: f32 = words.iter().map(|(_, s)| s.chars().count() as f32).sum();
    if total_chars <= 0.0 {
        return 0.0;
    }
    let mut done_chars = 0.0f32;
    for (i, (w_ms, w_text)) in words.iter().enumerate() {
        let w_len = w_text.chars().count() as f32;
        let next_ms = words
            .get(i + 1)
            .map(|(t, _)| *t)
            .unwrap_or_else(|| line_end_ms.max(w_ms.saturating_add(300)));
        if target >= next_ms {
            done_chars += w_len;
        } else if target <= *w_ms {
            break;
        } else {
            let span = next_ms.saturating_sub(*w_ms).max(1);
            let frac = (target.saturating_sub(*w_ms) as f32 / span as f32).clamp(0.0, 1.0);
            done_chars += w_len * frac;
            break;
        }
    }
    (done_chars / total_chars).clamp(0.0, 1.0)
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (min_s, sec_s) = tag.split_once(':')?;
    let mins: u64 = min_s.trim().parse().ok()?;
    let sep = sec_s.find(['.', ':']);
    let (whole_s, frac_ms) = if let Some(pos) = sep {
        let w = &sec_s[..pos];
        let f = &sec_s[pos + 1..];
        let frac = match f.len() {
            0 => 0,
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            _ => f[..3].parse::<u64>().ok()?,
        };
        (w.trim().parse::<u64>().ok()?, frac)
    } else {
        (sec_s.trim().parse::<u64>().ok()?, 0)
    };
    Some(mins * 60_000 + whole_s * 1_000 + frac_ms)
}

fn compute_word_states(
    text: &str,
    words: &[(u64, String)],
    pos_ms: u64,
    line_end_ms: u64,
    fallback_progress: f32,
) -> (Vec<(String, f32)>, usize, f32, bool) {
    if !words.is_empty() {
        let target = pos_ms.saturating_add(80);
        let mut out: Vec<(String, f32)> = Vec::new();
        let mut active_idx = 0usize;
        let mut pulse = 0.0f32;
        for (i, (w_ms, w_raw)) in words.iter().enumerate() {
            let trimmed = w_raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let next_ms = words
                .get(i + 1)
                .map(|(t, _)| *t)
                .unwrap_or_else(|| line_end_ms.max(w_ms.saturating_add(300)));
            let span = next_ms.saturating_sub(*w_ms).max(1);
            let p = if target >= next_ms {
                1.0
            } else if target <= *w_ms {
                0.0
            } else {
                let elapsed = target.saturating_sub(*w_ms);
                active_idx = out.len();
                let age_sec = elapsed as f32 / 1000.0;
                pulse = (-age_sec * 8.5).exp().clamp(0.0, 1.0);
                (elapsed as f32 / span as f32).clamp(0.0, 1.0)
            };
            if target >= next_ms {
                active_idx = out.len();
            }
            out.push((trimmed.to_string(), p));
        }
        if !out.is_empty() {
            return (out, active_idx, pulse, true);
        }
    }

    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return (Vec::new(), 0, 0.0, false);
    }
    let weights: Vec<f32> = tokens
        .iter()
        .map(|w| w.chars().map(char_timing_weight).sum::<f32>().max(0.6))
        .collect();
    let total_w: f32 = weights.iter().sum::<f32>().max(1e-4);
    let mut acc = 0.0f32;
    let mut out = Vec::with_capacity(tokens.len());
    let mut active_idx = 0usize;
    let mut pulse = 0.0f32;
    let fp = fallback_progress.clamp(0.0, 1.0);
    for (tok, w) in tokens.into_iter().zip(weights) {
        let s = acc / total_w;
        acc += w;
        let e = acc / total_w;
        let p = if fp >= e {
            active_idx = out.len();
            1.0
        } else if fp <= s {
            0.0
        } else {
            let local = ((fp - s) / (e - s).max(1e-4)).clamp(0.0, 1.0);
            active_idx = out.len();
            pulse = (1.0 - local * 2.6).clamp(0.0, 1.0);
            local
        };
        out.push((tok.to_string(), p));
    }
    (out, active_idx, pulse, false)
}

pub fn active_plain_window(lines: &[String], pos_ms: u64, duration_ms: u64) -> LyricsWindow {
    if lines.is_empty() {
        return LyricsWindow::default();
    }
    if lines.len() == 1 {
        let words_progress = lines[0]
            .split_whitespace()
            .map(|w| (w.to_string(), 1.0))
            .collect();
        return LyricsWindow {
            current: lines[0].clone(),
            line_id: 1,
            progress: 1.0,
            words_progress,
            ..Default::default()
        };
    }
    let total_ms = if duration_ms > 0 {
        duration_ms
    } else {
        (lines.len() as u64).saturating_mul(3_500).max(10_000)
    };
    let start_ms = total_ms / 20; // 5%
    let end_ms = total_ms.saturating_mul(19) / 20; // 95%
    let span_ms = end_ms.saturating_sub(start_ms).max(1);
    let idx = if pos_ms <= start_ms {
        0
    } else if pos_ms >= end_ms {
        lines.len() - 1
    } else {
        let rel = (pos_ms - start_ms) as f64 / span_ms as f64;
        ((rel * lines.len() as f64).floor() as usize).min(lines.len() - 1)
    };
    let words_progress = lines[idx]
        .split_whitespace()
        .map(|w| (w.to_string(), 1.0))
        .collect();
    LyricsWindow {
        prev: if idx > 0 {
            lines[idx - 1].clone()
        } else {
            String::new()
        },
        current: lines[idx].clone(),
        next: lines.get(idx + 1).cloned().unwrap_or_default(),
        line_id: (idx + 1) as u64,
        // Plain lyrics have no timestamps, so show the full line cleanly without fake sweep.
        progress: 1.0,
        words_progress,
        active_word_idx: 0,
        word_pulse: 0.0,
        has_word_timing: false,
    }
}

pub fn active_lrc_window(
    lines: &[SyncedLine],
    ms_per_unit: f32,
    pos_ms: u64,
    duration_ms: u64,
) -> LyricsWindow {
    if lines.is_empty() {
        return LyricsWindow::default();
    }
    let target = pos_ms.saturating_add(150);
    let idx = lines.partition_point(|line| line.start_ms <= target);
    if idx == 0 {
        return LyricsWindow {
            next: lines[0].text.clone(),
            line_id: 0,
            progress: 0.0,
            ..Default::default()
        };
    }
    let cur_i = idx - 1;
    let cur = &lines[cur_i];
    let next_text = lines
        .get(cur_i + 1)
        .map(|l| l.text.clone())
        .unwrap_or_default();

    // Respect explicit empty LRC break markers during instrumental solos.
    if let Some(break_ms) = cur.end_ms {
        if target >= break_ms {
            return LyricsWindow {
                prev: cur.text.clone(),
                current: String::new(),
                next: next_text,
                line_id: (lines.len() + cur_i + 1) as u64,
                progress: 0.0,
                ..Default::default()
            };
        }
    }

    let start = cur.start_ms;
    let end = lines
        .get(cur_i + 1)
        .map(|l| l.start_ms)
        .unwrap_or_else(|| duration_ms.max(start + 4_000));
    let span = end.saturating_sub(start).max(500);
    let line_end = cur.end_ms.unwrap_or(end);
    let progress = if !cur.words.is_empty() {
        enhanced_word_progress(&cur.words, pos_ms, line_end)
    } else {
        let sing_dur = adaptive_singing_duration_ms(&cur.text, span, cur.end_ms, start, ms_per_unit);
        let time_t = (target.saturating_sub(start) as f32 / sing_dur as f32).clamp(0.0, 1.0);
        word_weighted_progress(&cur.text, time_t)
    };
    let (words_progress, active_word_idx, word_pulse, has_word_timing) =
        compute_word_states(&cur.text, &cur.words, pos_ms, line_end, progress);
    LyricsWindow {
        prev: if cur_i > 0 {
            lines[cur_i - 1].text.clone()
        } else {
            String::new()
        },
        current: cur.text.clone(),
        next: next_text,
        line_id: (cur_i + 1) as u64,
        progress,
        words_progress,
        active_word_idx,
        word_pulse,
        has_word_timing,
    }
}

#[cfg(test)]
pub fn active_plain_line(lines: &[String], pos_ms: u64, duration_ms: u64) -> String {
    active_plain_window(lines, pos_ms, duration_ms).current
}

#[cfg(test)]
pub fn active_lrc_line(lines: &[SyncedLine], pos_ms: u64) -> String {
    active_lrc_window(lines, 125.0, pos_ms, 0).current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_syncs_lrc_lines() {
        let sample = "\
[ar:Test]\n\
[00:05.50] First line\n\
[00:12.125][00:30.00] Repeated chorus\n\
[00:20.00] Second line\n";
        let lines = parse_lrc_lines(sample);
        assert_eq!(lines.len(), 4);
        assert_eq!((lines[0].start_ms, lines[0].text.as_str()), (5_500, "First line"));
        assert_eq!((lines[1].start_ms, lines[1].text.as_str()), (12_125, "Repeated chorus"));
        assert_eq!((lines[2].start_ms, lines[2].text.as_str()), (20_000, "Second line"));
        assert_eq!((lines[3].start_ms, lines[3].text.as_str()), (30_000, "Repeated chorus"));

        assert_eq!(active_lrc_line(&lines, 1_000), "");
        assert_eq!(active_lrc_line(&lines, 5_400), "First line");
        assert_eq!(active_lrc_line(&lines, 15_000), "Repeated chorus");
        assert_eq!(active_lrc_line(&lines, 31_000), "Repeated chorus");
    }

    #[test]
    fn parses_enhanced_lrc_word_timestamps_and_computes_word_progress() {
        let sample = "[00:10.00] <00:10.00>Hello <00:11.00>world<00:12.00>\n";
        let lines = parse_lrc_lines(sample);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello world");
        assert!(!lines[0].words.is_empty());

        let w_start = active_lrc_window(&lines, 125.0, 9_920, 20_000);
        assert_eq!(w_start.current, "Hello world");
        assert!(w_start.progress < 0.05);

        let w_mid = active_lrc_window(&lines, 125.0, 10_920, 20_000);
        assert!(w_mid.progress > 0.45 && w_mid.progress < 0.65);

        let w_end = active_lrc_window(&lines, 125.0, 12_100, 20_000);
        assert!((w_end.progress - 1.0).abs() < 0.01);
    }

    #[test]
    fn singing_progress_finishes_before_long_instrumental_gap() {
        let lrc = parse_lrc_lines("[00:10.00] Short line\n[00:45.00] After solo\n");
        let mid = active_lrc_window(&lrc, 125.0, 10_500, 60_000);
        assert!(mid.progress > 0.25 && mid.progress < 0.75);

        let done = active_lrc_window(&lrc, 125.0, 13_000, 60_000);
        assert!((done.progress - 1.0).abs() < 0.01);
    }

    #[test]
    fn parses_plain_lyrics_and_advances_proportionally() {
        let resp = LrcLibResponse {
            track_name: None,
            artist_name: None,
            synced_lyrics: None,
            plain_lyrics: Some("[Куплет 1]\nLine 1\n\n[Припев]\nLine 2\nLine 3\nLine 4\n".into()),
            duration: Some(100.0),
            instrumental: Some(false),
        };
        let TrackLyrics::Plain {
            lines,
            fallback_duration_ms,
        } = response_to_lyrics(&resp)
        else {
            panic!("expected plain lyrics");
        };
        assert_eq!(lines, vec!["Line 1", "Line 2", "Line 3", "Line 4"]);
        assert_eq!(fallback_duration_ms, 100_000);

        assert_eq!(active_plain_line(&lines, 0, fallback_duration_ms), "Line 1");
        assert_eq!(active_plain_line(&lines, 5_000, fallback_duration_ms), "Line 1");
        assert_eq!(active_plain_line(&lines, 30_000, fallback_duration_ms), "Line 2");
        assert_eq!(active_plain_line(&lines, 55_000, fallback_duration_ms), "Line 3");
        assert_eq!(active_plain_line(&lines, 80_000, fallback_duration_ms), "Line 4");
        assert_eq!(active_plain_line(&lines, 99_000, fallback_duration_ms), "Line 4");
    }

    #[test]
    fn lrc_and_plain_windows_return_neighbors_and_progress() {
        let lrc = parse_lrc_lines("[00:10.00] One\n[00:20.00] Two\n[00:30.00] Three\n");
        let w0 = active_lrc_window(&lrc, 125.0, 2_000, 40_000);
        assert_eq!(w0.current, "");
        assert_eq!(w0.next, "One");
        assert_eq!(w0.line_id, 0);

        let w1 = active_lrc_window(&lrc, 125.0, 20_250, 40_000);
        assert_eq!(w1.prev, "One");
        assert_eq!(w1.current, "Two");
        assert_eq!(w1.next, "Three");
        assert_eq!(w1.line_id, 2);
        assert!(w1.progress > 0.3 && w1.progress < 0.7);

        let plain = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        let pw = active_plain_window(&plain, 50_000, 100_000);
        assert_eq!(pw.prev, "A");
        assert_eq!(pw.current, "B");
        assert_eq!(pw.next, "C");
        assert_eq!(pw.line_id, 2);
        assert!((pw.progress - 1.0).abs() < 0.01);
    }

    #[test]
    fn parses_offset_colon_timestamps_and_instrumental_breaks() {
        let raw = "\
[offset:+500]\n\
[00:10:50] First line\n\
[00:13:00]\n\
[00:25:00] After break\n";
        let lines = parse_lrc_lines(raw);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start_ms, 10_000);
        assert_eq!(lines[0].end_ms, Some(12_500));
        assert_eq!(lines[1].start_ms, 24_500);

        let brk = active_lrc_window(&lines, 125.0, 15_000, 40_000);
        assert_eq!(brk.prev, "First line");
        assert_eq!(brk.current, "");
        assert_eq!(brk.next, "After break");
    }

    #[test]
    fn scores_lrclib_candidates_by_duration_and_rejects_slowed_remix() {
        let good = LrcLibResponse {
            track_name: Some("Song".into()),
            artist_name: Some("Artist".into()),
            synced_lyrics: Some("[00:05.00] Hi".into()),
            plain_lyrics: None,
            duration: Some(180.0),
            instrumental: Some(false),
        };
        let slowed = LrcLibResponse {
            track_name: Some("Song (Slowed + Reverb)".into()),
            artist_name: Some("Artist".into()),
            synced_lyrics: Some("[00:05.00] Hi".into()),
            plain_lyrics: None,
            duration: Some(215.0),
            instrumental: Some(false),
        };
        let wrong_dur = LrcLibResponse {
            track_name: Some("Song".into()),
            artist_name: Some("Artist".into()),
            synced_lyrics: Some("[00:05.00] Hi".into()),
            plain_lyrics: None,
            duration: Some(230.0),
            instrumental: Some(false),
        };

        let s_good = score_lrclib_candidate(&good, "Artist", "Song", 181_000);
        let s_slowed = score_lrclib_candidate(&slowed, "Artist", "Song", 181_000);
        let s_wrong = score_lrclib_candidate(&wrong_dur, "Artist", "Song", 181_000);
        assert!(s_good > s_slowed + 150);
        assert!(s_good > s_wrong + 150);
    }

    #[test]
    fn adaptive_tempo_distinguishes_fast_rap_and_slow_ballad() {
        let fast = parse_lrc_lines(
            "[00:00.00] Twenty chars of rap!\n\
             [00:01.50] Twenty chars of rap!\n\
             [00:03.00] Twenty chars of rap!\n\
             [00:04.50] Twenty chars of rap!\n",
        );
        let slow = parse_lrc_lines(
            "[00:00.00] Twenty chars ballad!\n\
             [00:04.50] Twenty chars ballad!\n\
             [00:09.00] Twenty chars ballad!\n\
             [00:13.50] Twenty chars ballad!\n",
        );
        let fast_rate = compute_track_ms_per_unit(&fast);
        let slow_rate = compute_track_ms_per_unit(&slow);
        assert!(fast_rate < slow_rate - 80.0, "fast={fast_rate}, slow={slow_rate}");
    }

    #[test]
    fn lyric_structure_detects_repeated_chorus_and_instrumental_drop_gaps() {
        let sample = "\
[00:05.00] Walking down the empty street tonight\n\
[00:08.50] Shadows moving slowly in the light\n\
[00:14.00] Turn the bass up louder now\n\
[00:17.50] Feel the heavy thunder drop\n\
[00:21.00]\n\
[00:33.00] Quiet verse begins again tonight\n\
[00:36.50] Waiting for the second wave to hit\n\
[00:42.00] Turn the bass up louder now\n\
[00:45.50] Feel the heavy thunder drop\n";
        let lines = parse_lrc_lines(sample);
        let st = LyricStructure::from_synced_lines("a||song".to_string(), &lines, 65_000);
        assert!(st.has_synced);
        assert_eq!(st.chorus_spans.len(), 2, "chorus_spans={:?}", st.chorus_spans);
        assert!(
            st.instrumental_gaps.iter().any(|&(s, e)| s == 21_000 && e == 33_000),
            "expected explicit 12s gap, got {:?}",
            st.instrumental_gaps
        );
        assert!(
            st.instrumental_gaps.iter().any(|&(s, e)| e == 65_000 && e - s >= 10_000),
            "expected outro gap, got {:?}",
            st.instrumental_gaps
        );

        let before_chorus = st.moment_at(12_000);
        assert!(!before_chorus.in_chorus);
        assert!(before_chorus.chorus_eta_sec.is_some_and(|e| (e - 2.0).abs() < 0.05));

        let in_chorus = st.moment_at(15_000);
        assert!(in_chorus.in_chorus);
        assert!(in_chorus.vocal_density > 0.25);

        let before_gap = st.moment_at(19_000);
        assert!(before_gap.instrumental_eta_sec.is_some_and(|e| (e - 2.0).abs() < 0.05));

        let in_gap = st.moment_at(26_000);
        assert!(in_gap.in_instrumental);

        // Verify prompt_lines cap at 40
        let many: Vec<SyncedLine> = (0..60)
            .map(|i| SyncedLine {
                start_ms: i * 2_000,
                end_ms: None,
                text: format!("Line number {i} for testing prompt sampling cap"),
                words: Vec::new(),
            })
            .collect();
        let st_many = LyricStructure::from_synced_lines("a||many".to_string(), &many, 130_000);
        assert_eq!(st_many.prompt_lines.len(), 40);
    }

    #[test]
    fn normalizes_artist_title_and_cyrillic_across_players() {
        assert_eq!(
            normalize_track_identity("", "Артист — Песня"),
            ("Артист".to_string(), "Песня".to_string())
        );
        assert_eq!(
            normalize_track_identity("Скриптонит", "Скриптонит - Положение"),
            ("Скриптонит".to_string(), "Положение".to_string())
        );
        assert_eq!(
            primary_artist("Miyagi, Эндшпиль feat. Рем Дигга"),
            "Miyagi".to_string()
        );
        assert_eq!(
            strip_artist_noise("Artist Name - Topic"),
            "Artist Name".to_string()
        );
        assert_eq!(
            clean_track_title("Звезды (feat. Кто-то) - Remastered 2023"),
            "Звезды".to_string()
        );

        let yo = LrcLibResponse {
            track_name: Some("Звёзды".into()),
            artist_name: Some("Артист".into()),
            synced_lyrics: Some("[00:05.00] Привет".into()),
            plain_lyrics: None,
            duration: Some(180.0),
            instrumental: Some(false),
        };
        let sc = score_lrclib_candidate(&yo, "Артист, Другой", "Звезды (Single Version)", 181_000);
        assert!(sc >= 250, "expected strong match, got {sc}");
    }

    #[test]
    fn disk_cache_roundtrip_ttl_and_prune_work() {
        let dir = std::env::temp_dir().join(format!(
            "pulsescope_lyrics_cache_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);

        let key = "artist||song";
        let f1 = lyrics_cache_filename(key);
        let f2 = lyrics_cache_filename(key);
        assert_eq!(f1, f2);
        assert!(f1.ends_with(".json"));
        assert_ne!(f1, lyrics_cache_filename("artist||other"));

        let sample = TrackLyrics::Synced {
            lines: vec![SyncedLine {
                start_ms: 1500,
                end_ms: Some(4000),
                text: "Привет мир".to_string(),
                words: vec![(1500, "Привет".to_string()), (2500, "мир".to_string())],
            }],
            ms_per_unit: 180.0,
        };
        let now = 1_700_000_000;
        save_disk_cache_in(&dir, key, &sample, true, true, now);
        let (loaded, synced, had_dur) = load_disk_cache_in(&dir, key, now + 3600).expect("hit");
        assert!(synced && had_dur);
        match loaded {
            TrackLyrics::Synced { lines, ms_per_unit } => {
                assert_eq!(lines.len(), 1);
                assert_eq!(lines[0].text, "Привет мир");
                assert!((ms_per_unit - 180.0).abs() < 1e-4);
            }
            _ => panic!("expected synced"),
        }
        // Expired Found entry is removed cleanly.
        assert!(load_disk_cache_in(&dir, key, now + LYRICS_FOUND_TTL_SECS + 1).is_none());

        // NotFound expires faster than Found.
        let miss_key = "nobody||missing";
        save_disk_cache_in(&dir, miss_key, &TrackLyrics::Empty, false, true, now);
        assert!(load_disk_cache_in(&dir, miss_key, now + 3600).is_some());
        assert!(load_disk_cache_in(&dir, miss_key, now + LYRICS_MISS_TTL_SECS + 1).is_none());

        // Pruning caps file count.
        for i in 0..5 {
            save_disk_cache_in(&dir, &format!("a||{i}"), &TrackLyrics::Empty, false, true, now + i);
        }
        prune_disk_cache_dir(&dir, 3);
        let remain = fs::read_dir(&dir).unwrap().count();
        assert_eq!(remain, 3);

        let _ = fs::remove_dir_all(&dir);
    }
}
