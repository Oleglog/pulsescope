use crate::music_ai::{MusicMood, MusicTelemetry};
use crate::render::blend_px_q8;
use crate::scenes::{advance_edge_patrol, blend_premul_px_q8};
use crate::theme::{lerp_rgb, DancerKind, DancerSide, Palette};
use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::{resize, FilterType};
use image::{AnimationDecoder, Frame, RgbaImage};
use serde::{Deserialize, Serialize};
use std::env;
use std::f32::consts::TAU;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static TOOTHLESS_GIF: &[u8] = include_bytes!("../assets/dancer_toothless.gif");
static BREAKDANCE_GIF: &[u8] = include_bytes!("../assets/dancer_breakdance.gif");

const BREAKDANCE_GROOVE_END: usize = 86;
const BREAKDANCE_DROP_ENTRY: usize = 88;
const BREAKDANCE_SPIN_START: usize = 95;
const SWAP_FADE_SEC: f32 = 0.12;
const DROP_HOLD_SEC: f32 = 1.6;
const FLIP_COOLDOWN_SEC: f32 = 0.55;
const ALPHA_THRESHOLD: u8 = 16;
const MAX_CUSTOM_FRAMES: usize = 240;
const MAX_CUSTOM_DIM: u32 = 192;
const MAIN_SLOT_NAME: &str = "main";
const LIBRARY_FILE: &str = "library.json";
const PACK_EXTS: [&str; 6] = ["gif", "webp", "png", "jpg", "jpeg", "bmp"];

static LIB_STATUS: OnceLock<Mutex<String>> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomHeroEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub created_seq: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DancerLibrary {
    #[serde(default)]
    pub next_seq: u64,
    #[serde(default)]
    pub entries: Vec<CustomHeroEntry>,
}

impl DancerLibrary {
    pub fn find(&self, id: &str) -> Option<&CustomHeroEntry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

fn status_cell() -> &'static Mutex<String> {
    LIB_STATUS.get_or_init(|| Mutex::new(String::new()))
}

pub fn set_status(msg: String) {
    if let Ok(mut guard) = status_cell().lock() {
        *guard = msg;
    }
}

pub fn status_text() -> String {
    status_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn dancer_library_dir() -> PathBuf {
    if let Some(appdata) = env::var_os("APPDATA") {
        PathBuf::from(appdata)
            .join("pulsescope")
            .join("dancer_library")
    } else {
        PathBuf::from("dancer_library")
    }
}

pub fn hero_dir_in(lib_dir: &Path, id: &str) -> PathBuf {
    lib_dir.join(id)
}

fn is_safe_hero_id(id: &str) -> bool {
    !id.is_empty()
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && id.len() <= 64
}

fn sanitize_id_stem(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        let lo = ch.to_ascii_lowercase();
        if lo.is_ascii_alphanumeric() {
            out.push(lo);
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
        if out.len() >= 18 {
            break;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "gif".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn display_name_from_path(path: &Path) -> String {
    let raw = path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .unwrap_or("GIF");
    if raw.is_empty() {
        return "GIF".to_string();
    }
    let mut name: String = raw.chars().take(32).collect();
    if raw.chars().count() > 32 {
        name.push('…');
    }
    name
}

fn has_valid_ext(path: &Path) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !PACK_EXTS.contains(&ext.as_str()) {
        return Err(format!("Формат .{ext} не поддерживается"));
    }
    Ok(ext)
}

fn dir_has_main_file(dir: &Path) -> bool {
    PACK_EXTS
        .iter()
        .any(|ext| dir.join(format!("{MAIN_SLOT_NAME}.{ext}")).is_file())
}

pub fn load_library_from(lib_dir: &Path) -> DancerLibrary {
    let manifest = lib_dir.join(LIBRARY_FILE);
    if !manifest.is_file() {
        return DancerLibrary::default();
    }
    let Ok(raw) = fs::read_to_string(&manifest) else {
        return DancerLibrary::default();
    };
    let Ok(mut lib) = serde_json::from_str::<DancerLibrary>(&raw) else {
        return DancerLibrary::default();
    };
    // Keep only single-GIF entries that actually have a `main.<ext>` file on disk.
    lib.entries.retain(|e| {
        is_safe_hero_id(&e.id) && dir_has_main_file(&hero_dir_in(lib_dir, &e.id))
    });
    lib
}

pub fn load_library() -> DancerLibrary {
    load_library_from(&dancer_library_dir())
}

pub fn save_library_to(lib_dir: &Path, lib: &DancerLibrary) -> Result<(), String> {
    fs::create_dir_all(lib_dir).map_err(|e| format!("Ошибка папки библиотеки: {e}"))?;
    let json = serde_json::to_string_pretty(lib).map_err(|e| format!("Ошибка JSON: {e}"))?;
    let tmp = lib_dir.join("library.json.tmp");
    let dst = lib_dir.join(LIBRARY_FILE);
    fs::write(&tmp, json).map_err(|e| format!("Ошибка записи: {e}"))?;
    let _ = fs::rename(&tmp, &dst).or_else(|_| {
        let _ = fs::remove_file(&dst);
        fs::rename(&tmp, &dst)
    });
    if tmp.exists() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}

fn allocate_hero_id(lib: &mut DancerLibrary, name_hint: &str) -> (u64, String) {
    lib.next_seq = lib.next_seq.saturating_add(1);
    let seq = lib.next_seq;
    let stem = sanitize_id_stem(name_hint);
    let mut id = format!("hero_{seq}_{stem}");
    while lib.entries.iter().any(|e| e.id == id) {
        lib.next_seq = lib.next_seq.saturating_add(1);
        id = format!("hero_{}_{stem}", lib.next_seq);
    }
    (seq, id)
}

pub fn add_gif_hero_to(
    lib_dir: &Path,
    lib: &mut DancerLibrary,
    src_path: &Path,
) -> Result<CustomHeroEntry, String> {
    let ext = has_valid_ext(src_path)?;
    let _anim = decode_custom_anim(src_path)
        .ok_or_else(|| "Не удалось прочитать GIF или изображение".to_string())?;
    let name = display_name_from_path(src_path);
    let (seq, id) = allocate_hero_id(lib, &name);
    let dir = hero_dir_in(lib_dir, &id);
    fs::create_dir_all(&dir).map_err(|e| format!("Ошибка папки: {e}"))?;
    let dst = dir.join(format!("{MAIN_SLOT_NAME}.{ext}"));
    fs::copy(src_path, &dst).map_err(|e| format!("Ошибка копирования: {e}"))?;
    let entry = CustomHeroEntry {
        id,
        name,
        created_seq: seq,
    };
    lib.entries.push(entry.clone());
    save_library_to(lib_dir, lib)?;
    Ok(entry)
}

pub fn delete_hero_from(
    lib_dir: &Path,
    lib: &mut DancerLibrary,
    id: &str,
) -> Result<String, String> {
    if !is_safe_hero_id(id) {
        return Err("Некорректный ID гифки".to_string());
    }
    let Some(pos) = lib.entries.iter().position(|e| e.id == id) else {
        return Err("Гифка не найдена".to_string());
    };
    let removed = lib.entries.remove(pos);
    let dir = hero_dir_in(lib_dir, id);
    if dir.exists() {
        let _ = fs::remove_dir_all(&dir);
    }
    save_library_to(lib_dir, lib)?;
    Ok(format!("Удалено: {}", removed.name))
}

struct SpriteFrame {
    rgba: Vec<u8>,
    delay_sec: f32,
}

struct SpriteAnim {
    width: usize,
    height: usize,
    frames: Vec<SpriteFrame>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveSprite {
    Toothless,
    Breakdance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpriteRef {
    Builtin(ActiveSprite),
    CustomMain,
}

struct FloorGlowParams {
    anchor_x: f32,
    floor_y: f32,
    draw_w: f32,
    scale_f: f32,
    hop_y: f32,
    energy: f32,
    drop: f32,
    idle: f32,
    impact: f32,
}

struct SpriteBlit<'a> {
    anim: &'a SpriteAnim,
    frame_idx: usize,
    pivot_x: f32,
    pivot_y: f32,
    draw_w: f32,
    draw_h: f32,
    sx: f32,
    sy: f32,
    tilt_rad: f32,
    flipped: bool,
    desat: f32,
    opacity: f32,
}

struct DancerGeom {
    anchor_x: f32,
    floor_y: f32,
    draw_w: f32,
    draw_h: f32,
    min_ax: f32,
    max_ax: f32,
    target_h: f32,
}

static TOOTHLESS_ANIM: OnceLock<Option<SpriteAnim>> = OnceLock::new();
static BREAKDANCE_ANIM: OnceLock<Option<SpriteAnim>> = OnceLock::new();

fn frames_to_sprite_anim(decoded: Vec<Frame>, max_dim: Option<u32>) -> Option<SpriteAnim> {
    if decoded.is_empty() {
        return None;
    }

    let first_buf = decoded[0].buffer();
    let full_w = first_buf.width() as usize;
    let full_h = first_buf.height() as usize;
    if full_w == 0 || full_h == 0 {
        return None;
    }

    let mut min_x = full_w;
    let mut min_y = full_h;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut any_opaque = false;

    for frame in &decoded {
        let img = frame.buffer();
        let fw = img.width() as usize;
        let fh = img.height() as usize;
        if fw != full_w || fh != full_h {
            continue;
        }
        let raw = img.as_raw();
        for (px_idx, px) in raw.as_chunks::<4>().0.iter().enumerate() {
            if px[3] > ALPHA_THRESHOLD {
                let x = px_idx % full_w;
                let y = px_idx / full_w;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                any_opaque = true;
            }
        }
    }

    let (crop_x, crop_y, crop_w, crop_h) = if any_opaque && min_x <= max_x && min_y <= max_y {
        (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
    } else {
        (0, 0, full_w, full_h)
    };

    let (out_w, out_h, needs_resize) = if let Some(limit) = max_dim {
        let largest = crop_w.max(crop_h) as u32;
        if largest > limit {
            let ratio = limit as f32 / largest as f32;
            let nw = ((crop_w as f32 * ratio).round() as usize).clamp(1, limit as usize);
            let nh = ((crop_h as f32 * ratio).round() as usize).clamp(1, limit as usize);
            (nw, nh, true)
        } else {
            (crop_w, crop_h, false)
        }
    } else {
        (crop_w, crop_h, false)
    };

    let mut frames = Vec::with_capacity(decoded.len());
    let row_bytes = crop_w * 4;
    for frame in &decoded {
        let img = frame.buffer();
        if img.width() as usize != full_w || img.height() as usize != full_h {
            continue;
        }
        let raw = img.as_raw();
        let mut cropped = Vec::with_capacity(crop_w * crop_h * 4);
        for row in crop_y..(crop_y + crop_h) {
            let start = (row * full_w + crop_x) * 4;
            cropped.extend_from_slice(&raw[start..start + row_bytes]);
        }
        let rgba = if needs_resize {
            let src_img = RgbaImage::from_raw(crop_w as u32, crop_h as u32, cropped)?;
            resize(&src_img, out_w as u32, out_h as u32, FilterType::Triangle).into_raw()
        } else {
            cropped
        };
        let (num, den) = frame.delay().numer_denom_ms();
        let ms = if den == 0 {
            100.0
        } else {
            let raw = num as f32 / den as f32;
            // Standard GIF convention: 0..=10ms delays default to 100ms (10 FPS) instead of hyper-speed
            if raw <= 10.0 {
                100.0
            } else {
                raw.clamp(16.0, 250.0)
            }
        };
        frames.push(SpriteFrame {
            rgba,
            delay_sec: ms / 1000.0,
        });
    }

    if frames.is_empty() {
        return None;
    }

    Some(SpriteAnim {
        width: out_w,
        height: out_h,
        frames,
    })
}

fn decode_gif(bytes: &[u8], max_dim: Option<u32>, max_frames: usize) -> Option<SpriteAnim> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
    let decoded: Vec<Frame> = decoder
        .into_frames()
        .take(max_frames)
        .filter_map(Result::ok)
        .collect();
    frames_to_sprite_anim(decoded, max_dim)
}

fn decode_custom_anim(path: &Path) -> Option<SpriteAnim> {
    let bytes = fs::read(path).ok()?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "gif" {
        return decode_gif(&bytes, Some(MAX_CUSTOM_DIM), MAX_CUSTOM_FRAMES);
    }
    if ext == "webp" {
        if let Ok(dec) = WebPDecoder::new(Cursor::new(bytes.as_slice())) {
            if dec.has_animation() {
                let decoded: Vec<Frame> = dec
                    .into_frames()
                    .take(MAX_CUSTOM_FRAMES)
                    .filter_map(Result::ok)
                    .collect();
                return frames_to_sprite_anim(decoded, Some(MAX_CUSTOM_DIM));
            }
        }
    }
    let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
    frames_to_sprite_anim(vec![Frame::new(rgba)], Some(MAX_CUSTOM_DIM))
}

fn downsample_anim_thumb_20(anim: &SpriteAnim) -> Option<Vec<(u8, u8, u8, u8)>> {
    let frame = anim.frames.first()?;
    if anim.width == 0 || anim.height == 0 || frame.rgba.len() < anim.width * anim.height * 4 {
        return None;
    }
    let out_sz = 20usize;
    let sw = anim.width as f32;
    let sh = anim.height as f32;
    let sc = (out_sz as f32 / sw.max(sh)).min(out_sz as f32 / 1.0);
    let dw = (sw * sc).round().clamp(1.0, out_sz as f32);
    let dh = (sh * sc).round().clamp(1.0, out_sz as f32);
    let ox = (out_sz as f32 - dw) * 0.5;
    let oy = (out_sz as f32 - dh) * 0.5;
    let mut out = vec![(0u8, 0u8, 0u8, 0u8); out_sz * out_sz];
    for y in 0..out_sz {
        let sy_f = (y as f32 + 0.5 - oy) / sc;
        if sy_f < 0.0 || sy_f >= sh {
            continue;
        }
        let sy = (sy_f.floor() as usize).min(anim.height - 1);
        for x in 0..out_sz {
            let sx_f = (x as f32 + 0.5 - ox) / sc;
            if sx_f < 0.0 || sx_f >= sw {
                continue;
            }
            let sx = (sx_f.floor() as usize).min(anim.width - 1);
            let idx = (sy * anim.width + sx) * 4;
            out[y * out_sz + x] = (
                frame.rgba[idx],
                frame.rgba[idx + 1],
                frame.rgba[idx + 2],
                frame.rgba[idx + 3],
            );
        }
    }
    Some(out)
}

/// Returns a cached-friendly 20x20 straight-RGBA thumbnail of the first frame for a hero ID.
pub fn hero_thumbnail_20(id: &str, lib_dir: &Path) -> Option<Vec<(u8, u8, u8, u8)>> {
    if let Some(kind) = DancerKind::from_hero_id(id) {
        let anim = match kind {
            DancerKind::Breakdance => builtin_anim(ActiveSprite::Breakdance)?,
            DancerKind::Combo | DancerKind::Toothless => builtin_anim(ActiveSprite::Toothless)?,
        };
        return downsample_anim_thumb_20(anim);
    }
    if !is_safe_hero_id(id) {
        return None;
    }
    let dir = hero_dir_in(lib_dir, id);
    for ext in PACK_EXTS {
        let p = dir.join(format!("{MAIN_SLOT_NAME}.{ext}"));
        if !p.is_file() {
            continue;
        }
        let bytes = fs::read(&p).ok()?;
        let anim = if ext == "gif" {
            decode_gif(&bytes, Some(48), 1)?
        } else {
            let rgba = image::load_from_memory(&bytes).ok()?.to_rgba8();
            frames_to_sprite_anim(vec![Frame::new(rgba)], Some(48))?
        };
        return downsample_anim_thumb_20(&anim);
    }
    None
}

fn resolve_anim_from(
    custom_main: Option<&SpriteAnim>,
    r: SpriteRef,
) -> Option<&SpriteAnim> {
    match r {
        SpriteRef::Builtin(b) => builtin_anim(b),
        SpriteRef::CustomMain => custom_main,
    }
}

fn segment_bounds_for(
    active_ref: SpriteRef,
    drop_active: bool,
    frame_idx: usize,
    len: usize,
) -> (usize, usize, bool) {
    if len == 0 {
        return (0, 0, false);
    }
    if active_ref == SpriteRef::Builtin(ActiveSprite::Breakdance) {
        let last = len - 1;
        if drop_active {
            let spin_start = BREAKDANCE_SPIN_START.min(last);
            let in_entry = frame_idx < spin_start;
            (spin_start, len, in_entry)
        } else {
            (0, BREAKDANCE_GROOVE_END.min(len).max(1), false)
        }
    } else {
        (0, len, false)
    }
}

fn toothless_anim() -> Option<&'static SpriteAnim> {
    TOOTHLESS_ANIM
        .get_or_init(|| decode_gif(TOOTHLESS_GIF, None, usize::MAX))
        .as_ref()
}

fn breakdance_anim() -> Option<&'static SpriteAnim> {
    BREAKDANCE_ANIM
        .get_or_init(|| decode_gif(BREAKDANCE_GIF, None, usize::MAX))
        .as_ref()
}

fn builtin_anim(sprite: ActiveSprite) -> Option<&'static SpriteAnim> {
    match sprite {
        ActiveSprite::Toothless => toothless_anim(),
        ActiveSprite::Breakdance => breakdance_anim(),
    }
}

pub struct DancerState {
    pub id: String,
    kind: DancerKind,
    side: DancerSide,
    anchor_t: f32,
    active_custom_id: Option<String>,
    custom_main: Option<SpriteAnim>,
    active_ref: SpriteRef,
    frame_idx: usize,
    frame_accum: f32,
    prev_ref: Option<SpriteRef>,
    prev_frame_idx: usize,
    swap_fade: f32,
    idle_level: f32,
    buildup_level: f32,
    drop_level: f32,
    energy_smooth: f32,
    drop_active: bool,
    drop_hold_timer: f32,
    idle_timer: f32,
    idle_phase: f32,
    hop_y: f32,
    hop_vy: f32,
    squash_pulse: f32,
    flipped: bool,
    flip_cooldown: f32,
    tilt_rad: f32,
    spin_rad: f32,
    spin_vel: f32,
    jitter_phase: f32,
    jitter_x: f32,
    impact_flash: f32,
    grabbed: bool,
    grab_last_px: f32,
    grab_last_py: f32,
    grab_vel_x: f32,
    grab_vel_y: f32,
    grab_moved_px: f32,
    toss_vx_norm: f32,
    edge_x: f32,
    edge_dir: f32,
    edge_patrol_speed: f32,
}

impl Default for DancerState {
    fn default() -> Self {
        Self::new()
    }
}

impl DancerState {
    pub fn new() -> Self {
        Self {
            id: DancerKind::Combo.hero_id().to_string(),
            kind: DancerKind::Combo,
            side: DancerSide::Right,
            anchor_t: 1.0,
            active_custom_id: None,
            custom_main: None,
            active_ref: SpriteRef::Builtin(ActiveSprite::Toothless),
            frame_idx: 0,
            frame_accum: 0.0,
            prev_ref: None,
            prev_frame_idx: 0,
            swap_fade: 0.0,
            idle_level: 1.0,
            buildup_level: 0.0,
            drop_level: 0.0,
            energy_smooth: 0.0,
            drop_active: false,
            drop_hold_timer: 0.0,
            idle_timer: 1.0,
            idle_phase: 0.0,
            hop_y: 0.0,
            hop_vy: 0.0,
            squash_pulse: 0.0,
            flipped: false,
            flip_cooldown: 0.0,
            tilt_rad: 0.0,
            spin_rad: 0.0,
            spin_vel: 0.0,
            jitter_phase: 0.0,
            jitter_x: 0.0,
            impact_flash: 0.0,
            grabbed: false,
            grab_last_px: 0.0,
            grab_last_py: 0.0,
            grab_vel_x: 0.0,
            grab_vel_y: 0.0,
            grab_moved_px: 0.0,
            toss_vx_norm: 0.0,
            edge_x: 0.16,
            edge_dir: 1.0,
            edge_patrol_speed: 0.0,
        }
    }

    fn resolve_anim(&self, r: SpriteRef) -> Option<&SpriteAnim> {
        resolve_anim_from(self.custom_main.as_ref(), r)
    }

    fn is_custom_active(&self) -> bool {
        self.active_custom_id.is_some() && self.custom_main.is_some()
    }

    fn load_single_from_dir(dir: &Path) -> Option<SpriteAnim> {
        for ext in PACK_EXTS {
            let candidate = dir.join(format!("{MAIN_SLOT_NAME}.{ext}"));
            if candidate.is_file() {
                if let Some(anim) = decode_custom_anim(&candidate) {
                    return Some(anim);
                }
            }
        }
        None
    }

    pub fn load_active_hero(
        &mut self,
        entry: Option<&CustomHeroEntry>,
        lib_dir: &Path,
    ) -> usize {
        self.custom_main = None;
        let mut loaded = 0usize;
        if let Some(e) = entry {
            let dir = hero_dir_in(lib_dir, &e.id);
            if let Some(anim) = Self::load_single_from_dir(&dir) {
                self.active_custom_id = Some(e.id.clone());
                self.custom_main = Some(anim);
                loaded = 1;
            } else {
                self.active_custom_id = None;
            }
        } else {
            self.active_custom_id = None;
        }
        let desired = self.desired_ref();
        self.prev_ref = None;
        self.swap_fade = 0.0;
        self.active_ref = desired;
        self.frame_idx = 0;
        self.frame_accum = 0.0;
        loaded
    }

    pub fn set_id(&mut self, id: String) {
        self.id = id;
    }

    pub fn set_edge_spawn(&mut self, x: f32, dir: f32) {
        self.edge_x = x.clamp(0.0, 1.0);
        self.edge_dir = if dir < 0.0 { -1.0 } else { 1.0 };
    }

    pub fn is_airborne_or_moving(&self) -> bool {
        self.hop_y > 2.0 || self.toss_vx_norm.abs() > 0.12
    }

    pub fn set_kind(&mut self, kind: DancerKind) {
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        let desired = self.desired_ref();
        if desired != self.active_ref {
            self.switch_sprite(desired);
        }
    }

    #[cfg(test)]
    pub fn set_side(&mut self, side: DancerSide) {
        self.side = side;
        self.anchor_t = match side {
            DancerSide::Right => 1.0,
            DancerSide::Left => 0.0,
        };
    }

    pub fn set_anchor_t(&mut self, t: f32) {
        self.anchor_t = t.clamp(0.0, 1.0);
        self.side = if self.anchor_t >= 0.5 {
            DancerSide::Right
        } else {
            DancerSide::Left
        };
    }

    pub fn is_grabbed(&self) -> bool {
        self.grabbed
    }

    fn geom(&self, w: usize, h: usize, scale_f: f32) -> Option<DancerGeom> {
        if w < 64 || h < 48 {
            return None;
        }
        let anim = self.resolve_anim(self.active_ref)?;
        let compact = (h as f32) < 165.0 * scale_f;
        let target_h = if compact {
            (h as f32 * 0.54).clamp(44.0 * scale_f, 74.0 * scale_f)
        } else {
            (h as f32 * 0.44).clamp(64.0 * scale_f, 136.0 * scale_f)
        };
        let margin_x = 12.0 * scale_f;
        let floor_y = (h as f32) - (8.0 * scale_f);
        let aspect = (anim.width as f32 / anim.height.max(1) as f32).max(0.25);
        let draw_w = (target_h * aspect).min(w as f32 * 0.34);
        let draw_h = draw_w / aspect;
        let min_ax = margin_x + draw_w * 0.5;
        let max_ax = ((w as f32) - margin_x - draw_w * 0.5).max(min_ax);
        let anchor_x = min_ax + self.anchor_t.clamp(0.0, 1.0) * (max_ax - min_ax);
        Some(DancerGeom {
            anchor_x,
            floor_y,
            draw_w,
            draw_h,
            min_ax,
            max_ax,
            target_h,
        })
    }

    pub fn screen_bounds(
        &self,
        w: usize,
        h: usize,
        scale_f: f32,
    ) -> Option<(f32, f32, f32, f32, f32, f32)> {
        let g = self.geom(w, h, scale_f)?;
        let cx = g.anchor_x + self.jitter_x * scale_f;
        let cy = g.floor_y - self.hop_y * scale_f - g.draw_h * 0.5;
        Some((cx, cy, g.draw_w, g.draw_h, g.min_ax, g.max_ax))
    }

    pub fn hit_test(&self, px: f32, py: f32, w: usize, h: usize, scale_f: f32) -> bool {
        let Some((cx, cy, dw, dh, _, _)) = self.screen_bounds(w, h, scale_f) else {
            return false;
        };
        let hw = dw * 0.52;
        let hh = dh * 0.54;
        px >= cx - hw && px <= cx + hw && py >= cy - hh && py <= cy + hh
    }

    pub fn begin_grab(&mut self, px: f32, py: f32) {
        self.grabbed = true;
        self.toss_vx_norm = 0.0;
        self.grab_last_px = px;
        self.grab_last_py = py;
        self.grab_vel_x = 0.0;
        self.grab_vel_y = 0.0;
        self.grab_moved_px = 0.0;
        self.squash_pulse = 0.35;
    }

    pub fn drag_to(&mut self, px: f32, py: f32, dt: f32, w: usize, h: usize, scale_f: f32) {
        if !self.grabbed {
            return;
        }
        let dt = dt.clamp(0.004, 0.08);
        let dx = px - self.grab_last_px;
        let dy = py - self.grab_last_py;
        self.grab_last_px = px;
        self.grab_last_py = py;
        self.grab_moved_px += (dx * dx + dy * dy).sqrt();
        let ivx = dx / dt;
        let ivy = dy / dt;
        self.grab_vel_x += (ivx - self.grab_vel_x) * 0.45;
        self.grab_vel_y += (ivy - self.grab_vel_y) * 0.45;

        if let Some(g) = self.geom(w, h, scale_f) {
            let span = (g.max_ax - g.min_ax).max(1.0);
            self.set_anchor_t((px - g.min_ax) / span);
            let max_lift = (h as f32 * 0.72 / scale_f.max(0.5)).max(24.0);
            self.hop_y = ((g.floor_y - py) / scale_f.max(0.5)).clamp(0.0, max_lift);
            self.hop_vy = 0.0;
        }
        self.tilt_rad = (-ivx * 0.0005).clamp(-0.35, 0.35);
    }

    pub fn end_grab(&mut self, w: usize, h: usize, scale_f: f32) -> f32 {
        if !self.grabbed {
            return self.anchor_t;
        }
        self.grabbed = false;
        if self.grab_moved_px < 6.0 * scale_f {
            self.hop_vy = self.hop_vy.max(145.0);
            self.flipped = !self.flipped;
            self.squash_pulse = 0.65;
            self.impact_flash = 0.8;
            return self.anchor_t;
        }
        self.hop_vy = (-self.grab_vel_y / scale_f.max(0.5) * 0.55).clamp(-120.0, 260.0);
        let span_x = self
            .geom(w, h, scale_f)
            .map(|g| (g.max_ax - g.min_ax).max(60.0))
            .unwrap_or(200.0);
        self.toss_vx_norm = (self.grab_vel_x / span_x).clamp(-2.8, 2.8);
        if self.hop_vy > 150.0 {
            let dir = if self.toss_vx_norm >= 0.0 { 1.0 } else { -1.0 };
            self.spin_vel = dir * TAU * 1.4;
        }
        self.anchor_t
    }

    pub fn on_character_collision(&mut self, dir_x: f32, power: f32) {
        let p = power.clamp(0.35, 1.5);
        let dx = if dir_x.abs() < 0.15 { 1.0 } else { dir_x.signum() };
        self.hop_vy = self.hop_vy.max(115.0 + 115.0 * p);
        let impulse = dx * (0.55 + 0.85 * p);
        self.toss_vx_norm = if self.toss_vx_norm * dx < 0.0 {
            ((-self.toss_vx_norm * 0.5).abs().max(impulse.abs()) * dx).clamp(-2.8, 2.8)
        } else {
            (self.toss_vx_norm + impulse).clamp(-2.8, 2.8)
        };
        self.flipped = !self.flipped;
        self.squash_pulse = 0.78;
        self.impact_flash = 1.0;
        if p > 0.65 {
            self.spin_vel = dx * TAU * (0.85 + 0.45 * p);
        }
    }

    fn builtin_ref(&self) -> SpriteRef {
        if self.drop_active {
            match self.kind {
                DancerKind::Toothless => SpriteRef::Builtin(ActiveSprite::Toothless),
                DancerKind::Combo | DancerKind::Breakdance => {
                    SpriteRef::Builtin(ActiveSprite::Breakdance)
                }
            }
        } else {
            match self.kind {
                DancerKind::Breakdance => SpriteRef::Builtin(ActiveSprite::Breakdance),
                DancerKind::Combo | DancerKind::Toothless => {
                    SpriteRef::Builtin(ActiveSprite::Toothless)
                }
            }
        }
    }

    fn desired_ref(&self) -> SpriteRef {
        if self.is_custom_active() {
            SpriteRef::CustomMain
        } else {
            self.builtin_ref()
        }
    }

    fn switch_sprite(&mut self, next: SpriteRef) {
        if self.active_ref == next {
            return;
        }
        self.prev_ref = Some(self.active_ref);
        self.prev_frame_idx = self.frame_idx;
        self.swap_fade = 1.0;
        self.active_ref = next;
        self.frame_accum = 0.0;
        if next == SpriteRef::Builtin(ActiveSprite::Breakdance) && self.drop_active {
            let last = breakdance_anim()
                .map(|a| a.frames.len().saturating_sub(1))
                .unwrap_or(0);
            self.frame_idx = BREAKDANCE_DROP_ENTRY.min(last);
        } else {
            self.frame_idx = 0;
        }
    }

    pub fn is_settled(&self) -> bool {
        self.idle_level >= 0.98
            && !self.grabbed
            && self.hop_y <= 0.5
            && self.toss_vx_norm.abs() < 0.02
            && self.swap_fade <= 0.001
    }

    pub fn update(&mut self, dt: f32, tel: &MusicTelemetry, active_audio: bool) {
        let dt = dt.clamp(0.0, 0.08);
        if dt <= 0.0 {
            return;
        }

        self.impact_flash *= (-4.8 * dt).exp();

        let is_idle_now = !active_audio || tel.is_silent || tel.music_confidence < 0.28;
        if is_idle_now {
            self.idle_timer += dt;
        } else {
            self.idle_timer = 0.0;
        }

        let was_drop = self.drop_active;
        if !is_idle_now
            && (tel.mood == MusicMood::Drop || tel.drop_erupted || tel.drop_intensity >= 0.56)
        {
            self.drop_active = true;
            self.drop_hold_timer = DROP_HOLD_SEC;
        } else if !is_idle_now && (tel.mood == MusicMood::Drop || tel.drop_intensity >= 0.42) {
            self.drop_hold_timer = DROP_HOLD_SEC;
        } else {
            self.drop_hold_timer = (self.drop_hold_timer - dt).max(0.0);
            if self.idle_timer > 0.45 || self.drop_hold_timer <= 0.0 {
                self.drop_active = false;
            }
        }

        let target_idle = if is_idle_now { 1.0 } else { 0.0 };
        let k_idle = 1.0 - (-(if is_idle_now { 4.5 } else { 8.0 }) * dt).exp();
        self.idle_level += (target_idle - self.idle_level) * k_idle;

        let target_buildup =
            if !is_idle_now && (tel.mood == MusicMood::Buildup || tel.pre_drop_armed) {
                tel.buildup_charge.clamp(0.25, 1.0)
            } else {
                0.0
            };
        let k_build = 1.0 - (-8.0 * dt).exp();
        self.buildup_level += (target_buildup - self.buildup_level) * k_build;

        let target_drop = if !is_idle_now && self.drop_active {
            tel.drop_intensity.clamp(0.45, 1.0)
        } else {
            0.0
        };
        let k_drop = 1.0 - (-(if target_drop > self.drop_level { 14.0 } else { 4.5 }) * dt).exp();
        self.drop_level += (target_drop - self.drop_level) * k_drop;

        let target_energy = if is_idle_now {
            0.0
        } else {
            tel.energy.clamp(0.0, 1.0)
        };
        let k_energy = 1.0 - (-8.0 * dt).exp();
        self.energy_smooth += (target_energy - self.energy_smooth) * k_energy;

        let desired = self.desired_ref();
        if desired != self.active_ref {
            self.switch_sprite(desired);
        } else if self.active_ref == SpriteRef::Builtin(ActiveSprite::Breakdance)
            && was_drop != self.drop_active
        {
            self.prev_ref = Some(self.active_ref);
            self.prev_frame_idx = self.frame_idx;
            self.swap_fade = 1.0;
            self.frame_accum = 0.0;
            if self.drop_active {
                let last = breakdance_anim()
                    .map(|a| a.frames.len().saturating_sub(1))
                    .unwrap_or(0);
                self.frame_idx = BREAKDANCE_DROP_ENTRY.min(last);
            } else {
                self.frame_idx = 0;
            }
        }

        if self.swap_fade > 0.0 {
            self.swap_fade = (self.swap_fade - dt / SWAP_FADE_SEC).max(0.0);
            if self.swap_fade <= 0.001 {
                self.swap_fade = 0.0;
                self.prev_ref = None;
            }
        }

        let is_custom = self.active_ref == SpriteRef::CustomMain;
        if (!is_idle_now || (is_custom && active_audio)) && !self.grabbed {
            self.idle_phase = (self.idle_phase + dt * 2.1).rem_euclid(TAU);
        }

        // Custom GIFs always sync to BPM while playing and freeze cleanly when playback stops.
        let pause_frames = if is_custom {
            !active_audio
        } else {
            !active_audio || self.idle_level > 0.65
        };
        if pause_frames && !self.grabbed {
            if !is_custom {
                self.frame_idx = 0;
            }
            self.frame_accum = 0.0;
        } else if let Some(anim) = resolve_anim_from(self.custom_main.as_ref(), self.active_ref) {
            let len = anim.frames.len();
            if len > 1 {
                let (loop_start, loop_end, in_entry) =
                    segment_bounds_for(self.active_ref, self.drop_active, self.frame_idx, len);
                let seg_len = loop_end.saturating_sub(loop_start);
                let bpm_ratio = (tel.bpm / 120.0).clamp(0.68, 1.65);
                let fallback_speed = if is_custom {
                    bpm_ratio
                } else if self.drop_active {
                    match self.active_ref {
                        SpriteRef::Builtin(ActiveSprite::Breakdance) => {
                            ((1.25 + 0.65 * tel.drop_intensity) * bpm_ratio).clamp(1.10, 2.10)
                        }
                        _ => ((1.40 + 0.65 * tel.drop_intensity) * bpm_ratio).clamp(1.25, 2.15),
                    }
                } else if tel.mood == MusicMood::Buildup || tel.pre_drop_armed {
                    (1.10 + 0.35 * tel.buildup_charge) * bpm_ratio
                } else if tel.mood == MusicMood::Groove {
                    (0.95 + 0.40 * tel.energy) * bpm_ratio
                } else {
                    (0.75 + 0.30 * tel.energy) * bpm_ratio
                };

                // Beat-locked soft PLL phase synchronization
                let speed = if !in_entry
                    && seg_len >= 4
                    && tel.bpm >= 60.0
                    && tel.pulse_clarity > 0.10
                {
                    let loop_dur_sec: f32 = anim.frames[loop_start..loop_end]
                        .iter()
                        .map(|f| f.delay_sec.max(0.016))
                        .sum();
                    let beat_sec = 60.0 / tel.bpm.clamp(70.0, 185.0);
                    let raw_beats = (loop_dur_sec / beat_sec).max(0.5);
                    let grid = [1.0f32, 2.0, 4.0, 8.0, 16.0];
                    let mut beats_per_cycle = grid[0];
                    let mut best_dist = f32::INFINITY;
                    for g in grid {
                        let d = (g / raw_beats).ln().abs();
                        if d < best_dist {
                            best_dist = d;
                            beats_per_cycle = g;
                        }
                    }
                    if self.drop_active && beats_per_cycle >= 2.0 {
                        beats_per_cycle *= 0.5;
                    }
                    let base_speed = (loop_dur_sec / (beats_per_cycle * beat_sec)).clamp(0.65, 2.20);
                    let beat_total = tel.bar_count as f32 * 4.0 + tel.bar_phase * 4.0;
                    let target_phase = (beat_total / beats_per_cycle).rem_euclid(1.0);
                    let anim_phase =
                        ((self.frame_idx.saturating_sub(loop_start)) as f32 / seg_len as f32)
                            .clamp(0.0, 0.999);
                    let mut err = target_phase - anim_phase;
                    if err > 0.5 {
                        err -= 1.0;
                    } else if err < -0.5 {
                        err += 1.0;
                    }
                    let lock = tel.pulse_clarity.clamp(0.0, 1.0);
                    let pll = (1.0 + err * 1.8 * lock).clamp(0.75, 1.35);
                    (base_speed * pll).clamp(0.60, 2.25)
                } else {
                    fallback_speed
                };

                self.frame_accum += dt * speed;
                let last = len - 1;
                let mut steps = 0usize;
                while steps < 6 {
                    let cur_idx = self.frame_idx.min(last);
                    let delay = anim.frames[cur_idx].delay_sec.max(0.016);
                    if self.frame_accum < delay {
                        break;
                    }
                    self.frame_accum -= delay;
                    steps += 1;
                    if self.active_ref == SpriteRef::Builtin(ActiveSprite::Breakdance) {
                        if self.drop_active {
                            let spin_start = BREAKDANCE_SPIN_START.min(last);
                            if self.frame_idx >= last {
                                self.frame_idx = spin_start;
                            } else {
                                self.frame_idx += 1;
                            }
                        } else {
                            let groove_len = BREAKDANCE_GROOVE_END.min(len).max(1);
                            self.frame_idx = (self.frame_idx + 1) % groove_len;
                        }
                    } else {
                        self.frame_idx = (self.frame_idx + 1) % len;
                    }
                }
            }
        }

        if !self.grabbed {
            // Horizontal toss slide along the floor with soft wall bounces
            if self.toss_vx_norm.abs() > 0.01 {
                self.anchor_t += self.toss_vx_norm * dt;
                if self.anchor_t <= 0.0 {
                    self.anchor_t = 0.0;
                    self.toss_vx_norm = self.toss_vx_norm.abs() * 0.65;
                    self.squash_pulse = self.squash_pulse.max(0.35);
                } else if self.anchor_t >= 1.0 {
                    self.anchor_t = 1.0;
                    self.toss_vx_norm = -self.toss_vx_norm.abs() * 0.65;
                    self.squash_pulse = self.squash_pulse.max(0.35);
                }
                self.side = if self.anchor_t >= 0.5 {
                    DancerSide::Right
                } else {
                    DancerSide::Left
                };
                self.toss_vx_norm *= (-3.8 * dt).exp();
            } else {
                self.toss_vx_norm = 0.0;
            }

            // Vertical kick hops / toss gravity
            if tel.drop_erupted && !is_idle_now {
                self.hop_vy = self.hop_vy.max(155.0);
                self.squash_pulse = 0.85;
            }
            if tel.kick_hit && tel.kick_strength > 0.28 && !is_idle_now && self.hop_y <= 2.0 {
                if self.drop_active {
                    self.hop_vy = self.hop_vy.max(75.0 + 70.0 * tel.kick_strength);
                    self.squash_pulse = self.squash_pulse.max(0.55 * tel.kick_strength);
                } else {
                    self.hop_vy = self.hop_vy.max(22.0 + 26.0 * tel.kick_strength);
                    self.squash_pulse = self.squash_pulse.max(0.28 * tel.kick_strength);
                }
            }

            if self.hop_y > 0.0 || self.hop_vy != 0.0 {
                self.hop_vy -= 680.0 * dt;
                self.hop_y += self.hop_vy * dt;
                self.spin_rad += self.spin_vel * dt;
                if self.hop_y <= 0.0 {
                    if self.hop_vy < -45.0 {
                        self.squash_pulse =
                            self.squash_pulse.max((-self.hop_vy / 220.0).min(0.45));
                    }
                    self.hop_y = 0.0;
                    self.hop_vy = 0.0;
                    self.spin_vel = 0.0;
                }
            } else {
                self.spin_rad *= (-14.0 * dt).exp();
                self.spin_vel = 0.0;
            }
        }
        self.squash_pulse *= (-12.0 * dt).exp();

        // Snare horizontal mirror flip
        self.flip_cooldown = (self.flip_cooldown - dt).max(0.0);
        if !is_idle_now
            && tel.snare_hit
            && tel.snare_strength > 0.42
            && self.flip_cooldown <= 0.0
            && (self.drop_active || tel.energy > 0.45)
        {
            self.flipped = !self.flipped;
            self.flip_cooldown = FLIP_COOLDOWN_SEC;
        }

        // Beat tilt & melodic sway
        if !self.grabbed {
            let target_tilt = if is_idle_now {
                0.0
            } else {
                let sway = (tel.beat_phase * TAU).sin() * (0.045 + 0.065 * self.drop_level);
                let melody = tel.melody_delta.clamp(-1.0, 1.0) * 0.04 * (1.0 - self.idle_level);
                (sway + melody).clamp(-0.18, 0.18)
            };
            let k_tilt = 1.0 - (-12.0 * dt).exp();
            self.tilt_rad += (target_tilt - self.tilt_rad) * k_tilt;
        }

        // Store patrol velocity for EdgeAura ribbon mode (stops cleanly when song pauses/stops)
        self.edge_patrol_speed = if !active_audio {
            0.0
        } else if !is_idle_now {
            (0.018 + 0.045 * self.energy_smooth + 0.045 * self.drop_level)
                * (1.0 - self.idle_level * 0.92)
        } else if is_custom {
            0.028
        } else {
            0.0
        };

        // Buildup micro-jitter while crouching
        if !self.grabbed && !is_idle_now && self.buildup_level > 0.25 {
            self.jitter_phase = (self.jitter_phase + dt * 52.0).rem_euclid(TAU);
            self.jitter_x = self.jitter_phase.sin() * 1.8 * self.buildup_level;
        } else {
            self.jitter_x *= (-16.0 * dt).exp();
        }
    }

    fn compute_scale(&self) -> (f32, f32) {
        let breath = self.idle_phase.sin() * 0.018 * self.idle_level;
        let crouch_y = 1.0 - 0.08 * self.buildup_level;
        let crouch_x = 1.0 + 0.06 * self.buildup_level;
        let squash = self.squash_pulse * 0.16;
        let sx = (crouch_x + squash - breath * 0.5).clamp(0.75, 1.28);
        let sy = (crouch_y - squash + breath).clamp(0.72, 1.25);
        (sx, sy)
    }

    pub fn draw(&self, buf: &mut [u32], w: usize, h: usize, scale_f: f32, pal: Palette) {
        if buf.len() < w * h {
            return;
        }
        let Some(g) = self.geom(w, h, scale_f) else {
            return;
        };
        let Some(anim) = self.resolve_anim(self.active_ref) else {
            return;
        };

        let glow = FloorGlowParams {
            anchor_x: g.anchor_x,
            floor_y: g.floor_y,
            draw_w: g.draw_w,
            scale_f,
            hop_y: self.hop_y,
            energy: self.energy_smooth,
            drop: self.drop_level,
            idle: self.idle_level,
            impact: self.impact_flash,
        };
        draw_floor_glow(buf, w, h, &glow, pal);

        let (sx, sy) = self.compute_scale();
        let pivot_x = g.anchor_x + self.jitter_x * scale_f;
        let pivot_y = g.floor_y - self.hop_y * scale_f;
        let desat = if self.is_custom_active() {
            0.0
        } else {
            0.38 * self.idle_level
        };
        let total_tilt = self.tilt_rad + self.spin_rad;

        if self.swap_fade > 0.01 {
            if let Some(prev_kind) = self.prev_ref {
                if let Some(prev_anim) = self.resolve_anim(prev_kind) {
                    let prev_aspect =
                        (prev_anim.width as f32 / prev_anim.height.max(1) as f32).max(0.25);
                    let prev_w = (g.target_h * prev_aspect).min(w as f32 * 0.34);
                    let prev_h = prev_w / prev_aspect;
                    let prev_blit = SpriteBlit {
                        anim: prev_anim,
                        frame_idx: self.prev_frame_idx,
                        pivot_x,
                        pivot_y,
                        draw_w: prev_w,
                        draw_h: prev_h,
                        sx,
                        sy,
                        tilt_rad: total_tilt,
                        flipped: self.flipped,
                        desat,
                        opacity: self.swap_fade,
                    };
                    draw_sprite_blit(buf, w, h, &prev_blit, false);
                }
            }
        }

        let cur_opacity = if self.swap_fade > 0.01 && self.prev_ref.is_some() {
            1.0 - self.swap_fade
        } else {
            1.0
        };
        let cur_blit = SpriteBlit {
            anim,
            frame_idx: self.frame_idx,
            pivot_x,
            pivot_y,
            draw_w: g.draw_w,
            draw_h: g.draw_h,
            sx,
            sy,
            tilt_rad: total_tilt,
            flipped: self.flipped,
            desat,
            opacity: cur_opacity,
        };
        draw_sprite_blit(buf, w, h, &cur_blit, false);
    }

    /// Advances continuous EdgeAura patrol, cleanly bouncing off the hover control bar without freezing or teleporting.
    pub fn step_edge_patrol(
        &mut self,
        dt: f32,
        active_audio: bool,
        avoid_norm: Option<(f32, f32)>,
    ) {
        if !active_audio {
            return;
        }
        advance_edge_patrol(
            &mut self.edge_x,
            &mut self.edge_dir,
            dt,
            self.edge_patrol_speed,
            avoid_norm,
        );
    }

    /// Draws a compact patrolling dancer along the EdgeAura ribbon (premultiplied alpha safe).
    /// Returns the painted vertical row span `(y0, y1_exclusive)` for dirty-rect DWM upload.
    pub fn draw_edge_aura(
        &self,
        buf: &mut [u32],
        w: usize,
        h: usize,
        scale_f: f32,
        pal: Palette,
    ) -> Option<(usize, usize)> {
        if w < 120 || h < 28 || buf.len() < w * h {
            return None;
        }
        let anim = self.resolve_anim(self.active_ref)?;
        let aspect = (anim.width as f32 / anim.height.max(1) as f32).max(0.25);
        let target_h = (44.0 * scale_f).min((h as f32 - 6.0 * scale_f).max(20.0));
        let draw_w = (target_h * aspect).min(72.0 * scale_f);
        let draw_h = draw_w / aspect;
        let pad_x = (draw_w * 0.5 + 16.0 * scale_f).min(w as f32 * 0.25);
        let ax = pad_x + self.edge_x.clamp(0.0, 1.0) * (w as f32 - pad_x * 2.0).max(1.0);
        let floor_y = h as f32 - 3.0 * scale_f;
        let hop = (self.hop_y * 0.14 * scale_f).min(8.0 * scale_f);
        let glow = FloorGlowParams {
            anchor_x: ax,
            floor_y,
            draw_w,
            scale_f: scale_f * 0.72,
            hop_y: hop,
            energy: self.energy_smooth,
            drop: self.drop_level,
            idle: self.idle_level,
            impact: self.impact_flash,
        };
        draw_floor_glow_ex(buf, w, h, &glow, pal, true);

        let (sx, sy) = self.compute_scale();
        let desat = if self.is_custom_active() {
            0.0
        } else {
            0.30 * self.idle_level
        };
        let flip = if self.idle_level > 0.7 && !self.is_custom_active() {
            self.flipped
        } else {
            self.edge_dir < 0.0
        };
        let blit = SpriteBlit {
            anim,
            frame_idx: self.frame_idx,
            pivot_x: ax + self.jitter_x * 0.4 * scale_f,
            pivot_y: floor_y - hop,
            draw_w,
            draw_h,
            sx,
            sy,
            tilt_rad: self.tilt_rad * 0.75,
            flipped: flip,
            desat,
            opacity: 0.94,
        };
        draw_sprite_blit(buf, w, h, &blit, true);
        let top_y = ((floor_y - hop - draw_h * sy - 6.0).floor().max(0.0) as usize).min(h);
        Some((top_y, h))
    }
}

fn draw_floor_glow(buf: &mut [u32], w: usize, h: usize, p: &FloorGlowParams, pal: Palette) {
    draw_floor_glow_ex(buf, w, h, p, pal, false);
}

fn draw_floor_glow_ex(
    buf: &mut [u32],
    w: usize,
    h: usize,
    p: &FloorGlowParams,
    pal: Palette,
    premul: bool,
) {
    let shadow_scale = (1.0 - (p.hop_y / 90.0).min(0.45)).max(0.5);
    let spot_rx = (p.draw_w * 0.56).min(w as f32 * 0.24).max(8.0);
    let spot_ry = ((8.0 + 3.5 * p.drop + 3.0 * p.impact) * p.scale_f).max(3.0);
    let shad_rx = (p.draw_w * 0.40 * shadow_scale).max(5.0);
    let shad_ry = (4.5 * p.scale_f * shadow_scale).max(2.0);

    let y0 = (p.floor_y - spot_ry - 2.0).floor().max(0.0) as i32;
    let y1 = (p.floor_y + spot_ry + 2.0).ceil().min((h - 1) as f32) as i32;

    let glow_col = lerp_rgb(pal.glow, pal.accent, (p.drop + p.impact * 0.6).min(1.0));
    let glow_strength = (0.10 + 0.16 * p.energy + 0.18 * p.drop) * (1.0 - 0.65 * p.idle)
        + p.impact * 0.28;
    let glow_cap = if premul { 0.55 } else { 0.68 };
    let shad_scale_a = if premul { 0.34 } else { 0.42 } * shadow_scale;

    let inv_spot_rx = 1.0 / spot_rx;
    let inv_spot_ry = 1.0 / spot_ry;
    let inv_shad_rx = 1.0 / shad_rx;
    let inv_shad_ry = 1.0 / shad_ry;
    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - p.floor_y;
        let ndy_spot = dy * inv_spot_ry;
        let ndy_spot2 = ndy_spot * ndy_spot;
        let ndy_shad = dy * inv_shad_ry;
        let ndy_shad2 = ndy_shad * ndy_shad;
        let has_spot = ndy_spot2 < 1.0 && glow_strength > 0.005;
        let has_shad = ndy_shad2 < 1.0;
        if !has_spot && !has_shad {
            continue;
        }
        let span = if has_spot {
            (1.0 - ndy_spot2).sqrt() * spot_rx
        } else {
            (1.0 - ndy_shad2).sqrt() * shad_rx
        };
        let x0 = (p.anchor_x - span - 1.0).floor().max(0.0) as i32;
        let x1 = (p.anchor_x + span + 1.0).ceil().min((w - 1) as f32) as i32;
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - p.anchor_x;
            if has_spot {
                let nsx = dx * inv_spot_rx;
                let d_spot = nsx * nsx + ndy_spot2;
                if d_spot < 1.0 {
                    let f = 1.0 - d_spot;
                    let a_q8 = ((f * f * glow_strength).min(glow_cap) * 256.0) as u32;
                    if premul {
                        blend_premul_px_q8(buf, w, h, x, y, glow_col, a_q8);
                    } else {
                        blend_px_q8(buf, w, h, x, y, glow_col, a_q8);
                    }
                }
            }
            if has_shad {
                let nhx = dx * inv_shad_rx;
                let d_shad = nhx * nhx + ndy_shad2;
                if d_shad < 1.0 {
                    let f = 1.0 - d_shad;
                    let a_q8 = (f * f.sqrt() * shad_scale_a * 256.0) as u32;
                    if premul {
                        blend_premul_px_q8(buf, w, h, x, y, (6, 8, 14), a_q8);
                    } else {
                        blend_px_q8(buf, w, h, x, y, (6, 8, 14), a_q8);
                    }
                }
            }
        }
    }
}

fn draw_sprite_blit(buf: &mut [u32], w: usize, h: usize, blit: &SpriteBlit<'_>, premul: bool) {
    if blit.opacity <= 0.005 || blit.anim.frames.is_empty() {
        return;
    }
    let sw = blit.anim.width;
    let sh = blit.anim.height;
    if sw == 0 || sh == 0 {
        return;
    }
    let frame_idx = blit.frame_idx.min(blit.anim.frames.len() - 1);
    let src = &blit.anim.frames[frame_idx].rgba;
    if src.len() < sw * sh * 4 {
        return;
    }

    let dw = (blit.draw_w * blit.sx).max(1.0);
    let dh = (blit.draw_h * blit.sy).max(1.0);
    let hw = dw * 0.5;
    let (sin_t, cos_t) = blit.tilt_rad.sin_cos();

    let corners = [(-hw, -dh), (hw, -dh), (-hw, 0.0), (hw, 0.0)];
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (cx, cy) in corners {
        let rx = blit.pivot_x + cx * cos_t - cy * sin_t;
        let ry = blit.pivot_y + cx * sin_t + cy * cos_t;
        min_x = min_x.min(rx);
        max_x = max_x.max(rx);
        min_y = min_y.min(ry);
        max_y = max_y.max(ry);
    }

    let x0 = (min_x.floor() as i32 - 1).max(0);
    let x1 = (max_x.ceil() as i32 + 1).min(w as i32 - 1);
    let y0 = (min_y.floor() as i32 - 1).max(0);
    let y1 = (max_y.ceil() as i32 + 1).min(h as i32 - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let max_sx = sw - 1;
    let max_sy = sh - 1;
    let inv_dw = 1.0 / dw;
    let inv_dh = 1.0 / dh;
    let max_sx_f = max_sx as f32;
    let max_sy_f = max_sy as f32;
    let do_desat = blit.desat > 0.005;
    let desat_q8 = (blit.desat.clamp(0.0, 1.0) * 256.0) as u32;
    let inv_desat_q8 = 256 - desat_q8;
    let op_q8 = (blit.opacity.clamp(0.0, 1.0) * 256.0) as u32;

    // Incremental UV steppers eliminate per-pixel rotation & flip arithmetic
    let du_dx = if blit.flipped {
        -cos_t * inv_dw * max_sx_f
    } else {
        cos_t * inv_dw * max_sx_f
    };
    let dv_dx = -sin_t * inv_dh * max_sy_f;
    let dx0 = x0 as f32 + 0.5 - blit.pivot_x;

    for y in y0..=y1 {
        let dy = y as f32 + 0.5 - blit.pivot_y;
        let lx0 = dx0 * cos_t + dy * sin_t;
        let ly0 = -dx0 * sin_t + dy * cos_t;
        let u0_norm = lx0 * inv_dw + 0.5;
        let mut fx = if blit.flipped {
            (1.0 - u0_norm) * max_sx_f
        } else {
            u0_norm * max_sx_f
        };
        let mut fy = (ly0 * inv_dh + 1.0) * max_sy_f;

        for x in x0..=x1 {
            if fx >= 0.0 && fy >= 0.0 && fx < max_sx_f && fy < max_sy_f {
                let ix0 = fx as usize;
                let iy0 = fy as usize;
                let row0 = iy0 * sw;
                let row1 = (iy0 + 1) * sw;
                let i00 = (row0 + ix0) * 4;
                let i10 = i00 + 4;
                let i01 = (row1 + ix0) * 4;
                let i11 = i01 + 4;

                let a00 = src[i00 + 3] as u32;
                let a10 = src[i10 + 3] as u32;
                let a01 = src[i01 + 3] as u32;
                let a11 = src[i11 + 3] as u32;
                if (a00 | a10 | a01 | a11) != 0 {
                    let tx = ((fx - ix0 as f32) * 16.0) as u32;
                    let ty = ((fy - iy0 as f32) * 16.0) as u32;
                    let itx = 16 - tx;
                    let ity = 16 - ty;
                    let wa00 = itx * ity * a00;
                    let wa10 = tx * ity * a10;
                    let wa01 = itx * ty * a01;
                    let wa11 = tx * ty * a11;
                    let a_sum = wa00 + wa10 + wa01 + wa11;
                    if a_sum > 256 {
                        let mut r = (wa00 * src[i00] as u32
                            + wa10 * src[i10] as u32
                            + wa01 * src[i01] as u32
                            + wa11 * src[i11] as u32)
                            / a_sum;
                        let mut g = (wa00 * src[i00 + 1] as u32
                            + wa10 * src[i10 + 1] as u32
                            + wa01 * src[i01 + 1] as u32
                            + wa11 * src[i11 + 1] as u32)
                            / a_sum;
                        let mut b = (wa00 * src[i00 + 2] as u32
                            + wa10 * src[i10 + 2] as u32
                            + wa01 * src[i01 + 2] as u32
                            + wa11 * src[i11 + 2] as u32)
                            / a_sum;

                        if do_desat {
                            let luma = (77 * r + 150 * g + 29 * b) >> 8;
                            r = (r * inv_desat_q8 + luma * desat_q8) >> 8;
                            g = (g * inv_desat_q8 + luma * desat_q8) >> 8;
                            b = (b * inv_desat_q8 + luma * desat_q8) >> 8;
                        }
                        let alpha_q8 = (((a_sum >> 8) * op_q8) >> 8).min(256);
                        let col = (r.min(255) as u8, g.min(255) as u8, b.min(255) as u8);
                        if premul {
                            blend_premul_px_q8(buf, w, h, x, y, col, alpha_q8);
                        } else {
                            blend_px_q8(buf, w, h, x, y, col, alpha_q8);
                        }
                    }
                }
            }
            fx += du_dx;
            fy += dv_dx;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{CustomColors, PaletteKind};

    fn has_bottom_row_opaque(anim: &SpriteAnim) -> bool {
        let row_start = (anim.height - 1) * anim.width * 4;
        let row_end = anim.height * anim.width * 4;
        anim.frames.iter().any(|f| {
            f.rgba[row_start..row_end]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[3] > ALPHA_THRESHOLD)
        })
    }

    #[test]
    fn embedded_gifs_decode_and_tight_crop() {
        let toothless = toothless_anim().expect("toothless gif should decode");
        let breakdance = breakdance_anim().expect("breakdance gif should decode");

        assert!(toothless.frames.len() >= 100);
        assert!(breakdance.frames.len() >= 100);
        assert!(toothless.width <= 128 && toothless.height <= 110);
        assert!(breakdance.width <= 60 && breakdance.height <= 56);
        assert!(has_bottom_row_opaque(toothless));
        assert!(has_bottom_row_opaque(breakdance));
    }

    #[test]
    fn idle_groove_and_combo_drop_transitions() {
        let mut dancer = DancerState::new();
        dancer.set_kind(DancerKind::Combo);

        let silent = MusicTelemetry {
            is_silent: true,
            music_confidence: 0.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..20 {
            dancer.update(0.05, &silent, false);
        }
        assert_eq!(dancer.active_ref, SpriteRef::Builtin(ActiveSprite::Toothless));
        assert_eq!(dancer.frame_idx, 0);
        assert!(dancer.idle_level > 0.8);

        let groove = MusicTelemetry {
            mood: MusicMood::Groove,
            music_confidence: 0.85,
            energy: 0.6,
            bpm: 128.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..20 {
            dancer.update(0.05, &groove, true);
        }
        assert_eq!(dancer.active_ref, SpriteRef::Builtin(ActiveSprite::Toothless));
        assert!(dancer.frame_idx > 0);

        let drop_hit = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.95,
            drop_erupted: true,
            drop_intensity: 0.9,
            kick_hit: true,
            kick_strength: 0.9,
            energy: 0.95,
            bpm: 140.0,
            ..MusicTelemetry::default()
        };
        dancer.update(0.02, &drop_hit, true);
        assert_eq!(
            dancer.active_ref,
            SpriteRef::Builtin(ActiveSprite::Breakdance)
        );
        assert!(dancer.frame_idx >= BREAKDANCE_DROP_ENTRY);
        assert!(dancer.hop_y > 0.0);

        let bd_len = breakdance_anim().unwrap().frames.len();
        let drop_sustain = MusicTelemetry {
            mood: MusicMood::Drop,
            music_confidence: 0.95,
            drop_intensity: 0.85,
            energy: 0.9,
            bpm: 140.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..160 {
            dancer.update(0.04, &drop_sustain, true);
            assert!(dancer.frame_idx >= BREAKDANCE_DROP_ENTRY && dancer.frame_idx < bd_len);
        }

        let calm = MusicTelemetry {
            mood: MusicMood::Calm,
            music_confidence: 0.7,
            energy: 0.15,
            drop_intensity: 0.0,
            bpm: 110.0,
            ..MusicTelemetry::default()
        };
        for _ in 0..50 {
            dancer.update(0.05, &calm, true);
        }
        assert_eq!(dancer.active_ref, SpriteRef::Builtin(ActiveSprite::Toothless));
    }

    #[test]
    fn corner_render_stays_on_selected_side() {
        let pal = PaletteKind::Aurora.colors_with_custom(CustomColors::default());
        let bg = crate::render::pack_px(12, 14, 22);
        let sizes = [(660usize, 250usize), (340usize, 116usize)];

        for (w, h) in sizes {
            for side in [DancerSide::Right, DancerSide::Left] {
                let mut buf = vec![bg; w * h];
                let mut dancer = DancerState::new();
                dancer.set_side(side);
                dancer.set_kind(DancerKind::Toothless);
                dancer.draw(&mut buf, w, h, 1.0, pal);

                let mid = w / 2;
                let mut left_changed = 0usize;
                let mut right_changed = 0usize;
                for y in 0..h {
                    let row = y * w;
                    for x in 0..w {
                        if buf[row + x] != bg {
                            if x < mid {
                                left_changed += 1;
                            } else {
                                right_changed += 1;
                            }
                        }
                    }
                }
                match side {
                    DancerSide::Right => {
                        assert!(right_changed > 50);
                        assert_eq!(left_changed, 0);
                    }
                    DancerSide::Left => {
                        assert!(left_changed > 50);
                        assert_eq!(right_changed, 0);
                    }
                }
            }
        }
    }

    #[test]
    fn grab_drag_toss_and_collision() {
        let mut dancer = DancerState::new();
        dancer.set_side(DancerSide::Right);
        let (cx, cy, _, _, _, _) = dancer.screen_bounds(660, 250, 1.0).unwrap();
        assert!(dancer.hit_test(cx, cy, 660, 250, 1.0));
        assert!(!dancer.hit_test(20.0, 20.0, 660, 250, 1.0));

        // Quick click hops and flips
        let prev_flip = dancer.flipped;
        dancer.begin_grab(cx, cy);
        dancer.end_grab(660, 250, 1.0);
        assert_eq!(dancer.flipped, !prev_flip);
        assert!(dancer.hop_vy > 100.0);

        // Drag to left half and release with upward velocity
        dancer.begin_grab(cx, cy);
        dancer.drag_to(180.0, 130.0, 0.02, 660, 250, 1.0);
        dancer.drag_to(150.0, 90.0, 0.02, 660, 250, 1.0);
        let pos = dancer.end_grab(660, 250, 1.0);
        assert!(pos < 0.35);
        assert!(dancer.hop_vy > 100.0);

        // Character collision launches Dancer with spin & impact flash
        dancer.on_character_collision(1.0, 1.0);
        assert!(dancer.impact_flash > 0.9);
        assert!(dancer.toss_vx_norm > 0.0);
        assert!(dancer.spin_vel.abs() > 1.0);
    }

    #[test]
    fn pll_beat_sync_converges_without_skipping() {
        let mut dancer = DancerState::new();
        dancer.set_kind(DancerKind::Toothless);
        dancer.idle_level = 0.0;
        let len = toothless_anim().unwrap().frames.len();
        let mut bar_count = 0u32;
        let mut bar_phase = 0.0f32;
        let mut prev_idx = 0usize;
        for _ in 0..80 {
            bar_phase += 0.02 * (120.0 / 60.0) / 4.0;
            if bar_phase >= 1.0 {
                bar_phase -= 1.0;
                bar_count += 1;
            }
            let tel = MusicTelemetry {
                mood: MusicMood::Groove,
                music_confidence: 0.9,
                energy: 0.7,
                bpm: 120.0,
                pulse_clarity: 0.95,
                bar_count,
                bar_phase,
                ..MusicTelemetry::default()
            };
            dancer.update(0.02, &tel, true);
            let step = (dancer.frame_idx + len - prev_idx) % len;
            assert!(step <= 6, "unexpected frame jump {prev_idx} -> {}", dancer.frame_idx);
            prev_idx = dancer.frame_idx;
        }
        assert!(dancer.frame_idx > 0);
    }

    fn write_test_gif(path: &Path, frames: Vec<Frame>) {
        use image::codecs::gif::{GifEncoder, Repeat};
        use std::fs::File;
        use std::io::BufWriter;
        let file = File::create(path).unwrap();
        let mut enc = GifEncoder::new(BufWriter::new(file));
        let _ = enc.set_repeat(Repeat::Infinite);
        enc.encode_frames(frames).unwrap();
    }

    fn make_solid_frames(count: usize, color: [u8; 4]) -> Vec<Frame> {
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let mut img = RgbaImage::new(24, 24);
            for px in img.pixels_mut() {
                *px = image::Rgba([
                    color[0].saturating_add((i % 3) as u8 * 4),
                    color[1],
                    color[2],
                    color[3],
                ]);
            }
            out.push(Frame::from_parts(
                img,
                0,
                0,
                image::Delay::from_numer_denom_ms(80, 1),
            ));
        }
        out
    }

    #[test]
    fn custom_gifs_stay_separate_and_never_replace_builtins() {
        let base = env::temp_dir().join(format!("pulsescope_lib_sep_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let lib_dir = base.join("library");
        let src1 = base.join("cat_meme.gif");
        let src2 = base.join("dog_dance.gif");
        fs::create_dir_all(&base).unwrap();
        write_test_gif(&src1, make_solid_frames(6, [40, 200, 180, 255]));
        write_test_gif(&src2, make_solid_frames(8, [220, 80, 160, 255]));

        let mut lib = load_library_from(&lib_dir);
        let h1 = add_gif_hero_to(&lib_dir, &mut lib, &src1).unwrap();
        let h2 = add_gif_hero_to(&lib_dir, &mut lib, &src2).unwrap();
        assert_eq!(lib.entries.len(), 2);
        assert_ne!(h1.id, h2.id);

        // Built-in heroes stay intact when no custom GIF is selected.
        let mut dancer = DancerState::new();
        dancer.set_kind(DancerKind::Toothless);
        dancer.load_active_hero(None, &lib_dir);
        assert_eq!(dancer.active_ref, SpriteRef::Builtin(ActiveSprite::Toothless));

        assert_eq!(dancer.load_active_hero(Some(&h1), &lib_dir), 1);
        assert_eq!(dancer.active_ref, SpriteRef::CustomMain);
        assert_eq!(dancer.custom_main.as_ref().unwrap().frames.len(), 6);

        assert_eq!(dancer.load_active_hero(Some(&h2), &lib_dir), 1);
        assert_eq!(dancer.custom_main.as_ref().unwrap().frames.len(), 8);

        let _ = delete_hero_from(&lib_dir, &mut lib, &h1.id).unwrap();
        assert_eq!(lib.entries.len(), 1);
        assert_eq!(lib.entries[0].id, h2.id);
        let reloaded = load_library_from(&lib_dir);
        assert_eq!(reloaded.entries.len(), 1);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn custom_gif_syncs_to_bpm_and_stops_when_nothing_plays() {
        let base = env::temp_dir().join(format!("pulsescope_bpm_stop_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let lib_dir = base.join("library");
        let src = base.join("dance.gif");
        fs::create_dir_all(&base).unwrap();
        write_test_gif(&src, make_solid_frames(20, [200, 120, 80, 255]));

        let mut lib = DancerLibrary::default();
        let h = add_gif_hero_to(&lib_dir, &mut lib, &src).unwrap();

        let run = |bpm: f32| {
            let mut d = DancerState::new();
            d.load_active_hero(Some(&h), &lib_dir);
            let tel = MusicTelemetry {
                mood: MusicMood::Groove,
                music_confidence: 0.9,
                energy: 0.6,
                bpm,
                pulse_clarity: 0.0,
                ..MusicTelemetry::default()
            };
            let mut steps = 0usize;
            let mut prev = 0usize;
            for _ in 0..20 {
                d.update(0.04, &tel, true);
                if d.frame_idx != prev {
                    steps += (d.frame_idx + 20 - prev) % 20;
                    prev = d.frame_idx;
                }
            }
            steps
        };
        assert!(run(170.0) > run(85.0));

        // Stops cleanly when nothing is playing (even mid-loop).
        let mut d = DancerState::new();
        d.load_active_hero(Some(&h), &lib_dir);
        let quiet = MusicTelemetry {
            is_silent: true,
            ..MusicTelemetry::default()
        };
        let start_x = d.edge_x;
        for _ in 0..20 {
            d.update(0.05, &quiet, true);
            d.step_edge_patrol(0.05, true, None);
        }
        assert!(d.frame_idx > 0);
        assert!((d.edge_x - start_x).abs() > 0.01);

        let paused_frame = d.frame_idx;
        let paused_x = d.edge_x;
        for _ in 0..30 {
            d.update(0.05, &quiet, false);
            d.step_edge_patrol(0.05, false, None);
        }
        assert_eq!(d.frame_idx, paused_frame);
        assert_eq!(d.edge_x, paused_x);
        assert!(d.is_settled());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn old_library_manifest_ignores_removed_fields_and_skips_slotted_entries() {
        let base = env::temp_dir().join(format!("pulsescope_lib_compat_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let lib_dir = base.join("library");
        let h_dir = hero_dir_in(&lib_dir, "hero_1_ok");
        let old_pack_dir = hero_dir_in(&lib_dir, "legacy_pack");
        fs::create_dir_all(&h_dir).unwrap();
        fs::create_dir_all(&old_pack_dir).unwrap();
        write_test_gif(&h_dir.join("main.gif"), make_solid_frames(4, [40, 180, 240, 255]));
        let manifest = r#"{"next_seq":2,"entries":[{"id":"hero_1_ok","name":"OK","mode":"bpm_sync","scheme":"slots4","created_seq":1},{"id":"legacy_pack","name":"Old","mode":"slotted_pack","scheme":"slots4","created_seq":2}]}"#;
        fs::write(lib_dir.join(LIBRARY_FILE), manifest).unwrap();

        let loaded = load_library_from(&lib_dir);
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].id, "hero_1_ok");
        let _ = fs::remove_dir_all(&base);
    }
}
