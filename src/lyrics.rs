use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
    duration: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricsWindow {
    pub prev: String,
    pub current: String,
    pub next: String,
    pub line_id: u64,
    pub progress: f32,
}

#[derive(Clone, Default)]
enum TrackLyrics {
    #[default]
    Empty,
    Synced(Vec<(u64, String)>),
    Plain {
        lines: Vec<String>,
        fallback_duration_ms: u64,
    },
}

struct SharedState {
    enabled: bool,
    desired_key: String,
    desired_artist: String,
    desired_title: String,
    desired_duration_ms: u64,
    active_key: String,
    active_lyrics: TrackLyrics,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            enabled: true,
            desired_key: String::new(),
            desired_artist: String::new(),
            desired_title: String::new(),
            desired_duration_ms: 0,
            active_key: String::new(),
            active_lyrics: TrackLyrics::Empty,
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
        let key = if t.is_empty() {
            String::new()
        } else {
            format!("{}||{}", a.to_lowercase(), t.to_lowercase())
        };
        if let Ok(mut guard) = self.state.lock() {
            guard.enabled = enabled;
            if guard.desired_key != key {
                guard.desired_key = key;
                guard.desired_artist = a.to_string();
                guard.desired_title = t.to_string();
                guard.desired_duration_ms = duration_ms;
                guard.active_lyrics = TrackLyrics::Empty;
            } else if duration_ms > 0 && guard.desired_duration_ms == 0 {
                guard.desired_duration_ms = duration_ms;
            }
        }
    }

    pub fn current_window(&self, pos_ms: u64, duration_ms: u64) -> LyricsWindow {
        let Ok(guard) = self.state.lock() else {
            return LyricsWindow::default();
        };
        if !guard.enabled {
            return LyricsWindow::default();
        }
        match &guard.active_lyrics {
            TrackLyrics::Empty => LyricsWindow::default(),
            TrackLyrics::Synced(lines) => active_lrc_window(lines, pos_ms, duration_ms),
            TrackLyrics::Plain {
                lines,
                fallback_duration_ms,
            } => {
                let effective_dur = if duration_ms >= 10_000 {
                    duration_ms
                } else {
                    *fallback_duration_ms
                };
                active_plain_window(lines, pos_ms, effective_dur)
            }
        }
    }
}

fn worker_loop(state: Arc<Mutex<SharedState>>) {
    let mut cache: HashMap<String, TrackLyrics> = HashMap::new();
    let mut last_fetched_key = String::new();

    loop {
        let req = state.lock().ok().and_then(|g| {
            if !g.enabled || g.desired_key.is_empty() || g.desired_key == last_fetched_key {
                None
            } else {
                Some((
                    g.desired_key.clone(),
                    g.desired_artist.clone(),
                    g.desired_title.clone(),
                    g.desired_duration_ms,
                ))
            }
        });

        let Some((key, artist, title, dur_ms)) = req else {
            thread::sleep(Duration::from_millis(300));
            continue;
        };

        last_fetched_key = key.clone();
        let result = if let Some(cached) = cache.get(&key) {
            cached.clone()
        } else {
            let fetched = fetch_lrclib(&artist, &title, dur_ms);
            if cache.len() > 64 {
                cache.clear();
            }
            cache.insert(key.clone(), fetched.clone());
            fetched
        };

        if let Ok(mut g) = state.lock() {
            if g.desired_key == key {
                g.active_key = key;
                g.active_lyrics = result;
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
        let lines = parse_lrc(synced);
        if !lines.is_empty() {
            return TrackLyrics::Synced(lines);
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

fn fetch_lrclib(artist: &str, title: &str, duration_ms: u64) -> TrackLyrics {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(6))
        .user_agent("PulseScope/0.9.0 (https://github.com/Oleglog/pulsescope)")
        .build();

    let mut fallback_plain: Option<TrackLyrics> = None;

    if !artist.is_empty() {
        let mut url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            url_encode(title),
            url_encode(artist),
        );
        if duration_ms >= 10_000 {
            url.push_str(&format!("&duration={}", duration_ms / 1000));
        }
        if let Ok(resp) = agent.get(&url).call() {
            if let Ok(parsed) = resp.into_json::<LrcLibResponse>() {
                let lyr = response_to_lyrics(&parsed);
                match lyr {
                    TrackLyrics::Synced(_) => return lyr,
                    TrackLyrics::Plain { .. } => fallback_plain = Some(lyr),
                    TrackLyrics::Empty => {}
                }
            }
        }
    }

    let query = if artist.is_empty() {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };
    let search_url = format!("https://lrclib.net/api/search?q={}", url_encode(&query));
    if let Ok(resp) = agent.get(&search_url).call() {
        if let Ok(items) = resp.into_json::<Vec<LrcLibResponse>>() {
            for item in &items {
                let lyr = response_to_lyrics(item);
                if matches!(lyr, TrackLyrics::Synced(_)) {
                    return lyr;
                }
            }
            if let Some(plain) = fallback_plain {
                return plain;
            }
            for item in &items {
                let lyr = response_to_lyrics(item);
                if !matches!(lyr, TrackLyrics::Empty) {
                    return lyr;
                }
            }
        }
    }
    fallback_plain.unwrap_or(TrackLyrics::Empty)
}

pub fn parse_lrc(raw: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut rest = line.trim();
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..end];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                stamps.push(ms);
                rest = rest[end + 1..].trim_start();
            } else {
                break;
            }
        }
        let text = rest.trim();
        if text.is_empty() || stamps.is_empty() {
            continue;
        }
        for ms in stamps {
            out.push((ms, text.to_string()));
        }
    }
    out.sort_by_key(|(ms, _)| *ms);
    out
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (min_s, sec_s) = tag.split_once(':')?;
    let mins: u64 = min_s.trim().parse().ok()?;
    let (whole_s, frac_ms) = if let Some((w, f)) = sec_s.split_once('.') {
        let frac = match f.len() {
            0 => 0,
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            _ => f[..3].parse::<u64>().ok()?,
        };
        (w.parse::<u64>().ok()?, frac)
    } else {
        (sec_s.trim().parse::<u64>().ok()?, 0)
    };
    Some(mins * 60_000 + whole_s * 1_000 + frac_ms)
}

pub fn active_plain_window(lines: &[String], pos_ms: u64, duration_ms: u64) -> LyricsWindow {
    if lines.is_empty() {
        return LyricsWindow::default();
    }
    if lines.len() == 1 {
        return LyricsWindow {
            current: lines[0].clone(),
            line_id: 1,
            progress: 0.5,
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
    let (idx, progress) = if pos_ms <= start_ms {
        (0, 0.0)
    } else if pos_ms >= end_ms {
        (lines.len() - 1, 1.0)
    } else {
        let rel = (pos_ms - start_ms) as f64 / span_ms as f64;
        let scaled = rel * lines.len() as f64;
        let i = (scaled.floor() as usize).min(lines.len() - 1);
        let p = (scaled - i as f64).clamp(0.0, 1.0) as f32;
        (i, p)
    };
    LyricsWindow {
        prev: if idx > 0 {
            lines[idx - 1].clone()
        } else {
            String::new()
        },
        current: lines[idx].clone(),
        next: lines.get(idx + 1).cloned().unwrap_or_default(),
        line_id: (idx + 1) as u64,
        progress,
    }
}

pub fn active_lrc_window(lines: &[(u64, String)], pos_ms: u64, duration_ms: u64) -> LyricsWindow {
    if lines.is_empty() {
        return LyricsWindow::default();
    }
    let target = pos_ms.saturating_add(250);
    let idx = lines.partition_point(|(ts, _)| *ts <= target);
    if idx == 0 {
        return LyricsWindow {
            next: lines[0].1.clone(),
            line_id: 0,
            progress: 0.0,
            ..Default::default()
        };
    }
    let cur_i = idx - 1;
    let start = lines[cur_i].0;
    let end = lines
        .get(cur_i + 1)
        .map(|(ts, _)| *ts)
        .unwrap_or_else(|| duration_ms.max(start + 4_000));
    let span = end.saturating_sub(start).max(500);
    let progress = (target.saturating_sub(start) as f32 / span as f32).clamp(0.0, 1.0);
    LyricsWindow {
        prev: if cur_i > 0 {
            lines[cur_i - 1].1.clone()
        } else {
            String::new()
        },
        current: lines[cur_i].1.clone(),
        next: lines.get(cur_i + 1).map(|l| l.1.clone()).unwrap_or_default(),
        line_id: (cur_i + 1) as u64,
        progress,
    }
}

#[cfg(test)]
pub fn active_plain_line(lines: &[String], pos_ms: u64, duration_ms: u64) -> String {
    active_plain_window(lines, pos_ms, duration_ms).current
}

#[cfg(test)]
pub fn active_lrc_line(lines: &[(u64, String)], pos_ms: u64) -> String {
    active_lrc_window(lines, pos_ms, 0).current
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
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], (5_500, "First line".to_string()));
        assert_eq!(lines[1], (12_125, "Repeated chorus".to_string()));
        assert_eq!(lines[2], (20_000, "Second line".to_string()));
        assert_eq!(lines[3], (30_000, "Repeated chorus".to_string()));

        assert_eq!(active_lrc_line(&lines, 1_000), "");
        assert_eq!(active_lrc_line(&lines, 5_400), "First line");
        assert_eq!(active_lrc_line(&lines, 15_000), "Repeated chorus");
        assert_eq!(active_lrc_line(&lines, 31_000), "Repeated chorus");
    }

    #[test]
    fn parses_plain_lyrics_and_advances_proportionally() {
        let resp = LrcLibResponse {
            synced_lyrics: None,
            plain_lyrics: Some("[Куплет 1]\nLine 1\n\n[Припев]\nLine 2\nLine 3\nLine 4\n".into()),
            duration: Some(100.0),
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
        let lrc = parse_lrc("[00:10.00] One\n[00:20.00] Two\n[00:30.00] Three\n");
        let w0 = active_lrc_window(&lrc, 2_000, 40_000);
        assert_eq!(w0.current, "");
        assert_eq!(w0.next, "One");
        assert_eq!(w0.line_id, 0);

        let w1 = active_lrc_window(&lrc, 24_750, 40_000);
        assert_eq!(w1.prev, "One");
        assert_eq!(w1.current, "Two");
        assert_eq!(w1.next, "Three");
        assert_eq!(w1.line_id, 2);
        assert!((w1.progress - 0.5).abs() < 0.02);

        let plain = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        let pw = active_plain_window(&plain, 50_000, 100_000);
        assert_eq!(pw.prev, "A");
        assert_eq!(pw.current, "B");
        assert_eq!(pw.next, "C");
        assert_eq!(pw.line_id, 2);
        assert!((pw.progress - 0.5).abs() < 0.05);
    }
}
