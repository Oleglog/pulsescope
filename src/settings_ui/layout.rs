pub(super) use crate::theme::{EdgeLayoutPreset, PaletteKind, WindowForm};
use windows_sys::Win32::Foundation::RECT;

pub(super) fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

pub(super) const MIN_W: i32 = 620;
pub(super) const MIN_H: i32 = 590;
pub(super) const BASE_W: i32 = 680;
pub(super) const BASE_H: i32 = 640;
pub(super) const RAIL_W: i32 = 152;

pub(super) fn base_h_for_tab(_tab: usize) -> i32 {
    BASE_H
}

pub(super) const TAB_COUNT: usize = 7;
pub(super) const HEROES_PER_PAGE: usize = 6;
pub(super) const MAX_OFFSET_CHIPS: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HoverTarget {
    None,
    Minimize,
    Maximize,
    Close,
    Tab(usize),
    RailExit,
    RailStatus,
    Toggle(usize),
    Mode(usize),
    ScenePreset(usize),
    Palette(usize),
    Slider,
    JokerPackBtn,
    JokerReloadBtn,
    DancerAddBtn,
    DancerSideBtn,
    DancerPackBtn,
    DancerPagePrev,
    DancerPageNext,
    DancerHeroRow(usize),
    DancerHeroDel(usize),
    OffsetMinus,
    OffsetPlus,
    OffsetReset,
    OffsetChip(usize),
    LyricsClearCacheBtn,
    LyricsRetryBtn,
    Form(usize),
    ResetIslandBtn,
    EdgePreset(usize),
    EdgeIntSlider,
    EdgeHeightSlider,
    EdgeMonBox,
    DeskFps(usize),
    FsFps(usize),
    UiAccessBtn,
    SourcePreset(usize),
    SourcePrev,
    SourceNext,
    SourceBox,
    BridgeExtBtn,
    HkFsLink,
    HotkeyRow(usize),
    HotkeyResetBtn,
    UpdateCheckBtn,
    UpdateInstallBtn,
    UpdateOpenPageBtn,
    ExportBtn,
    ImportBtn,
    OpenDataBtn,
}

impl HoverTarget {
    pub(super) fn is_interactive(self) -> bool {
        self != Self::None
    }
}

#[derive(Clone, Copy)]
pub(super) struct VisibleFlags {
    pub(super) joker_on: bool,
    pub(super) dancer_on: bool,
    pub(super) dancer_rows_vis: usize,
    pub(super) dancer_custom_start: usize,
    pub(super) dancer_has_pages: bool,
    pub(super) lyrics_on: bool,
    pub(super) lyrics_empty: bool,
    pub(super) offset_chips_vis: usize,
    pub(super) form: WindowForm,
    pub(super) update_ready: bool,
    pub(super) uiaccess_active: bool,
}

pub(super) fn hit_hover(
    lay: &TabLayout,
    active_tab: usize,
    vis: VisibleFlags,
    win_w: i32,
    win_h: i32,
    x: i32,
    y: i32,
) -> HoverTarget {
    if x < 0 || x >= win_w || y < 0 || y >= win_h {
        return HoverTarget::None;
    }
    if lay.min_btn.contains(x, y) {
        return HoverTarget::Minimize;
    }
    if lay.max_btn.contains(x, y) {
        return HoverTarget::Maximize;
    }
    if lay.close_btn.contains(x, y) {
        return HoverTarget::Close;
    }
    for (i, t) in lay.tabs.iter().enumerate() {
        if t.contains(x, y) {
            return HoverTarget::Tab(i);
        }
    }
    if lay.rail_exit_btn.contains(x, y) {
        return HoverTarget::RailExit;
    }
    if lay.rail_status_btn.contains(x, y) {
        return HoverTarget::RailStatus;
    }
    match active_tab {
        0 => {
            for (i, r) in lay.modes.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Mode(i);
                }
            }
            if lay.tog_adaptive.contains(x, y) {
                return HoverTarget::Toggle(14);
            }
            for (i, r) in lay.scene_presets.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::ScenePreset(i);
                }
            }
            if lay.tog_atmosphere.contains(x, y) {
                return HoverTarget::Toggle(13);
            }
            if lay.slider_rect.contains(x, y) {
                return HoverTarget::Slider;
            }
        }
        1 => {
            for (i, r) in lay.pals.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Palette(i);
                }
            }
        }
        2 => {
            if lay.tog_joker.contains(x, y) {
                return HoverTarget::Toggle(6);
            }
            if vis.joker_on {
                if lay.joker_pack_btn.contains(x, y) {
                    return HoverTarget::JokerPackBtn;
                }
                if lay.joker_reload_btn.contains(x, y) {
                    return HoverTarget::JokerReloadBtn;
                }
            }
            if lay.tog_dancer.contains(x, y) {
                return HoverTarget::Toggle(9);
            }
            if vis.dancer_on {
                if lay.dancer_add_btn.contains(x, y) {
                    return HoverTarget::DancerAddBtn;
                }
                if lay.dancer_side_btn.contains(x, y) {
                    return HoverTarget::DancerSideBtn;
                }
                if lay.dancer_pack_btn.contains(x, y) {
                    return HoverTarget::DancerPackBtn;
                }
                if vis.dancer_has_pages {
                    if lay.dancer_page_prev.contains(x, y) {
                        return HoverTarget::DancerPagePrev;
                    }
                    if lay.dancer_page_next.contains(x, y) {
                        return HoverTarget::DancerPageNext;
                    }
                }
                for (vis_i, &rc) in lay
                    .dancer_list_rows
                    .iter()
                    .take(vis.dancer_rows_vis)
                    .enumerate()
                {
                    if rc.contains(x, y) {
                        let is_custom = vis_i >= vis.dancer_custom_start;
                        if is_custom {
                            let (_, _, del_rc) = hero_row_parts(rc, lay.dpi, true);
                            if let Some(drc) = del_rc {
                                if drc.contains(x, y) {
                                    return HoverTarget::DancerHeroDel(vis_i);
                                }
                            }
                        }
                        return HoverTarget::DancerHeroRow(vis_i);
                    }
                }
            }
        }
        3 => {
            if lay.tog_lyrics.contains(x, y) {
                return HoverTarget::Toggle(4);
            }
            if vis.lyrics_on {
                if lay.tog_living_lyrics.contains(x, y) {
                    return HoverTarget::Toggle(15);
                }
                if lay.offset_minus.contains(x, y) {
                    return HoverTarget::OffsetMinus;
                }
                if lay.offset_plus.contains(x, y) {
                    return HoverTarget::OffsetPlus;
                }
                if lay.offset_box.contains(x, y) {
                    return HoverTarget::OffsetReset;
                }
                for (i, r) in lay.offset_chips.iter().take(vis.offset_chips_vis).enumerate() {
                    if r.contains(x, y) {
                        return HoverTarget::OffsetChip(i);
                    }
                }
                if lay.lyrics_clear_cache_btn.contains(x, y) {
                    return HoverTarget::LyricsClearCacheBtn;
                }
            }
            if lay.tog_edge_subtitles.contains(x, y) {
                return HoverTarget::Toggle(22);
            }
            if vis.lyrics_on && vis.lyrics_empty && lay.lyrics_retry_btn.contains(x, y) {
                return HoverTarget::LyricsRetryBtn;
            }
        }
        4 => {
            for (i, r) in lay.source_presets.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::SourcePreset(i);
                }
            }
            if lay.source_prev.contains(x, y) {
                return HoverTarget::SourcePrev;
            }
            if lay.source_next.contains(x, y) {
                return HoverTarget::SourceNext;
            }
            if lay.source_box.contains(x, y) {
                return HoverTarget::SourceBox;
            }
            if lay.tog_media.contains(x, y) {
                return HoverTarget::Toggle(0);
            }
            if lay.tog_media_ctrl.contains(x, y) {
                return HoverTarget::Toggle(12);
            }
            if lay.tog_bridge.contains(x, y) {
                return HoverTarget::Toggle(23);
            }
            if lay.bridge_ext_btn.contains(x, y) {
                return HoverTarget::BridgeExtBtn;
            }
            if lay.tog_mini.contains(x, y) {
                return HoverTarget::Toggle(1);
            }
            if lay.tog_topmost.contains(x, y) {
                return HoverTarget::Toggle(2);
            }
            if lay.tog_autohide.contains(x, y) {
                return HoverTarget::Toggle(11);
            }
            if lay.tog_min_restore.contains(x, y) {
                return HoverTarget::Toggle(24);
            }
            if !vis.uiaccess_active && lay.uiaccess_btn.contains(x, y) {
                return HoverTarget::UiAccessBtn;
            }
            for (i, r) in lay.desk_fps_btns.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::DeskFps(i);
                }
            }
            for (i, r) in lay.fs_fps_btns.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::FsFps(i);
                }
            }
            for (i, r) in lay.forms.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Form(i);
                }
            }
            if vis.form == WindowForm::Card && lay.tog_dock.contains(x, y) {
                return HoverTarget::Toggle(18);
            }
            if vis.form == WindowForm::DynamicIsland && lay.reset_island_btn.contains(x, y) {
                return HoverTarget::ResetIslandBtn;
            }
            if vis.form == WindowForm::EdgeAura {
                for (i, r) in lay.edge_presets.iter().enumerate() {
                    if r.contains(x, y) {
                        return HoverTarget::EdgePreset(i);
                    }
                }
                if lay.edge_int_slider.contains(x, y) {
                    return HoverTarget::EdgeIntSlider;
                }
                if lay.edge_h_slider.contains(x, y) {
                    return HoverTarget::EdgeHeightSlider;
                }
                if lay.edge_mon_box.contains(x, y) {
                    return HoverTarget::EdgeMonBox;
                }
            }
        }
        5 => {
            if lay.tog_hk_global.contains(x, y) {
                return HoverTarget::Toggle(19);
            }
            if lay.tog_hk_safe.contains(x, y) {
                return HoverTarget::Toggle(21);
            }
            if lay.tog_hk_fs.contains(x, y) {
                return HoverTarget::HkFsLink;
            }
            for (i, r) in lay.hk_rows.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::HotkeyRow(i);
                }
            }
            if lay.hk_reset_btn.contains(x, y) {
                return HoverTarget::HotkeyResetBtn;
            }
        }
        _ => {
            if lay.update_check_btn.contains(x, y) {
                return HoverTarget::UpdateCheckBtn;
            }
            if vis.update_ready && lay.update_install_btn.contains(x, y) {
                return HoverTarget::UpdateInstallBtn;
            }
            if lay.update_open_btn.contains(x, y) {
                return HoverTarget::UpdateOpenPageBtn;
            }
            if lay.export_btn.contains(x, y) {
                return HoverTarget::ExportBtn;
            }
            if lay.import_btn.contains(x, y) {
                return HoverTarget::ImportBtn;
            }
            if lay.open_data_btn.contains(x, y) {
                return HoverTarget::OpenDataBtn;
            }
        }
    }
    HoverTarget::None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DockSide {
    None,
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DragTarget {
    None,
    Header { grab_dx: i32, grab_dy: i32 },
    Opacity,
    EdgeIntensity,
    EdgeHeight,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BoxRc {
    pub(super) l: i32,
    pub(super) t: i32,
    pub(super) r: i32,
    pub(super) b: i32,
}

impl BoxRc {
    pub(super) fn contains(self, x: i32, y: i32) -> bool {
        x >= self.l && x <= self.r && y >= self.t && y <= self.b
    }
    pub(super) fn w(self) -> i32 {
        (self.r - self.l).max(1)
    }
    pub(super) fn h(self) -> i32 {
        (self.b - self.t).max(1)
    }
    pub(super) fn to_rect(self) -> RECT {
        RECT {
            left: self.l,
            top: self.t,
            right: self.r,
            bottom: self.b,
        }
    }
    #[cfg(test)]
    pub(super) fn overlaps(self, other: Self) -> bool {
        self.l < other.r && self.r > other.l && self.t < other.b && self.b > other.t
    }
}

pub(super) struct TabLayout {
    pub(super) header_h: i32,
    pub(super) min_btn: BoxRc,
    pub(super) max_btn: BoxRc,
    pub(super) close_btn: BoxRc,
    pub(super) tab_bar: BoxRc,
    pub(super) tabs: [BoxRc; TAB_COUNT],
    pub(super) rail_exit_btn: BoxRc,
    pub(super) rail_status_btn: BoxRc,
    pub(super) live_card: BoxRc,
    // Tab 0: Scene
    pub(super) mode_card: BoxRc,
    pub(super) modes: [BoxRc; 5],
    pub(super) mode_desc_rc: BoxRc,
    pub(super) tog_adaptive: BoxRc,
    pub(super) adaptive_sub_rc: BoxRc,
    pub(super) scene_preset_lbl_rc: BoxRc,
    pub(super) scene_presets: [BoxRc; 3],
    pub(super) extras_card: BoxRc,
    pub(super) opacity_card: BoxRc,
    pub(super) atmosphere_hdr_rc: BoxRc,
    pub(super) tog_atmosphere: BoxRc,
    pub(super) atmosphere_sub_rc: BoxRc,
    pub(super) opacity_hdr_rc: BoxRc,
    pub(super) opacity_lbl_rc: BoxRc,
    pub(super) slider_rect: BoxRc,
    // Tab 1: Colors (6-palette gallery)
    pub(super) pal_card: BoxRc,
    pub(super) pals: [BoxRc; 6],
    pub(super) pal_hint_rc: BoxRc,
    // Tab 2: Characters
    pub(super) joker_card: BoxRc,
    pub(super) tog_joker: BoxRc,
    pub(super) joker_desc_rc: BoxRc,
    pub(super) joker_pack_btn: BoxRc,
    pub(super) joker_reload_btn: BoxRc,
    pub(super) dancer_card: BoxRc,
    pub(super) tog_dancer: BoxRc,
    pub(super) dancer_add_btn: BoxRc,
    pub(super) dancer_side_btn: BoxRc,
    pub(super) dancer_pack_btn: BoxRc,
    pub(super) dancer_lib_lbl_rc: BoxRc,
    pub(super) dancer_page_prev: BoxRc,
    pub(super) dancer_page_lbl_rc: BoxRc,
    pub(super) dancer_page_next: BoxRc,
    pub(super) dancer_list_rows: [BoxRc; HEROES_PER_PAGE],
    pub(super) dancer_status_rc: BoxRc,
    pub(super) heroes_tip_card: BoxRc,
    pub(super) dpi: i32,
    // Tab 3: Lyrics (LRCLIB only — no speech/STT)
    pub(super) lyrics_card: BoxRc,
    pub(super) tog_lyrics: BoxRc,
    pub(super) lyrics_desc_rc: BoxRc,
    pub(super) tog_living_lyrics: BoxRc,
    pub(super) offset_box: BoxRc,
    pub(super) offset_minus: BoxRc,
    pub(super) offset_plus: BoxRc,
    pub(super) offset_chips: [BoxRc; MAX_OFFSET_CHIPS],
    pub(super) lyrics_status_rc: BoxRc,
    pub(super) lyrics_clear_cache_btn: BoxRc,
    pub(super) edge_sub_card: BoxRc,
    pub(super) tog_edge_subtitles: BoxRc,
    pub(super) edge_sub_desc_rc: BoxRc,
    pub(super) lyrics_preview_card: BoxRc,
    pub(super) lyrics_badge_rc: BoxRc,
    pub(super) lyrics_retry_btn: BoxRc,
    // Tab 4: Window & Forms (2-column Bento top + full-width spatial/EdgeAura bottom)
    pub(super) source_card: BoxRc,
    pub(super) source_presets: [BoxRc; 3],
    pub(super) source_box: BoxRc,
    pub(super) source_prev: BoxRc,
    pub(super) source_next: BoxRc,
    pub(super) tog_media: BoxRc,
    pub(super) tog_media_ctrl: BoxRc,
    pub(super) tog_bridge: BoxRc,
    pub(super) bridge_status_rc: BoxRc,
    pub(super) bridge_ext_btn: BoxRc,
    pub(super) win_card: BoxRc,
    pub(super) tog_mini: BoxRc,
    pub(super) tog_topmost: BoxRc,
    pub(super) tog_autohide: BoxRc,
    pub(super) tog_min_restore: BoxRc,
    pub(super) uiaccess_btn: BoxRc,
    pub(super) desk_fps_lbl: BoxRc,
    pub(super) desk_fps_btns: [BoxRc; 4],
    pub(super) fs_fps_lbl: BoxRc,
    pub(super) fs_fps_btns: [BoxRc; 4],
    pub(super) spatial_card: BoxRc,
    pub(super) forms: [BoxRc; 3],
    pub(super) form_desc_rc: BoxRc,
    pub(super) tog_dock: BoxRc,
    pub(super) reset_island_btn: BoxRc,
    pub(super) edge_lbl_rc: BoxRc,
    pub(super) edge_presets: [BoxRc; 3],
    pub(super) edge_preview_rc: BoxRc,
    pub(super) edge_int_lbl_rc: BoxRc,
    pub(super) edge_int_slider: BoxRc,
    pub(super) edge_h_lbl_rc: BoxRc,
    pub(super) edge_h_slider: BoxRc,
    pub(super) edge_mon_box: BoxRc,
    // Tab 5: Hotkeys
    pub(super) hk_top_card: BoxRc,
    pub(super) tog_hk_global: BoxRc,
    pub(super) tog_hk_fs: BoxRc,
    pub(super) tog_hk_safe: BoxRc,
    pub(super) hk_list_card: BoxRc,
    pub(super) hk_hdr0_rc: BoxRc,
    pub(super) hk_hdr1_rc: BoxRc,
    pub(super) hk_rows: [BoxRc; 10],
    pub(super) hk_reset_btn: BoxRc,
    pub(super) hk_hint_rc: BoxRc,
    // Tab 6: Updates & Backup
    pub(super) update_card: BoxRc,
    pub(super) update_ver_rc: BoxRc,
    pub(super) update_info_box: BoxRc,
    pub(super) update_status_rc: BoxRc,
    pub(super) update_notes_rc: BoxRc,
    pub(super) update_prog_rc: BoxRc,
    pub(super) update_check_btn: BoxRc,
    pub(super) update_install_btn: BoxRc,
    pub(super) update_open_btn: BoxRc,
    pub(super) update_hint_rc: BoxRc,
    pub(super) backup_card: BoxRc,
    pub(super) export_btn: BoxRc,
    pub(super) import_btn: BoxRc,
    pub(super) open_data_btn: BoxRc,
    pub(super) backup_status_rc: BoxRc,
}

impl TabLayout {
    #[cfg(test)]
    pub(super) fn compute(w: i32, h: i32, dpi: i32) -> Self {
        Self::compute_with_flags(w, h, dpi, true, true, true)
    }

    pub(super) fn compute_with_flags(
        w: i32,
        h: i32,
        dpi: i32,
        joker_on: bool,
        dancer_on: bool,
        lyrics_on: bool,
    ) -> Self {
        let s = |v: i32| (v * dpi + 48) / 96;
        let rail_w = s(RAIL_W);
        let pad_r = s(16);
        let pad = rail_w + s(16);
        let inner = (w - pad - pad_r).max(s(360));
        let gap = s(8);
        let header_h = s(46);
        let cbw = s(30);
        let cbh = s(28);
        let ctop = s(9);
        let bgap = s(5);
        let close_btn = BoxRc {
            l: w - pad_r - cbw,
            t: ctop,
            r: w - pad_r,
            b: ctop + cbh,
        };
        let max_btn = BoxRc {
            l: close_btn.l - bgap - cbw,
            t: ctop,
            r: close_btn.l - bgap,
            b: ctop + cbh,
        };
        let min_btn = BoxRc {
            l: max_btn.l - bgap - cbw,
            t: ctop,
            r: max_btn.l - bgap,
            b: ctop + cbh,
        };

        // Left vertical rail navigation + bottom Exit + clickable status chip
        let tab_bar = BoxRc { l: 0, t: header_h, r: rail_w, b: h };
        let ty0 = header_h + s(14);
        let th = s(34);
        let tgap = s(4);
        let tabs = std::array::from_fn(|i| {
            let tt = ty0 + i as i32 * (th + tgap);
            BoxRc { l: s(10), t: tt, r: rail_w - s(10), b: tt + th }
        });
        let rail_status_btn = BoxRc { l: s(12), t: h - s(36), r: rail_w - s(12), b: h - s(12) };
        let rail_exit_btn = BoxRc { l: s(12), t: h - s(78), r: rail_w - s(12), b: h - s(50) };

        let top = header_h + s(14);
        let bottom_pad = s(16);
        let m_inner = inner - s(24);
        let mx = pad + s(12);
        let mr = mx + m_inner;
        let m5w = (m_inner - gap * 4) / 5;
        let m3w = (m_inner - gap * 2) / 3;
        let hw = (m_inner - gap) / 2;

        // Shared live track strip (Tabs 0 & 1)
        let live_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(54) };

        // Tab 0: Scene — filled cleanly with Scene Reactivity presets (no empty bottom void)
        let scene_avail = (h - live_card.b - s(12) - bottom_pad).max(s(330));
        let mode_extra = ((scene_avail - s(360)) / 2).clamp(0, s(48));
        let mode_card = BoxRc {
            l: pad,
            t: live_card.b + s(12),
            r: pad + inner,
            b: live_card.b + s(12) + s(248) + mode_extra,
        };
        let my1 = mode_card.t + s(32);
        let mode_btn_h = s(50) + (mode_extra / 2).min(s(26));
        let modes = std::array::from_fn(|i| {
            let l = mx + i as i32 * (m5w + gap);
            let r = if i == 4 { mr } else { l + m5w };
            BoxRc { l, t: my1, r, b: my1 + mode_btn_h }
        });
        let mode_desc_rc = BoxRc { l: mx, t: modes[0].b + s(7), r: mr, b: modes[0].b + s(24) };
        let tog_adaptive = BoxRc { l: mx, t: mode_desc_rc.b + s(10), r: mr, b: mode_desc_rc.b + s(34) };
        let adaptive_sub_rc = BoxRc { l: mx, t: tog_adaptive.b + s(2), r: mr, b: tog_adaptive.b + s(18) };
        let scene_preset_lbl_rc = BoxRc {
            l: mx,
            t: adaptive_sub_rc.b + s(12),
            r: mr,
            b: adaptive_sub_rc.b + s(28),
        };
        let sp_y = scene_preset_lbl_rc.b + s(4);
        let scene_presets = std::array::from_fn(|i| {
            let l = mx + i as i32 * (m3w + gap);
            let r = if i == 2 { mr } else { l + m3w };
            BoxRc { l, t: sp_y, r, b: sp_y + s(28) }
        });

        let bento_t = mode_card.b + s(12);
        let bento_h = (h - bento_t - bottom_pad).clamp(s(100), s(160));
        let extras_card = BoxRc { l: pad, t: bento_t, r: pad + (inner - gap) / 2, b: bento_t + bento_h };
        let opacity_card = BoxRc { l: extras_card.r + gap, t: bento_t, r: pad + inner, b: bento_t + bento_h };

        let atmosphere_hdr_rc = BoxRc {
            l: extras_card.l + s(12),
            t: extras_card.t + s(10),
            r: extras_card.r - s(12),
            b: extras_card.t + s(28),
        };
        let tog_atmosphere = BoxRc {
            l: extras_card.l + s(12),
            t: atmosphere_hdr_rc.b + s(6),
            r: extras_card.r - s(12),
            b: atmosphere_hdr_rc.b + s(32),
        };
        let atmosphere_sub_rc = BoxRc {
            l: extras_card.l + s(12),
            t: tog_atmosphere.b + s(6),
            r: extras_card.r - s(12),
            b: extras_card.b - s(10),
        };

        let opacity_hdr_rc = BoxRc {
            l: opacity_card.l + s(12),
            t: opacity_card.t + s(10),
            r: opacity_card.r - s(64),
            b: opacity_card.t + s(30),
        };
        let opacity_lbl_rc = BoxRc {
            l: opacity_card.r - s(62),
            t: opacity_card.t + s(8),
            r: opacity_card.r - s(12),
            b: opacity_card.t + s(32),
        };
        let sl_cy = opacity_card.t + s(38) + ((opacity_card.b - (opacity_card.t + s(38))) / 2);
        let slider_rect = BoxRc {
            l: opacity_card.l + s(12),
            t: (sl_cy - s(13)).max(opacity_lbl_rc.b + s(6)),
            r: opacity_card.r - s(12),
            b: (sl_cy + s(13)).min(opacity_card.b - s(10)),
        };

        // Tab 1: Colors (6-palette gallery scales vertically & horizontally)
        let pal_top = live_card.b + s(12);
        let pal_card_max_h = (h - pal_top - s(36) - bottom_pad).max(s(320));
        let pgap = s(10);
        let ph = ((pal_card_max_h - s(48) - pgap * 2) / 3).clamp(s(82), s(168));
        let pal_card = BoxRc { l: pad, t: pal_top, r: pad + inner, b: pal_top + s(48) + ph * 3 + pgap * 2 };
        let py0 = pal_card.t + s(36);
        let pals = std::array::from_fn(|i| {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let l = mx + col * (hw + gap);
            let r = if col == 1 { mr } else { l + hw };
            let t = py0 + row * (ph + pgap);
            BoxRc { l, t, r, b: t + ph }
        });
        let pal_hint_rc = BoxRc { l: pad, t: pal_card.b + s(8), r: pad + inner, b: pal_card.b + s(28) };

        // Tab 2: Characters (collapse cards cleanly when toggles are off)
        let joker_h = if joker_on { s(122) } else { s(74) };
        let joker_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + joker_h };
        let tog_joker = BoxRc { l: mx, t: joker_card.t + s(24), r: mr, b: joker_card.t + s(48) };
        let joker_desc_rc = BoxRc { l: mx, t: tog_joker.b + s(4), r: mr, b: tog_joker.b + s(22) };
        let joker_pack_btn = BoxRc { l: mx, t: joker_desc_rc.b + s(8), r: mx + hw, b: joker_desc_rc.b + s(38) };
        let joker_reload_btn = BoxRc { l: mx + hw + gap, t: joker_desc_rc.b + s(8), r: mr, b: joker_desc_rc.b + s(38) };

        let tip_h = s(66);
        let dancer_t = joker_card.b + s(12);
        let dancer_avail = (h - dancer_t - s(10) - tip_h - bottom_pad).max(s(310));
        let fixed_dancer_chrome = s(140);
        let rg = s(4);
        let rh = ((dancer_avail - fixed_dancer_chrome - rg * (HEROES_PER_PAGE as i32 - 1)) / HEROES_PER_PAGE as i32)
            .clamp(s(25), s(44));
        let dancer_h = if dancer_on {
            fixed_dancer_chrome + rh * HEROES_PER_PAGE as i32 + rg * (HEROES_PER_PAGE as i32 - 1)
        } else {
            s(78)
        };
        let dancer_card = BoxRc { l: pad, t: dancer_t, r: pad + inner, b: dancer_t + dancer_h };
        let tog_dancer = BoxRc { l: mx, t: dancer_card.t + s(24), r: mr, b: dancer_card.t + s(48) };
        let ay = tog_dancer.b + s(6);
        let d_fold_w = s(76);
        let d_side_w = s(96);
        let d_add_w = m_inner - gap * 2 - d_side_w - d_fold_w;
        let dancer_add_btn = BoxRc { l: mx, t: ay, r: mx + d_add_w, b: ay + s(28) };
        let dancer_side_btn = BoxRc { l: dancer_add_btn.r + gap, t: ay, r: dancer_add_btn.r + gap + d_side_w, b: ay + s(28) };
        let dancer_pack_btn = BoxRc { l: dancer_side_btn.r + gap, t: ay, r: mr, b: ay + s(28) };

        let lib_y = dancer_add_btn.b + s(8);
        let dancer_lib_lbl_rc = BoxRc { l: mx, t: lib_y, r: mr - s(82), b: lib_y + s(18) };
        let dancer_page_prev = BoxRc { l: mr - s(76), t: lib_y - s(1), r: mr - s(52), b: lib_y + s(19) };
        let dancer_page_lbl_rc = BoxRc { l: mr - s(50), t: lib_y, r: mr - s(26), b: lib_y + s(18) };
        let dancer_page_next = BoxRc { l: mr - s(24), t: lib_y - s(1), r: mr, b: lib_y + s(19) };

        let ly0 = dancer_lib_lbl_rc.b + s(6);
        let dancer_list_rows = std::array::from_fn(|i| {
            let t = ly0 + i as i32 * (rh + rg);
            BoxRc { l: mx, t, r: mr, b: t + rh }
        });
        let dancer_status_rc = BoxRc { l: mx, t: dancer_list_rows[5].b + s(4), r: mr, b: dancer_card.b - s(4) };
        let heroes_tip_card = BoxRc { l: pad, t: dancer_card.b + s(10), r: pad + inner, b: dancer_card.b + s(10) + tip_h };

        // Tab 3: Lyrics (LRCLIB synced lyrics + per-app offset chips + EdgeAura toggle + preview card)
        let lyrics_h = if lyrics_on { s(214) } else { s(80) };
        let lyrics_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + lyrics_h };
        let tog_lyrics = BoxRc { l: mx, t: lyrics_card.t + s(26), r: mr, b: lyrics_card.t + s(50) };
        let lyrics_desc_rc = BoxRc { l: mx, t: tog_lyrics.b + s(2), r: mr, b: tog_lyrics.b + s(18) };
        let tog_living_lyrics = BoxRc { l: mx, t: lyrics_desc_rc.b + s(6), r: mr, b: lyrics_desc_rc.b + s(30) };
        let offset_box = BoxRc { l: mx, t: tog_living_lyrics.b + s(8), r: mr, b: tog_living_lyrics.b + s(38) };
        let oaw = s(36);
        let offset_minus = BoxRc { l: offset_box.l, t: offset_box.t, r: offset_box.l + oaw, b: offset_box.b };
        let offset_plus = BoxRc { l: offset_box.r - oaw, t: offset_box.t, r: offset_box.r, b: offset_box.b };
        let ochy = offset_box.b + s(8);
        let ocw = (m_inner - gap * 2) / 3;
        let offset_chips = std::array::from_fn(|i| {
            let l = mx + i as i32 * (ocw + gap);
            let r = if i == 2 { mr } else { l + ocw };
            BoxRc { l, t: ochy, r, b: ochy + s(24) }
        });
        let lst_y = offset_chips[0].b + s(8);
        let clr_w = s(126);
        let lyrics_status_rc = BoxRc { l: mx, t: lst_y, r: mr - clr_w - gap, b: lst_y + s(24) };
        let lyrics_clear_cache_btn = BoxRc { l: mr - clr_w, t: lst_y, r: mr, b: lst_y + s(24) };

        let edge_sub_card = BoxRc { l: pad, t: lyrics_card.b + s(12), r: pad + inner, b: lyrics_card.b + s(74) };
        let tog_edge_subtitles = BoxRc { l: mx, t: edge_sub_card.t + s(10), r: mr, b: edge_sub_card.t + s(34) };
        let edge_sub_desc_rc = BoxRc { l: mx, t: tog_edge_subtitles.b + s(2), r: mr, b: edge_sub_card.b - s(8) };
        let lp_t = edge_sub_card.b + s(12);
        let lp_h = (h - lp_t - bottom_pad).clamp(s(108), s(260));
        let lyrics_preview_card = BoxRc { l: pad, t: lp_t, r: pad + inner, b: lp_t + lp_h };
        let lyrics_badge_rc = BoxRc {
            l: lyrics_preview_card.r - s(168),
            t: lyrics_preview_card.t + s(7),
            r: lyrics_preview_card.r - s(12),
            b: lyrics_preview_card.t + s(27),
        };
        let retry_w = s(148);
        let retry_h = s(28);
        let retry_cx = (lyrics_preview_card.l + lyrics_preview_card.r) / 2;
        let retry_y = (lyrics_preview_card.t + lyrics_preview_card.h() / 2 + s(22))
            .min(lyrics_preview_card.b - s(26) - retry_h);
        let lyrics_retry_btn = BoxRc {
            l: retry_cx - retry_w / 2,
            t: retry_y,
            r: retry_cx + retry_w / 2,
            b: retry_y + retry_h,
        };

        // Tab 4: Window & Forms — 2-column Bento top + full-width spatial/EdgeAura bottom
        let col_gap = s(12);
        let col_w = (inner - col_gap) / 2;
        let c0_l = pad;
        let c0_r = pad + col_w;
        let c1_l = c0_r + col_gap;
        let c1_r = pad + inner;
        let cp = s(10);
        let c0_in = c0_r - c0_l - cp * 2;

        let source_card = BoxRc { l: c0_l, t: top, r: c0_r, b: top + s(226) };
        let s0x = c0_l + cp;
        let s0r = c0_r - cp;
        let sg = s(6);
        let s3w = (c0_in - sg * 2) / 3;
        let spy_src = source_card.t + s(28);
        let source_presets = std::array::from_fn(|i| {
            let l = s0x + i as i32 * (s3w + sg);
            let r = if i == 2 { s0r } else { l + s3w };
            BoxRc { l, t: spy_src, r, b: spy_src + s(26) }
        });
        let source_box = BoxRc { l: s0x, t: source_presets[0].b + s(7), r: s0r, b: source_presets[0].b + s(35) };
        let aw = s(26);
        let source_prev = BoxRc { l: source_box.l, t: source_box.t, r: source_box.l + aw, b: source_box.b };
        let source_next = BoxRc { l: source_box.r - aw, t: source_box.t, r: source_box.r, b: source_box.b };
        let tog_media = BoxRc { l: s0x, t: source_box.b + s(6), r: s0r, b: source_box.b + s(28) };
        let tog_media_ctrl = BoxRc { l: s0x, t: tog_media.b + s(3), r: s0r, b: tog_media.b + s(25) };
        let tog_bridge = BoxRc { l: s0x, t: tog_media_ctrl.b + s(3), r: s0r, b: tog_media_ctrl.b + s(25) };
        let ext_w = s(86);
        let br_y = tog_bridge.b + s(6);
        let bridge_status_rc = BoxRc { l: s0x, t: br_y, r: s0r - ext_w - s(6), b: source_card.b - s(8) };
        let bridge_ext_btn = BoxRc {
            l: s0r - ext_w,
            t: br_y + ((bridge_status_rc.h() - s(24)) / 2).max(0),
            r: s0r,
            b: (br_y + ((bridge_status_rc.h() - s(24)) / 2).max(0) + s(24)).min(source_card.b - s(6)),
        };

        let win_card = BoxRc { l: c1_l, t: top, r: c1_r, b: source_card.b };
        let s1x = c1_l + cp;
        let s1r = c1_r - cp;
        let s1_in = s1r - s1x;
        let wy = win_card.t + s(26);
        let tog_mini = BoxRc { l: s1x, t: wy, r: s1r, b: wy + s(22) };
        let tog_topmost = BoxRc { l: s1x, t: tog_mini.b + s(2), r: s1r, b: tog_mini.b + s(24) };
        let tog_autohide = BoxRc { l: s1x, t: tog_topmost.b + s(2), r: s1r, b: tog_topmost.b + s(24) };
        let tog_min_restore = BoxRc { l: s1x, t: tog_autohide.b + s(2), r: s1r, b: tog_autohide.b + s(24) };
        let uiaccess_btn = BoxRc { l: s1x, t: tog_min_restore.b + s(5), r: s1r, b: tog_min_restore.b + s(30) };
        let fgap = s(3);
        let lbl_min_w = s(52);
        let f_avail = (s1_in - lbl_min_w - s(4) - fgap * 3).max(s(120));
        let num_w = ((f_avail as f32 * 0.215).round() as i32).clamp(s(26), s(44));
        let max_w = (f_avail - num_w * 3).max(s(46));
        let f_tot = num_w * 3 + max_w + fgap * 3;
        let fx0 = s1r - f_tot;
        let dfy = uiaccess_btn.b + s(6);
        let desk_fps_lbl = BoxRc { l: s1x, t: dfy, r: fx0 - s(4), b: dfy + s(22) };
        let fwidths = [num_w, num_w, num_w, max_w];
        let desk_fps_btns = {
            let mut cur_x = fx0;
            std::array::from_fn(|i| {
                let bl = cur_x;
                let br = bl + fwidths[i];
                cur_x = br + fgap;
                BoxRc { l: bl, t: dfy, r: br, b: dfy + s(22) }
            })
        };
        let ffy = dfy + s(26);
        let fs_fps_lbl = BoxRc { l: s1x, t: ffy, r: fx0 - s(4), b: ffy + s(22) };
        let fs_fps_btns = {
            let mut cur_x = fx0;
            std::array::from_fn(|i| {
                let bl = cur_x;
                let br = bl + fwidths[i];
                cur_x = br + fgap;
                BoxRc { l: bl, t: ffy, r: br, b: ffy + s(22) }
            })
        };

        let sp_t = source_card.b + s(12);
        let sp_h = (h - sp_t - bottom_pad).clamp(s(264), s(440));
        let spatial_card = BoxRc { l: pad, t: sp_t, r: pad + inner, b: sp_t + sp_h };
        let fy = spatial_card.t + s(28);
        let forms = std::array::from_fn(|i| {
            let l = mx + i as i32 * (m3w + gap);
            let r = if i == 2 { mr } else { l + m3w };
            BoxRc { l, t: fy, r, b: fy + s(32) }
        });
        let form_desc_rc = BoxRc { l: mx, t: forms[0].b + s(6), r: mr, b: forms[0].b + s(22) };
        let tog_dock = BoxRc { l: mx, t: form_desc_rc.b + s(10), r: mr, b: form_desc_rc.b + s(44) };
        let reset_island_btn = tog_dock;

        let edge_lbl_rc = BoxRc { l: mx, t: form_desc_rc.b + s(4), r: mr, b: form_desc_rc.b + s(20) };
        let epy = edge_lbl_rc.b + s(4);
        let edge_presets = std::array::from_fn(|i| {
            let l = mx + i as i32 * (m3w + gap);
            let r = if i == 2 { mr } else { l + m3w };
            BoxRc { l, t: epy, r, b: epy + s(28) }
        });
        let preview_t = edge_presets[0].b + s(8);
        let controls_after_preview = s(94); // slider label+track + monitor row + margins
        let preview_h = (spatial_card.b - preview_t - controls_after_preview).clamp(s(40), s(190));
        let edge_preview_rc = BoxRc { l: mx, t: preview_t, r: mr, b: preview_t + preview_h };
        let sl_lbl_y = edge_preview_rc.b + s(8);
        let edge_int_lbl_rc = BoxRc { l: mx, t: sl_lbl_y, r: mx + hw, b: sl_lbl_y + s(16) };
        let edge_int_slider = BoxRc { l: mx, t: edge_int_lbl_rc.b + s(2), r: mx + hw, b: edge_int_lbl_rc.b + s(26) };
        let edge_h_lbl_rc = BoxRc { l: mx + hw + gap, t: sl_lbl_y, r: mr, b: sl_lbl_y + s(16) };
        let edge_h_slider = BoxRc { l: mx + hw + gap, t: edge_h_lbl_rc.b + s(2), r: mr, b: edge_h_lbl_rc.b + s(26) };
        let eb_y = edge_int_slider.b + s(6);
        let edge_mon_box = BoxRc { l: mx, t: eb_y, r: mr, b: eb_y + s(28) };

        // Tab 5: Hotkeys — rows stretch gently when window is taller
        let hk_top_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(114) };
        let tog_hk_global = BoxRc { l: mx, t: hk_top_card.t + s(26), r: mr, b: hk_top_card.t + s(50) };
        let tog_hk_safe = BoxRc { l: mx, t: tog_hk_global.b + s(4), r: mr, b: tog_hk_global.b + s(28) };
        let tog_hk_fs = BoxRc { l: mx, t: tog_hk_safe.b + s(4), r: mr, b: tog_hk_safe.b + s(28) };

        let hk_list_t = hk_top_card.b + s(10);
        let hk_footer = s(68);
        let hk_list_avail = (h - hk_list_t - hk_footer - bottom_pad).max(s(290));
        let hk_rgap = s(4);
        let hk_hdr_overhead = s(58);
        let hk_rh = ((hk_list_avail - hk_hdr_overhead - hk_rgap * 8) / 10).clamp(s(22), s(36));
        let hk_list_h = hk_hdr_overhead + hk_rh * 10 + hk_rgap * 8;
        let hk_list_card = BoxRc { l: pad, t: hk_list_t, r: pad + inner, b: hk_list_t + hk_list_h };
        let hk_hdr0_rc = BoxRc { l: mx, t: hk_list_card.t + s(8), r: mr, b: hk_list_card.t + s(24) };
        let g0_y = hk_hdr0_rc.b + s(4);
        let g0_end = g0_y + 7 * hk_rh + 6 * hk_rgap;
        let hk_hdr1_rc = BoxRc { l: mx, t: g0_end + s(6), r: mr, b: g0_end + s(22) };
        let g1_y = hk_hdr1_rc.b + s(4);
        let hk_rows = std::array::from_fn(|i| {
            let rt = if i < 7 {
                g0_y + i as i32 * (hk_rh + hk_rgap)
            } else {
                g1_y + (i - 7) as i32 * (hk_rh + hk_rgap)
            };
            BoxRc { l: mx, t: rt, r: mr, b: rt + hk_rh }
        });
        let hk_reset_btn = BoxRc { l: pad, t: hk_list_card.b + s(10), r: pad + inner, b: hk_list_card.b + s(42) };
        let hk_hint_rc = BoxRc { l: pad, t: hk_reset_btn.b + s(6), r: pad + inner, b: hk_reset_btn.b + s(28) };

        // Tab 6: Updates & Backup — recessed info panel fills the vertical space meaningfully
        let backup_h = s(124);
        let upd_fixed_after = s(36) + backup_h;
        let upd_card_h = (h - top - upd_fixed_after - bottom_pad).clamp(s(280), s(520));
        let update_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + upd_card_h };
        let update_ver_rc = BoxRc { l: mx, t: update_card.t + s(30), r: mr - s(96), b: update_card.t + s(64) };
        let upd_bottom_btns_h = s(112); // prog bar + check/install + open btn + gaps
        let info_t = update_ver_rc.b + s(8);
        let info_h = (update_card.b - info_t - upd_bottom_btns_h).max(s(92));
        let update_info_box = BoxRc { l: mx, t: info_t, r: mr, b: info_t + info_h };
        let update_status_rc = BoxRc {
            l: update_info_box.l + s(12),
            t: update_info_box.t + s(10),
            r: update_info_box.r - s(12),
            b: update_info_box.t + s(34),
        };
        let update_notes_rc = BoxRc {
            l: update_info_box.l + s(12),
            t: update_status_rc.b + s(6),
            r: update_info_box.r - s(12),
            b: update_info_box.b - s(10),
        };
        let update_prog_rc = BoxRc { l: mx, t: update_info_box.b + s(10), r: mr, b: update_info_box.b + s(18) };
        let update_check_btn = BoxRc { l: mx, t: update_prog_rc.b + s(8), r: mx + hw, b: update_prog_rc.b + s(42) };
        let update_install_btn = BoxRc { l: mx + hw + gap, t: update_prog_rc.b + s(8), r: mr, b: update_prog_rc.b + s(42) };
        let update_open_btn = BoxRc { l: mx, t: update_check_btn.b + s(8), r: mr, b: update_check_btn.b + s(40) };
        let update_hint_rc = BoxRc { l: pad, t: update_card.b + s(10), r: pad + inner, b: update_card.b + s(30) };

        let backup_card = BoxRc { l: pad, t: update_hint_rc.b + s(10), r: pad + inner, b: update_hint_rc.b + s(10) + backup_h };
        let bby = backup_card.t + s(34);
        let export_btn = BoxRc { l: mx, t: bby, r: mx + m3w, b: bby + s(34) };
        let import_btn = BoxRc { l: mx + m3w + gap, t: bby, r: mx + m3w * 2 + gap, b: bby + s(34) };
        let open_data_btn = BoxRc { l: mx + (m3w + gap) * 2, t: bby, r: mr, b: bby + s(34) };
        let backup_status_rc = BoxRc { l: mx, t: export_btn.b + s(8), r: mr, b: backup_card.b - s(8) };

        Self {
            header_h,
            min_btn,
            max_btn,
            close_btn,
            tab_bar,
            tabs,
            rail_exit_btn,
            rail_status_btn,
            live_card,
            mode_card,
            modes,
            mode_desc_rc,
            tog_adaptive,
            adaptive_sub_rc,
            scene_preset_lbl_rc,
            scene_presets,
            extras_card,
            opacity_card,
            atmosphere_hdr_rc,
            tog_atmosphere,
            atmosphere_sub_rc,
            opacity_hdr_rc,
            opacity_lbl_rc,
            slider_rect,
            pal_card,
            pals,
            pal_hint_rc,
            joker_card,
            tog_joker,
            joker_desc_rc,
            joker_pack_btn,
            joker_reload_btn,
            dancer_card,
            tog_dancer,
            dancer_add_btn,
            dancer_side_btn,
            dancer_pack_btn,
            dancer_lib_lbl_rc,
            dancer_page_prev,
            dancer_page_lbl_rc,
            dancer_page_next,
            dancer_list_rows,
            dancer_status_rc,
            heroes_tip_card,
            dpi,
            lyrics_card,
            tog_lyrics,
            lyrics_desc_rc,
            tog_living_lyrics,
            offset_box,
            offset_minus,
            offset_plus,
            offset_chips,
            lyrics_status_rc,
            lyrics_clear_cache_btn,
            edge_sub_card,
            tog_edge_subtitles,
            edge_sub_desc_rc,
            lyrics_preview_card,
            lyrics_badge_rc,
            lyrics_retry_btn,
            source_card,
            source_presets,
            source_box,
            source_prev,
            source_next,
            tog_media,
            tog_media_ctrl,
            tog_bridge,
            bridge_status_rc,
            bridge_ext_btn,
            win_card,
            tog_mini,
            tog_topmost,
            tog_autohide,
            tog_min_restore,
            uiaccess_btn,
            desk_fps_lbl,
            desk_fps_btns,
            fs_fps_lbl,
            fs_fps_btns,
            spatial_card,
            forms,
            form_desc_rc,
            tog_dock,
            reset_island_btn,
            edge_lbl_rc,
            edge_presets,
            edge_preview_rc,
            edge_int_lbl_rc,
            edge_int_slider,
            edge_h_lbl_rc,
            edge_h_slider,
            edge_mon_box,
            hk_top_card,
            tog_hk_global,
            tog_hk_fs,
            tog_hk_safe,
            hk_list_card,
            hk_hdr0_rc,
            hk_hdr1_rc,
            hk_rows,
            hk_reset_btn,
            hk_hint_rc,
            update_card,
            update_ver_rc,
            update_info_box,
            update_status_rc,
            update_notes_rc,
            update_prog_rc,
            update_check_btn,
            update_install_btn,
            update_open_btn,
            update_hint_rc,
            backup_card,
            export_btn,
            import_btn,
            open_data_btn,
            backup_status_rc,
        }
    }
}

pub(super) fn compute_settings_dock(
    new_x: i32,
    new_y: i32,
    win_w: i32,
    dpi: i32,
    widget: Option<(i32, i32, i32, i32, WindowForm)>,
) -> (i32, i32, DockSide) {
    let Some((wl, wt, wr, _wb, form)) = widget else {
        return (new_x, new_y, DockSide::None);
    };
    if form == WindowForm::EdgeAura {
        return (new_x, new_y, DockSide::None);
    }
    let gap = scale(8, dpi);
    let thr = scale(22, dpi);
    let align_y = (new_y - wt).abs() <= scale(120, dpi);
    if !align_y {
        return (new_x, new_y, DockSide::None);
    }
    let snap_y = if (new_y - wt).abs() <= scale(28, dpi) { wt } else { new_y };
    if (new_x - (wr + gap)).abs() <= thr {
        return (wr + gap, snap_y, DockSide::Right);
    }
    if ((new_x + win_w) - (wl - gap)).abs() <= thr {
        return (wl - gap - win_w, snap_y, DockSide::Left);
    }
    (new_x, new_y, DockSide::None)
}

pub(super) fn hero_row_parts(rc: BoxRc, dpi: i32, is_custom: bool) -> (BoxRc, BoxRc, Option<BoxRc>) {
    if is_custom {
        let del_h = (rc.h() - scale(2, dpi)).max(scale(24, dpi)).min(rc.h());
        let del_t = rc.t + (rc.h() - del_h) / 2;
        let del_rc = BoxRc {
            l: rc.r - scale(28, dpi),
            t: del_t,
            r: rc.r - scale(2, dpi),
            b: del_t + del_h,
        };
        let badge_rc = BoxRc {
            l: del_rc.l - scale(50, dpi),
            t: rc.t + scale(4, dpi),
            r: del_rc.l - scale(4, dpi),
            b: rc.b - scale(4, dpi),
        };
        let sel_rc = BoxRc {
            l: rc.l,
            t: rc.t,
            r: badge_rc.l - scale(4, dpi),
            b: rc.b,
        };
        (sel_rc, badge_rc, Some(del_rc))
    } else {
        let badge_rc = BoxRc {
            l: rc.r - scale(52, dpi),
            t: rc.t + scale(4, dpi),
            r: rc.r - scale(4, dpi),
            b: rc.b - scale(4, dpi),
        };
        let sel_rc = BoxRc {
            l: rc.l,
            t: rc.t,
            r: badge_rc.l - scale(4, dpi),
            b: rc.b,
        };
        (sel_rc, badge_rc, None)
    }
}

pub(super) fn clamped_hero_page(page: usize, total: usize) -> (usize, usize) {
    let pages = total.div_ceil(HEROES_PER_PAGE).max(1);
    (page.min(pages - 1), pages)
}
