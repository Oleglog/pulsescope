use crate::theme::SttProvider;
use crate::vad::{SileroVadSession, VadChunkSummary};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const CHUNK_INTERVAL: Duration = Duration::from_millis(3500);
const STALE_AFTER: Duration = Duration::from_secs(9);
const TARGET_RATE: u32 = 16_000;
const MIN_RMS: f32 = 0.008;

struct SharedState {
    enabled: bool,
    use_silero_vad: bool,
    provider: SttProvider,
    gemini_api_key: String,
    groq_api_key: String,
    buffer: VecDeque<f32>,
    sample_rate: u32,
    text: String,
    text_updated_at: Option<Instant>,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            enabled: false,
            use_silero_vad: true,
            provider: SttProvider::Groq,
            gemini_api_key: String::new(),
            groq_api_key: String::new(),
            buffer: VecDeque::with_capacity(48_000 * 6),
            sample_rate: 48_000,
            text: String::new(),
            text_updated_at: None,
        }
    }
}

pub struct GeminiStt {
    state: Arc<Mutex<SharedState>>,
}

impl GeminiStt {
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(SharedState::default()));
        let bg = Arc::clone(&state);
        let _ = thread::Builder::new()
            .name("pulsescope-gemini-stt".to_string())
            .spawn(move || worker_loop(bg));
        Self { state }
    }

    pub fn configure(
        &self,
        enabled: bool,
        provider: SttProvider,
        gemini_key: &str,
        groq_key: &str,
        use_silero_vad: bool,
    ) {
        if let Ok(mut g) = self.state.lock() {
            let g_trimmed = gemini_key.trim();
            let q_trimmed = groq_key.trim();
            let provider_changed = g.provider != provider;
            if g.enabled != enabled
                || g.use_silero_vad != use_silero_vad
                || provider_changed
                || g.gemini_api_key != g_trimmed
                || g.groq_api_key != q_trimmed
            {
                g.enabled = enabled;
                g.use_silero_vad = use_silero_vad;
                g.provider = provider;
                g.gemini_api_key = g_trimmed.to_string();
                g.groq_api_key = q_trimmed.to_string();
                if !enabled || provider_changed {
                    g.buffer.clear();
                    g.text.clear();
                    g.text_updated_at = None;
                }
            }
        }
    }

    pub fn push_audio(&self, samples: Vec<f32>, sample_rate: u32) {
        if samples.is_empty() {
            return;
        }
        if let Ok(mut g) = self.state.lock() {
            if !g.enabled {
                return;
            }
            g.sample_rate = sample_rate.max(8_000);
            let max_len = (g.sample_rate as usize).saturating_mul(5);
            for s in samples {
                if g.buffer.len() >= max_len {
                    let _ = g.buffer.pop_front();
                }
                g.buffer.push_back(s);
            }
        }
    }

    pub fn current_text(&self) -> String {
        let Ok(g) = self.state.lock() else {
            return String::new();
        };
        if !g.enabled {
            return String::new();
        }
        if let Some(ts) = g.text_updated_at {
            if ts.elapsed() > STALE_AFTER {
                return String::new();
            }
        }
        g.text.clone()
    }
}

fn effective_gemini_key(configured: &str) -> String {
    let t = configured.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    std::env::var("GEMINI_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn effective_groq_key(configured: &str) -> String {
    let t = configured.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    std::env::var("GROQ_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn set_status(state: &Arc<Mutex<SharedState>>, text: String) {
    if let Ok(mut g) = state.lock() {
        g.text = text;
        g.text_updated_at = Some(Instant::now());
    }
}

fn worker_loop(state: Arc<Mutex<SharedState>>) {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(12))
        .build();
    let mut last_attempt = Instant::now() - CHUNK_INTERVAL;
    let mut backoff = Duration::ZERO;
    let mut use_gemini_fallback = false;
    let mut use_groq_fallback = false;
    let mut vad_session: Option<SileroVadSession> = None;
    let mut vad_init_attempted = false;

    loop {
        thread::sleep(Duration::from_millis(250));
        if last_attempt.elapsed() < CHUNK_INTERVAL + backoff {
            continue;
        }

        let job = state.lock().ok().and_then(|mut g| {
            if !g.enabled {
                return None;
            }
            let (key, missing_msg) = match g.provider {
                SttProvider::Groq => (
                    effective_groq_key(&g.groq_api_key),
                    "Groq: добавьте API-ключ в Настройках → Текст",
                ),
                SttProvider::Gemini => (
                    effective_gemini_key(&g.gemini_api_key),
                    "Gemini: добавьте API-ключ в Настройках → Текст",
                ),
            };
            if key.is_empty() {
                g.text = missing_msg.to_string();
                g.text_updated_at = Some(Instant::now());
                return None;
            }
            let min_samples = (g.sample_rate as usize).saturating_mul(2);
            if g.buffer.len() < min_samples {
                return None;
            }
            let samples: Vec<f32> = g.buffer.drain(..).collect();
            Some((g.provider, g.use_silero_vad, key, samples, g.sample_rate))
        });

        let Some((provider, use_silero_vad, api_key, samples, rate)) = job else {
            continue;
        };
        last_attempt = Instant::now();

        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        if rms < MIN_RMS {
            backoff = Duration::ZERO;
            continue;
        }

        let pcm16 = resample_16khz_mono(&samples, rate);
        let speech_slice: &[f32] = if use_silero_vad {
            if !vad_init_attempted {
                vad_init_attempted = true;
                vad_session = SileroVadSession::new();
            }
            if let Some(vad) = vad_session.as_mut() {
                let vr = voice_band_ratio(&pcm16);
                let Some(summary) = vad.evaluate_chunk(&pcm16) else {
                    backoff = Duration::ZERO;
                    continue;
                };
                let Some(range) = silero_accept_and_trim(summary, vr, pcm16.len()) else {
                    backoff = Duration::ZERO;
                    continue;
                };
                &pcm16[range.0..range.1]
            } else if !is_likely_speech(&pcm16) {
                backoff = Duration::ZERO;
                continue;
            } else {
                &pcm16
            }
        } else if !is_likely_speech(&pcm16) {
            backoff = Duration::ZERO;
            continue;
        } else {
            &pcm16
        };
        let wav = encode_wav_from_pcm16(speech_slice);

        match provider {
            SttProvider::Groq => {
                let model = if use_groq_fallback {
                    "whisper-large-v3"
                } else {
                    "whisper-large-v3-turbo"
                };
                let boundary = "----PulseScopeGroqBoundary7f3a";
                let payload = build_groq_multipart(boundary, model, &wav);
                let content_type = format!("multipart/form-data; boundary={boundary}");
                let auth = format!("Bearer {api_key}");

                let resp = agent
                    .post("https://api.groq.com/openai/v1/audio/transcriptions")
                    .set("Authorization", &auth)
                    .set("Content-Type", &content_type)
                    .send_bytes(&payload);

                match resp {
                    Ok(ok) => {
                        backoff = Duration::ZERO;
                        if let Ok(val) = ok.into_json::<Value>() {
                            let line = parse_groq_text(&val);
                            if !line.is_empty() {
                                set_status(&state, line);
                            }
                        }
                    }
                    Err(ureq::Error::Status(code, _)) => match code {
                        400 | 404 if !use_groq_fallback => {
                            use_groq_fallback = true;
                            backoff = Duration::ZERO;
                            last_attempt = Instant::now() - CHUNK_INTERVAL;
                        }
                        401 | 403 => {
                            backoff = Duration::from_secs(12);
                            set_status(&state, "Groq: неверный API-ключ".to_string());
                        }
                        429 => {
                            backoff = Duration::from_secs(10);
                            set_status(&state, "Groq: превышен лимит запросов".to_string());
                        }
                        _ => {
                            backoff = Duration::from_secs(4);
                            set_status(&state, format!("Groq: ошибка HTTP {code}"));
                        }
                    },
                    Err(_) => {
                        backoff = Duration::from_secs(5);
                    }
                }
            }
            SttProvider::Gemini => {
                let b64 = base64_encode(&wav);
                let model = if use_gemini_fallback {
                    "gemini-4-hydrogen"
                } else {
                    "gemini-3.5-transcribe"
                };
                let body = if use_gemini_fallback {
                    json!({
                        "model": model,
                        "input": [
                            {
                                "type": "text",
                                "text": "Transcribe ONLY natural spoken conversation (people talking). Ignore singing, song lyrics, music, and sound effects. If there is no spoken conversation, return an empty string."
                            },
                            {
                                "type": "audio",
                                "mime_type": "audio/wav",
                                "data": b64
                            }
                        ]
                    })
                } else {
                    json!({
                        "model": model,
                        "input": [
                            {
                                "type": "audio",
                                "mime_type": "audio/wav",
                                "data": b64
                            }
                        ]
                    })
                };

                let resp = agent
                    .post("https://generativelanguage.googleapis.com/v1beta/interactions")
                    .set("x-goog-api-key", &api_key)
                    .set("Api-Revision", "2026-05-20")
                    .set("Content-Type", "application/json")
                    .send_json(body);

                match resp {
                    Ok(ok) => {
                        backoff = Duration::ZERO;
                        if let Ok(val) = ok.into_json::<Value>() {
                            let line = parse_interaction_text(&val);
                            if !line.is_empty() {
                                set_status(&state, line);
                            }
                        }
                    }
                    Err(ureq::Error::Status(code, _)) => match code {
                        400 | 404 if !use_gemini_fallback => {
                            use_gemini_fallback = true;
                            backoff = Duration::ZERO;
                            last_attempt = Instant::now() - CHUNK_INTERVAL;
                        }
                        401 | 403 => {
                            backoff = Duration::from_secs(12);
                            set_status(&state, "Gemini: неверный API-ключ".to_string());
                        }
                        429 => {
                            backoff = Duration::from_secs(10);
                            set_status(&state, "Gemini: превышен лимит запросов".to_string());
                        }
                        _ => {
                            backoff = Duration::from_secs(4);
                            set_status(&state, format!("Gemini: ошибка HTTP {code}"));
                        }
                    },
                    Err(_) => {
                        backoff = Duration::from_secs(5);
                    }
                }
            }
        }
    }
}

pub fn build_groq_multipart(boundary: &str, model: &str, wav: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(wav.len() + 512);
    let fields = [
        ("model", model),
        ("response_format", "verbose_json"),
        ("temperature", "0"),
    ];
    for (name, value) in fields {
        out.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    out.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"chunk.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    out.extend_from_slice(wav);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

pub fn parse_groq_text(json: &Value) -> String {
    if let Some(segments) = json.get("segments").and_then(Value::as_array) {
        if !segments.is_empty() {
            let mut parts = Vec::new();
            for seg in segments {
                let no_speech = seg
                    .get("no_speech_prob")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let avg_logprob = seg
                    .get("avg_logprob")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let compression = seg
                    .get("compression_ratio")
                    .and_then(Value::as_f64)
                    .unwrap_or(1.0);
                if no_speech >= 0.48 || avg_logprob <= -0.85 || compression >= 2.3 {
                    continue;
                }
                if let Some(t) = seg.get("text").and_then(Value::as_str) {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        parts.push(trimmed);
                    }
                }
            }
            if parts.is_empty() {
                return String::new();
            }
            return filter_whisper_hallucination(&parts.join(" "));
        }
    }
    json.get("text")
        .and_then(Value::as_str)
        .map(filter_whisper_hallucination)
        .unwrap_or_default()
}

pub fn is_lyric_duplicate(stt: &str, lyric_prev: &str, lyric_cur: &str, lyric_next: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .map(str::to_lowercase)
            .filter(|w| w.chars().count() >= 3)
            .collect()
    };
    let stt_words = words(stt);
    if stt_words.is_empty() {
        return false;
    }
    let mut lyric_words = words(lyric_prev);
    lyric_words.extend(words(lyric_cur));
    lyric_words.extend(words(lyric_next));
    if lyric_words.is_empty() {
        return false;
    }
    let matched = stt_words
        .iter()
        .filter(|w| lyric_words.iter().any(|lw| lw == *w))
        .count();
    matched * 2 >= stt_words.len()
}

pub fn filter_whisper_hallucination(s: &str) -> String {
    let cleaned = s.replace(['♪', '♫'], " ");
    let normalized = normalize_line(&cleaned);
    if normalized.is_empty() || !normalized.chars().any(char::is_alphanumeric) {
        return String::new();
    }
    let lower = normalized
        .to_lowercase()
        .trim_end_matches(['.', '!', '?', ',', '…'])
        .trim()
        .to_string();
    const BLOCKLIST: &[&str] = &[
        "thanks for watching",
        "thank you for watching",
        "thank you",
        "you",
        "thanks",
        "субтитры сделал",
        "субтитры подготовил",
        "спасибо за просмотр",
        "продолжение следует",
        "подписывайтесь на канал",
        "[music]",
        "(music)",
        "music",
        "музыка",
    ];
    if BLOCKLIST.contains(&lower.as_str()) || lower.starts_with("субтитры ") {
        return String::new();
    }
    normalized
}

pub fn parse_interaction_text(json: &Value) -> String {
    if let Some(steps) = json.get("steps").and_then(Value::as_array) {
        let mut parts = Vec::new();
        for step in steps {
            if let Some(contents) = step.get("content").and_then(Value::as_array) {
                for c in contents {
                    if let Some(txt) = c.get("text").and_then(Value::as_str) {
                        let t = txt.trim();
                        if !t.is_empty() {
                            parts.push(t);
                        }
                    }
                }
            }
        }
        if !parts.is_empty() {
            return normalize_line(&parts.join(" "));
        }
    }
    if let Some(outputs) = json.get("outputs").and_then(Value::as_array) {
        if let Some(txt) = outputs
            .iter()
            .rev()
            .find_map(|o| o.get("text").and_then(Value::as_str))
        {
            return normalize_line(txt);
        }
    }
    if let Some(txt) = json.get("output_text").and_then(Value::as_str) {
        return normalize_line(txt);
    }
    String::new()
}

fn normalize_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn resample_16khz_mono(samples: &[f32], src_rate: u32) -> Vec<f32> {
    let src_rate = src_rate.max(8_000) as f64;
    let dst_rate = TARGET_RATE as f64;
    let out_len = ((samples.len() as f64) * dst_rate / src_rate).floor() as usize;
    let out_len = out_len.max(1);
    let step = src_rate / dst_rate;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * step;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let s0 = samples.get(idx).copied().unwrap_or(0.0);
        let s1 = samples.get(idx + 1).copied().unwrap_or(s0);
        out.push((s0 + (s1 - s0) * frac).clamp(-1.0, 1.0));
    }
    out
}

pub fn silero_accept_and_trim(
    summary: VadChunkSummary,
    voice_ratio: f32,
    total_len: usize,
) -> Option<(usize, usize)> {
    if summary.peak_prob < 0.48 || summary.voiced_frac < 0.10 {
        return None;
    }
    if voice_ratio < 0.36 {
        return None;
    }
    if summary.peak_prob < 0.72 && voice_ratio < 0.42 {
        return None;
    }
    if let Some((start, end)) = summary.trim_range {
        let s = start.min(total_len);
        let e = end.min(total_len);
        if e.saturating_sub(s) >= 4_000 {
            return Some((s, e));
        }
    }
    Some((0, total_len))
}

pub fn voice_band_ratio(samples_16khz: &[f32]) -> f32 {
    let total_energy: f32 = samples_16khz.iter().map(|s| s * s).sum();
    if total_energy <= 1e-8 {
        return 0.0;
    }
    let alpha_hp = 0.903f32;
    let alpha_lp = 0.572f32;
    let mut prev_x = 0.0f32;
    let mut prev_hp = 0.0f32;
    let mut prev_lp = 0.0f32;
    let mut voice_energy = 0.0f32;
    for &x in samples_16khz {
        let hp = alpha_hp * (prev_hp + x - prev_x);
        prev_x = x;
        prev_hp = hp;
        let lp = prev_lp + alpha_lp * (hp - prev_lp);
        prev_lp = lp;
        voice_energy += lp * lp;
    }
    voice_energy / total_energy
}

pub fn is_likely_speech(samples_16khz: &[f32]) -> bool {
    if samples_16khz.len() < 8_000 {
        return false;
    }
    let total_energy: f32 = samples_16khz.iter().map(|s| s * s).sum();
    let overall_rms = (total_energy / samples_16khz.len() as f32).sqrt();
    if overall_rms < MIN_RMS || total_energy <= 1e-8 {
        return false;
    }

    // 1st-order vocal bandpass (~260 Hz HPF + ~3400 Hz LPF at 16 kHz)
    let alpha_hp = 0.903f32;
    let alpha_lp = 0.572f32;
    let mut prev_x = 0.0f32;
    let mut prev_hp = 0.0f32;
    let mut prev_lp = 0.0f32;
    let mut voice_energy = 0.0f32;
    let mut voice_buf = Vec::with_capacity(samples_16khz.len());

    for &x in samples_16khz {
        let hp = alpha_hp * (prev_hp + x - prev_x);
        prev_x = x;
        prev_hp = hp;
        let lp = prev_lp + alpha_lp * (hp - prev_lp);
        prev_lp = lp;
        voice_energy += lp * lp;
        voice_buf.push(lp);
    }

    let voice_ratio = voice_energy / total_energy;
    if voice_ratio < 0.42 {
        return false;
    }

    // 25 ms frame envelope modulation check: speech has syllabic pauses & high dynamic range.
    const FRAME: usize = 400;
    let mut frame_rms = Vec::with_capacity(voice_buf.len() / FRAME);
    for chunk in voice_buf.as_chunks::<FRAME>().0 {
        let e: f32 = chunk.iter().map(|s| s * s).sum();
        frame_rms.push((e / FRAME as f32).sqrt());
    }
    if frame_rms.len() < 8 {
        return false;
    }

    let n = frame_rms.len() as f32;
    let mean = frame_rms.iter().sum::<f32>() / n;
    if mean < 0.003 {
        return false;
    }
    let var = frame_rms.iter().map(|r| (r - mean) * (r - mean)).sum::<f32>() / n;
    let modulation_cv = var.sqrt() / mean;
    let active_frac = frame_rms.iter().filter(|&&r| r >= 0.006).count() as f32 / n;
    let quiet_frac = frame_rms.iter().filter(|&&r| r < mean * 0.45).count() as f32 / n;

    active_frac >= 0.12 && modulation_cv >= 0.30 && quiet_frac >= 0.06
}

fn encode_wav_from_pcm16(pcm16: &[f32]) -> Vec<u8> {
    let data_bytes = (pcm16.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&TARGET_RATE.to_le_bytes());
    wav.extend_from_slice(&(TARGET_RATE * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    for &val in pcm16 {
        let pcm = (val.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

#[cfg(test)]
pub fn encode_wav_16khz_mono(samples: &[f32], src_rate: u32) -> Vec<u8> {
    let pcm16 = resample_16khz_mono(samples, src_rate);
    encode_wav_from_pcm16(&pcm16)
}

pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_encodes_rfc_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn wav_header_and_length_are_valid() {
        let samples = vec![0.25f32; 48_000];
        let wav = encode_wav_16khz_mono(&samples, 48_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 16_000 * 2);
    }

    #[test]
    fn parses_interactions_json_shapes() {
        let v1 = json!({
            "steps": [{
                "content": [{ "type": "text", "text": "  Hello\n world  " }]
            }]
        });
        assert_eq!(parse_interaction_text(&v1), "Hello world");

        let v2 = json!({
            "outputs": [{ "text": "Fallback output" }]
        });
        assert_eq!(parse_interaction_text(&v2), "Fallback output");
    }

    #[test]
    fn groq_multipart_contains_fields_and_wav_payload() {
        let wav = b"RIFFdemoWAVE";
        let body = build_groq_multipart("BND123", "whisper-large-v3-turbo", wav);
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--BND123\r\n"));
        assert!(text.contains("name=\"model\"\r\n\r\nwhisper-large-v3-turbo\r\n"));
        assert!(text.contains("name=\"response_format\"\r\n\r\nverbose_json\r\n"));
        assert!(text.contains("name=\"temperature\"\r\n\r\n0\r\n"));
        assert!(text.contains("name=\"file\"; filename=\"chunk.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdemoWAVE\r\n"));
        assert!(text.ends_with("--BND123--\r\n"));
    }

    #[test]
    fn parses_groq_json_and_filters_hallucinations() {
        assert_eq!(
            parse_groq_text(&json!({ "text": "  Привет,   мир!  " })),
            "Привет, мир!"
        );
        assert_eq!(parse_groq_text(&json!({ "text": "Thanks for watching." })), "");
        assert_eq!(parse_groq_text(&json!({ "text": "Субтитры сделал DimaTorzok" })), "");
        assert_eq!(parse_groq_text(&json!({ "text": "♪ ♫" })), "");
        assert_eq!(parse_groq_text(&json!({ "text": "музыка" })), "");
    }

    #[test]
    fn speech_vad_rejects_bass_and_flat_music_accepts_modulated_voice() {
        let n = 32_000; // 2 seconds at 16 kHz
        let tau = std::f32::consts::TAU;

        // Low bass drone (80 Hz) -> rejected
        let bass: Vec<f32> = (0..n).map(|i| 0.35 * (tau * 80.0 * i as f32 / 16_000.0).sin()).collect();
        assert!(!is_likely_speech(&bass));

        // Continuous flat mid-band tone -> rejected (no syllabic pauses)
        let flat_tone: Vec<f32> = (0..n).map(|i| 0.25 * (tau * 900.0 * i as f32 / 16_000.0).sin()).collect();
        assert!(!is_likely_speech(&flat_tone));

        // Amplitude-modulated vocal band (700 Hz + 1400 Hz with speech-like pauses) -> accepted
        let voice: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / 16_000.0;
                let cycle = (t * 2.5) % 1.0;
                let env = if cycle < 0.55 { 1.0 } else { 0.02 };
                env * 0.25 * ((tau * 700.0 * t).sin() + 0.6 * (tau * 1400.0 * t).sin())
            })
            .collect();
        assert!(is_likely_speech(&voice));
    }

    #[test]
    fn parses_groq_verbose_json_filters_low_confidence_and_music_segments() {
        let val = json!({
            "text": "dropped music hallucination",
            "segments": [
                { "text": "la la la", "no_speech_prob": 0.72, "avg_logprob": -0.3, "compression_ratio": 1.2 },
                { "text": "weird", "no_speech_prob": 0.10, "avg_logprob": -1.2, "compression_ratio": 1.1 },
                { "text": "repeat", "no_speech_prob": 0.05, "avg_logprob": -0.2, "compression_ratio": 2.9 },
                { "text": " Привет, как дела?", "no_speech_prob": 0.04, "avg_logprob": -0.18, "compression_ratio": 1.1 }
            ]
        });
        assert_eq!(parse_groq_text(&val), "Привет, как дела?");
    }

    #[test]
    fn lyric_duplicate_suppresses_sung_lines_keeps_dialogue() {
        assert!(is_lyric_duplicate(
            "Снег падает на кровь",
            "",
            "Снег падает на кровь белые иголочки",
            ""
        ));
        assert!(!is_lyric_duplicate(
            "Слушай проверь микрофон",
            "Белые иголочки",
            "Снег падает на кровь",
            "Кровь падает на снег"
        ));
    }

    #[test]
    fn silero_vad_gate_helper_rejects_silence_and_trims_voiced_span() {
        let silent = VadChunkSummary {
            peak_prob: 0.12,
            mean_prob: 0.03,
            voiced_frac: 0.0,
            trim_range: None,
        };
        assert!(silero_accept_and_trim(silent, 0.80, 32_000).is_none());

        let bass_music = VadChunkSummary {
            peak_prob: 0.85,
            mean_prob: 0.60,
            voiced_frac: 0.50,
            trim_range: Some((2_048, 18_432)),
        };
        assert!(silero_accept_and_trim(bass_music, 0.25, 32_000).is_none());

        let borderline = VadChunkSummary {
            peak_prob: 0.60,
            mean_prob: 0.25,
            voiced_frac: 0.22,
            trim_range: Some((4_096, 20_480)),
        };
        assert!(silero_accept_and_trim(borderline, 0.39, 32_000).is_none());
        assert_eq!(silero_accept_and_trim(borderline, 0.45, 32_000), Some((4_096, 20_480)));
    }
}
