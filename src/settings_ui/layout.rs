use crate::theme::WindowForm;
use windows_sys::Win32::Foundation::RECT;

pub(super) fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

pub(super) const BASE_W: i32 = 616;
pub(super) const RAIL_W: i32 = 136;

pub(super) fn base_h_for_tab(tab: usize) -> i32 {
    match tab {
        0 => 458,
        1 => 516,
        2 => 620,
        3 => 598,
        4 => 908,
        5 => 610,
        _ => 500,
    }
}

pub(super) const HEROES_PER_PAGE: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum HoverTarget {
    None,
    Close,
    Tab(usize),
    Mode(usize),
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
    OffsetBox,
    SttProvider(usize),
    PasteKeyBtn,
    ClearKeyBtn,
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
    SourceBox,
    HotkeyRow(usize),
    HotkeyResetBtn,
    UpdateCheckBtn,
    UpdateInstallBtn,
    UpdateOpenPageBtn,
    ExportBtn,
    ImportBtn,
    ExitBtn,
}

#[derive(Clone, Copy)]
pub(super) struct VisibleFlags {
    pub(super) joker_on: bool,
    pub(super) dancer_on: bool,
    pub(super) dancer_rows_vis: usize,
    pub(super) dancer_custom_start: usize, // first visible index belonging to custom GIFs
    pub(super) dancer_has_pages: bool,
    pub(super) lyrics_on: bool,
    pub(super) stt_on: bool,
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
    if lay.close_btn.contains(x, y) {
        return HoverTarget::Close;
    }
    for (i, t) in lay.tabs.iter().enumerate() {
        if t.contains(x, y) {
            return HoverTarget::Tab(i);
        }
    }
    match active_tab {
        0 => {
            for (i, r) in lay.modes.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Mode(i);
                }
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
            if vis.joker_on {
                if lay.joker_pack_btn.contains(x, y) {
                    return HoverTarget::JokerPackBtn;
                }
                if lay.joker_reload_btn.contains(x, y) {
                    return HoverTarget::JokerReloadBtn;
                }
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
            if vis.lyrics_on && lay.offset_box.contains(x, y) {
                return HoverTarget::OffsetBox;
            }
            if vis.stt_on {
                for (i, r) in lay.stt_providers.iter().enumerate() {
                    if r.contains(x, y) {
                        return HoverTarget::SttProvider(i);
                    }
                }
                if lay.paste_key_btn.contains(x, y) {
                    return HoverTarget::PasteKeyBtn;
                }
                if lay.clear_key_btn.contains(x, y) {
                    return HoverTarget::ClearKeyBtn;
                }
            }
        }
        4 => {
            for (i, r) in lay.forms.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::Form(i);
                }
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
            for (i, r) in lay.source_presets.iter().enumerate() {
                if r.contains(x, y) {
                    return HoverTarget::SourcePreset(i);
                }
            }
            if lay.source_box.contains(x, y) {
                return HoverTarget::SourceBox;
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
            if lay.exit_btn.contains(x, y) {
                return HoverTarget::ExitBtn;
            }
        }
        5 => {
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
    pub(super) close_btn: BoxRc,
    pub(super) tab_bar: BoxRc,
    pub(super) tabs: [BoxRc; 7],
    pub(super) live_card: BoxRc,
    // Tab 0: Scene
    pub(super) mode_card: BoxRc,
    pub(super) modes: [BoxRc; 5],
    pub(super) mode_desc_rc: BoxRc,
    pub(super) tog_adaptive: BoxRc,
    pub(super) adaptive_sub_rc: BoxRc,
    pub(super) extras_card: BoxRc,
    pub(super) opacity_card: BoxRc,
    pub(super) tog_atmosphere: BoxRc,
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
    // Tab 3: Text & Speech
    pub(super) lyrics_card: BoxRc,
    pub(super) tog_lyrics: BoxRc,
    pub(super) lyrics_desc_rc: BoxRc,
    pub(super) tog_living_lyrics: BoxRc,
    pub(super) offset_box: BoxRc,
    pub(super) offset_minus: BoxRc,
    pub(super) offset_plus: BoxRc,
    pub(super) stt_card: BoxRc,
    pub(super) tog_silero_vad: BoxRc,
    pub(super) tog_stt: BoxRc,
    pub(super) stt_desc_rc: BoxRc,
    pub(super) stt_providers: [BoxRc; 2],
    pub(super) key_status_rc: BoxRc,
    pub(super) paste_key_btn: BoxRc,
    pub(super) clear_key_btn: BoxRc,
    pub(super) intel_status_rc: BoxRc,
    pub(super) edge_sub_card: BoxRc,
    pub(super) tog_edge_sub_tab3: BoxRc,
    // Tab 4: Window & Forms
    pub(super) source_card: BoxRc,
    pub(super) source_presets: [BoxRc; 3],
    pub(super) source_box: BoxRc,
    pub(super) source_prev: BoxRc,
    pub(super) source_next: BoxRc,
    pub(super) tog_media: BoxRc,
    pub(super) tog_media_ctrl: BoxRc,
    pub(super) bridge_status_rc: BoxRc,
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
    pub(super) tog_edge_subtitles: BoxRc,
    pub(super) edge_mon_box: BoxRc,
    pub(super) win_card: BoxRc,
    pub(super) tog_mini: BoxRc,
    pub(super) tog_topmost: BoxRc,
    pub(super) tog_autohide: BoxRc,
    pub(super) uiaccess_btn: BoxRc,
    pub(super) desk_fps_lbl: BoxRc,
    pub(super) desk_fps_btns: [BoxRc; 4],
    pub(super) fs_fps_lbl: BoxRc,
    pub(super) fs_fps_btns: [BoxRc; 4],
    pub(super) exit_btn: BoxRc,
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
    // Tab 6: Updates
    pub(super) update_card: BoxRc,
    pub(super) update_ver_rc: BoxRc,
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
    pub(super) backup_status_rc: BoxRc,
}

impl TabLayout {
    pub(super) fn compute(w: i32, h: i32, dpi: i32) -> Self {
        let s = |v: i32| (v * dpi + 48) / 96;
        let rail_w = s(RAIL_W);
        let pad_r = s(16);
        let pad = rail_w + s(16);
        let inner = w - pad - pad_r;
        let gap = s(8);
        let header_h = s(46);
        let csz = s(26);
        let close_btn = BoxRc {
            l: w - pad_r - csz,
            t: s(10),
            r: w - pad_r,
            b: s(10) + csz,
        };

        // Left vertical rail navigation (zero truncation for all 7 Russian labels)
        let tab_bar = BoxRc {
            l: 0,
            t: header_h,
            r: rail_w,
            b: h,
        };
        let ty0 = header_h + s(14);
        let th = s(34);
        let tgap = s(4);
        let tabs = std::array::from_fn(|i| {
            let tt = ty0 + i as i32 * (th + tgap);
            BoxRc { l: s(10), t: tt, r: rail_w - s(10), b: tt + th }
        });

        let top = header_h + s(14);
        let m_inner = inner - s(24);
        let mx = pad + s(12);
        let m5w = (m_inner - gap * 4) / 5;
        let m3w = (m_inner - gap * 2) / 3;
        let hw = (m_inner - gap) / 2;

        // Shared live track strip (Tabs 0 & 1)
        let live_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(54) };

        // Tab 0: Scene (live header + 5 modes with geometric glyphs + 2-column Bento row)
        let mode_card = BoxRc { l: pad, t: live_card.b + s(12), r: pad + inner, b: live_card.b + s(190) };
        let my1 = mode_card.t + s(34);
        let modes = [
            BoxRc { l: mx, t: my1, r: mx + m5w, b: my1 + s(50) },
            BoxRc { l: mx + m5w + gap, t: my1, r: mx + m5w * 2 + gap, b: my1 + s(50) },
            BoxRc { l: mx + (m5w + gap) * 2, t: my1, r: mx + m5w * 3 + gap * 2, b: my1 + s(50) },
            BoxRc { l: mx + (m5w + gap) * 3, t: my1, r: mx + m5w * 4 + gap * 3, b: my1 + s(50) },
            BoxRc { l: mx + (m5w + gap) * 4, t: my1, r: mx + m_inner, b: my1 + s(50) },
        ];
        let mode_desc_rc = BoxRc { l: mx, t: my1 + s(56), r: mx + m_inner, b: my1 + s(74) };
        let tog_adaptive = BoxRc { l: mx, t: mode_card.t + s(122), r: mx + m_inner, b: mode_card.t + s(148) };
        let adaptive_sub_rc = BoxRc { l: mx, t: tog_adaptive.b + s(2), r: mx + m_inner, b: mode_card.b - s(8) };

        let bento_gap = s(10);
        let bento_w = (inner - bento_gap) / 2;
        let extras_card = BoxRc { l: pad, t: mode_card.b + s(12), r: pad + bento_w, b: mode_card.b + s(130) };
        let opacity_card = BoxRc { l: extras_card.r + bento_gap, t: mode_card.b + s(12), r: pad + inner, b: mode_card.b + s(130) };
        let tog_atmosphere = BoxRc { l: extras_card.l + s(12), t: extras_card.t + s(38), r: extras_card.r - s(12), b: extras_card.t + s(68) };
        let opacity_lbl_rc = BoxRc { l: opacity_card.l + s(12), t: opacity_card.t + s(38), r: opacity_card.r - s(12), b: opacity_card.t + s(66) };
        let slider_rect = BoxRc { l: opacity_card.l + s(12), t: opacity_card.t + s(76), r: opacity_card.r - s(12), b: opacity_card.t + s(98) };

        // Tab 1: Colors (live header + 2x3 palette gallery with mini spectrum bars)
        let pal_card = BoxRc { l: pad, t: live_card.b + s(12), r: pad + inner, b: live_card.b + s(360) };
        let py0 = pal_card.t + s(36);
        let ph = s(94);
        let pgap = s(10);
        let pals = [
            BoxRc { l: mx, t: py0, r: mx + hw, b: py0 + ph },
            BoxRc { l: mx + hw + gap, t: py0, r: mx + m_inner, b: py0 + ph },
            BoxRc { l: mx, t: py0 + ph + pgap, r: mx + hw, b: py0 + ph * 2 + pgap },
            BoxRc { l: mx + hw + gap, t: py0 + ph + pgap, r: mx + m_inner, b: py0 + ph * 2 + pgap },
            BoxRc { l: mx, t: py0 + (ph + pgap) * 2, r: mx + hw, b: py0 + ph * 3 + pgap * 2 },
            BoxRc { l: mx + hw + gap, t: py0 + (ph + pgap) * 2, r: mx + m_inner, b: py0 + ph * 3 + pgap * 2 },
        ];
        let pal_hint_rc = BoxRc { l: pad, t: pal_card.b + s(8), r: pad + inner, b: pal_card.b + s(28) };

        // Tab 2: Characters (progressive disclosure)
        let joker_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(132) };
        let tog_joker = BoxRc { l: mx, t: joker_card.t + s(28), r: mx + m_inner, b: joker_card.t + s(54) };
        let joker_desc_rc = BoxRc { l: mx, t: tog_joker.b + s(4), r: mx + m_inner, b: tog_joker.b + s(22) };
        let joker_pack_btn = BoxRc { l: mx, t: joker_desc_rc.b + s(10), r: mx + hw, b: joker_desc_rc.b + s(42) };
        let joker_reload_btn = BoxRc { l: mx + hw + gap, t: joker_desc_rc.b + s(10), r: mx + m_inner, b: joker_desc_rc.b + s(42) };

        let dancer_card = BoxRc { l: pad, t: joker_card.b + s(12), r: pad + inner, b: joker_card.b + s(350) };
        let tog_dancer = BoxRc { l: mx, t: dancer_card.t + s(26), r: mx + m_inner, b: dancer_card.t + s(52) };
        let mr = mx + m_inner;
        let ay = tog_dancer.b + s(6);
        let d_fold_w = s(76);
        let d_side_w = s(96);
        let d_add_w = m_inner - gap * 2 - d_side_w - d_fold_w;
        let dancer_add_btn = BoxRc { l: mx, t: ay, r: mx + d_add_w, b: ay + s(30) };
        let dancer_side_btn = BoxRc { l: dancer_add_btn.r + gap, t: ay, r: dancer_add_btn.r + gap + d_side_w, b: ay + s(30) };
        let dancer_pack_btn = BoxRc { l: dancer_side_btn.r + gap, t: ay, r: mr, b: ay + s(30) };

        let lib_y = dancer_add_btn.b + s(10);
        let dancer_lib_lbl_rc = BoxRc { l: mx, t: lib_y, r: mr - s(82), b: lib_y + s(18) };
        let dancer_page_prev = BoxRc { l: mr - s(76), t: lib_y - s(1), r: mr - s(52), b: lib_y + s(19) };
        let dancer_page_lbl_rc = BoxRc { l: mr - s(50), t: lib_y, r: mr - s(26), b: lib_y + s(18) };
        let dancer_page_next = BoxRc { l: mr - s(24), t: lib_y - s(1), r: mr, b: lib_y + s(19) };

        let ly0 = dancer_lib_lbl_rc.b + s(6);
        let rh = s(28);
        let rg = s(4);
        let dancer_list_rows = [
            BoxRc { l: mx, t: ly0, r: mr, b: ly0 + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg), r: mr, b: ly0 + (rh + rg) + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg) * 2, r: mr, b: ly0 + (rh + rg) * 2 + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg) * 3, r: mr, b: ly0 + (rh + rg) * 3 + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg) * 4, r: mr, b: ly0 + (rh + rg) * 4 + rh },
            BoxRc { l: mx, t: ly0 + (rh + rg) * 5, r: mr, b: ly0 + (rh + rg) * 5 + rh },
        ];
        let dancer_status_rc = BoxRc { l: mx, t: dancer_list_rows[5].b + s(6), r: mr, b: dancer_card.b - s(6) };

        let heroes_tip_card = BoxRc { l: pad, t: dancer_card.b + s(12), r: pad + inner, b: dancer_card.b + s(70) };

        // Tab 3: Text & Speech
        let lyrics_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(162) };
        let tog_lyrics = BoxRc { l: mx, t: lyrics_card.t + s(28), r: mx + m_inner, b: lyrics_card.t + s(54) };
        let lyrics_desc_rc = BoxRc { l: mx, t: tog_lyrics.b + s(2), r: mx + m_inner, b: tog_lyrics.b + s(20) };
        let tog_living_lyrics = BoxRc { l: mx, t: lyrics_desc_rc.b + s(6), r: mx + m_inner, b: lyrics_desc_rc.b + s(32) };
        let offset_box = BoxRc { l: mx, t: tog_living_lyrics.b + s(8), r: mx + m_inner, b: tog_living_lyrics.b + s(40) };
        let oaw = s(34);
        let offset_minus = BoxRc { l: offset_box.l, t: offset_box.t, r: offset_box.l + oaw, b: offset_box.b };
        let offset_plus = BoxRc { l: offset_box.r - oaw, t: offset_box.t, r: offset_box.r, b: offset_box.b };

        let stt_card = BoxRc { l: pad, t: lyrics_card.b + s(12), r: pad + inner, b: lyrics_card.b + s(294) };
        let tog_silero_vad = BoxRc { l: mx, t: stt_card.t + s(28), r: mx + m_inner, b: stt_card.t + s(54) };
        let tog_stt = BoxRc { l: mx, t: tog_silero_vad.b + s(6), r: mx + m_inner, b: tog_silero_vad.b + s(32) };
        let stt_desc_rc = BoxRc { l: mx, t: tog_stt.b + s(2), r: mx + m_inner, b: tog_stt.b + s(20) };
        let spy = stt_desc_rc.b + s(10);
        let stt_providers = [
            BoxRc { l: mx, t: spy, r: mx + hw, b: spy + s(32) },
            BoxRc { l: mx + hw + gap, t: spy, r: mx + m_inner, b: spy + s(32) },
        ];
        let key_status_rc = BoxRc { l: mx, t: stt_providers[0].b + s(10), r: mx + m_inner, b: stt_providers[0].b + s(40) };
        let kw = (m_inner - gap) * 2 / 3;
        let paste_key_btn = BoxRc { l: mx, t: key_status_rc.b + s(10), r: mx + kw, b: key_status_rc.b + s(42) };
        let clear_key_btn = BoxRc { l: mx + kw + gap, t: key_status_rc.b + s(10), r: mx + m_inner, b: key_status_rc.b + s(42) };
        let intel_status_rc = BoxRc { l: mx, t: paste_key_btn.b + s(8), r: mx + m_inner, b: stt_card.b - s(8) };
        let edge_sub_card = BoxRc { l: pad, t: stt_card.b + s(12), r: pad + inner, b: stt_card.b + s(66) };
        let tog_edge_sub_tab3 = BoxRc { l: mx, t: edge_sub_card.t + s(24), r: mx + m_inner, b: edge_sub_card.t + s(50) };

        // Tab 4: Window & Forms (Card | DynamicIsland | EdgeAura + mini ribbon preview)
        let source_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(204) };
        let spy_src = source_card.t + s(28);
        let source_presets = [
            BoxRc { l: mx, t: spy_src, r: mx + m3w, b: spy_src + s(30) },
            BoxRc { l: mx + m3w + gap, t: spy_src, r: mx + m3w * 2 + gap, b: spy_src + s(30) },
            BoxRc { l: mx + (m3w + gap) * 2, t: spy_src, r: mx + m_inner, b: spy_src + s(30) },
        ];
        let source_box = BoxRc { l: mx, t: source_presets[0].b + s(8), r: mx + m_inner, b: source_presets[0].b + s(40) };
        let aw = s(34);
        let source_prev = BoxRc { l: source_box.l, t: source_box.t, r: source_box.l + aw, b: source_box.b };
        let source_next = BoxRc { l: source_box.r - aw, t: source_box.t, r: source_box.r, b: source_box.b };
        let tog_media = BoxRc { l: mx, t: source_box.b + s(10), r: mx + m_inner, b: source_box.b + s(36) };
        let tog_media_ctrl = BoxRc { l: mx, t: tog_media.b + s(6), r: mx + m_inner, b: tog_media.b + s(32) };
        let bridge_status_rc = BoxRc { l: mx, t: tog_media_ctrl.b + s(6), r: mx + m_inner, b: tog_media_ctrl.b + s(24) };

        let spatial_card = BoxRc { l: pad, t: source_card.b + s(12), r: pad + inner, b: source_card.b + s(340) };
        let fy = spatial_card.t + s(30);
        let forms = [
            BoxRc { l: mx, t: fy, r: mx + m3w, b: fy + s(34) },
            BoxRc { l: mx + m3w + gap, t: fy, r: mx + m3w * 2 + gap, b: fy + s(34) },
            BoxRc { l: mx + (m3w + gap) * 2, t: fy, r: mx + m_inner, b: fy + s(34) },
        ];
        let form_desc_rc = BoxRc { l: mx, t: forms[0].b + s(6), r: mx + m_inner, b: forms[0].b + s(24) };
        let tog_dock = BoxRc { l: mx, t: form_desc_rc.b + s(8), r: mx + m_inner, b: form_desc_rc.b + s(42) };
        let reset_island_btn = tog_dock;
        let edge_lbl_rc = BoxRc { l: mx, t: form_desc_rc.b + s(4), r: mx + m_inner, b: form_desc_rc.b + s(20) };
        let epy = edge_lbl_rc.b + s(4);
        let edge_presets = [
            BoxRc { l: mx, t: epy, r: mx + m3w, b: epy + s(30) },
            BoxRc { l: mx + m3w + gap, t: epy, r: mx + m3w * 2 + gap, b: epy + s(30) },
            BoxRc { l: mx + (m3w + gap) * 2, t: epy, r: mx + m_inner, b: epy + s(30) },
        ];
        let edge_preview_rc = BoxRc { l: mx, t: edge_presets[0].b + s(6), r: mx + m_inner, b: edge_presets[0].b + s(28) };
        let edge_int_lbl_rc = BoxRc { l: mx, t: edge_preview_rc.b + s(6), r: mx + m_inner, b: edge_preview_rc.b + s(22) };
        let edge_int_slider = BoxRc { l: mx, t: edge_int_lbl_rc.b + s(2), r: mx + m_inner, b: edge_int_lbl_rc.b + s(20) };
        let edge_h_lbl_rc = BoxRc { l: mx, t: edge_int_slider.b + s(4), r: mx + m_inner, b: edge_int_slider.b + s(20) };
        let edge_h_slider = BoxRc { l: mx, t: edge_h_lbl_rc.b + s(2), r: mx + m_inner, b: edge_h_lbl_rc.b + s(20) };
        let tog_edge_subtitles = BoxRc { l: mx, t: edge_h_slider.b + s(6), r: mx + m_inner, b: edge_h_slider.b + s(30) };
        let edge_mon_box = BoxRc { l: mx, t: tog_edge_subtitles.b + s(6), r: mx + m_inner, b: tog_edge_subtitles.b + s(34) };

        let win_card = BoxRc { l: pad, t: spatial_card.b + s(12), r: pad + inner, b: spatial_card.b + s(226) };
        let wy = win_card.t + s(26);
        let tog_mini = BoxRc { l: mx, t: wy, r: mx + m_inner, b: wy + s(24) };
        let tog_topmost = BoxRc { l: mx, t: wy + s(26), r: mx + m_inner, b: wy + s(50) };
        let tog_autohide = BoxRc { l: mx, t: wy + s(52), r: mx + m_inner, b: wy + s(76) };
        let uiaccess_btn = BoxRc { l: mx, t: wy + s(80), r: mx + m_inner, b: wy + s(106) };
        let fbw = s(48);
        let fgap = s(4);
        let f_tot = fbw * 4 + fgap * 3;
        let fx0 = mx + m_inner - f_tot;
        let dfy = wy + s(114);
        let desk_fps_lbl = BoxRc { l: mx, t: dfy, r: fx0 - s(8), b: dfy + s(26) };
        let desk_fps_btns = std::array::from_fn(|i| {
            let bl = fx0 + i as i32 * (fbw + fgap);
            BoxRc { l: bl, t: dfy, r: bl + fbw, b: dfy + s(26) }
        });
        let ffy = wy + s(146);
        let fs_fps_lbl = BoxRc { l: mx, t: ffy, r: fx0 - s(8), b: ffy + s(26) };
        let fs_fps_btns = std::array::from_fn(|i| {
            let bl = fx0 + i as i32 * (fbw + fgap);
            BoxRc { l: bl, t: ffy, r: bl + fbw, b: ffy + s(26) }
        });

        let exit_btn = BoxRc { l: pad, t: win_card.b + s(12), r: pad + inner, b: win_card.b + s(48) };

        // Tab 5: Hotkeys (grouped: Playback 0..7 + Visual/Window 7..10 with keycap chips)
        let hk_top_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(126) };
        let tog_hk_global = BoxRc { l: mx, t: hk_top_card.t + s(28), r: mx + m_inner, b: hk_top_card.t + s(54) };
        let tog_hk_fs = BoxRc { l: mx, t: tog_hk_global.b + s(4), r: mx + m_inner, b: tog_hk_global.b + s(30) };
        let tog_hk_safe = BoxRc { l: mx, t: tog_hk_fs.b + s(4), r: mx + m_inner, b: tog_hk_fs.b + s(30) };

        let hk_list_card = BoxRc { l: pad, t: hk_top_card.b + s(12), r: pad + inner, b: hk_top_card.b + s(346) };
        let hk_hdr0_rc = BoxRc { l: mx, t: hk_list_card.t + s(8), r: mx + m_inner, b: hk_list_card.t + s(24) };
        let hk_rh = s(24);
        let hk_rgap = s(4);
        let g0_y = hk_hdr0_rc.b + s(4);
        let hk_hdr1_rc = BoxRc { l: mx, t: g0_y + 7 * hk_rh + 6 * hk_rgap + s(6), r: mx + m_inner, b: g0_y + 7 * hk_rh + 6 * hk_rgap + s(22) };
        let g1_y = hk_hdr1_rc.b + s(4);
        let hk_rows = std::array::from_fn(|i| {
            let rt = if i < 7 {
                g0_y + i as i32 * (hk_rh + hk_rgap)
            } else {
                g1_y + (i - 7) as i32 * (hk_rh + hk_rgap)
            };
            BoxRc { l: mx, t: rt, r: mx + m_inner, b: rt + hk_rh }
        });
        let hk_reset_btn = BoxRc { l: pad, t: hk_list_card.b + s(10), r: pad + inner, b: hk_list_card.b + s(42) };
        let hk_hint_rc = BoxRc { l: pad, t: hk_reset_btn.b + s(4), r: pad + inner, b: hk_reset_btn.b + s(26) };

        // Tab 6: Updates (version hero + status badge + progress bar)
        let update_card = BoxRc { l: pad, t: top, r: pad + inner, b: top + s(270) };
        let update_ver_rc = BoxRc { l: mx, t: update_card.t + s(34), r: mx + m_inner - s(92), b: update_card.t + s(68) };
        let update_status_rc = BoxRc { l: mx, t: update_ver_rc.b + s(6), r: mx + m_inner, b: update_ver_rc.b + s(30) };
        let update_notes_rc = BoxRc { l: mx, t: update_status_rc.b + s(4), r: mx + m_inner, b: update_status_rc.b + s(42) };
        let update_prog_rc = BoxRc { l: mx, t: update_notes_rc.b + s(4), r: mx + m_inner, b: update_notes_rc.b + s(12) };
        let update_check_btn = BoxRc { l: mx, t: update_prog_rc.b + s(8), r: mx + hw, b: update_prog_rc.b + s(44) };
        let update_install_btn = BoxRc { l: mx + hw + gap, t: update_prog_rc.b + s(8), r: mx + m_inner, b: update_prog_rc.b + s(44) };
        let update_open_btn = BoxRc { l: mx, t: update_check_btn.b + s(10), r: mx + m_inner, b: update_check_btn.b + s(44) };
        let update_hint_rc = BoxRc { l: pad, t: update_card.b + s(10), r: pad + inner, b: update_card.b + s(34) };
        let backup_card = BoxRc { l: pad, t: update_hint_rc.b + s(12), r: pad + inner, b: update_hint_rc.b + s(118) };
        let export_btn = BoxRc { l: mx, t: backup_card.t + s(34), r: mx + hw, b: backup_card.t + s(68) };
        let import_btn = BoxRc { l: mx + hw + gap, t: backup_card.t + s(34), r: mx + m_inner, b: backup_card.t + s(68) };
        let backup_status_rc = BoxRc { l: mx, t: export_btn.b + s(6), r: mx + m_inner, b: backup_card.b - s(8) };

        Self {
            header_h,
            close_btn,
            tab_bar,
            tabs,
            live_card,
            mode_card,
            modes,
            mode_desc_rc,
            tog_adaptive,
            adaptive_sub_rc,
            extras_card,
            opacity_card,
            tog_atmosphere,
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
            stt_card,
            tog_silero_vad,
            tog_stt,
            stt_desc_rc,
            stt_providers,
            key_status_rc,
            paste_key_btn,
            clear_key_btn,
            intel_status_rc,
            edge_sub_card,
            tog_edge_sub_tab3,
            source_card,
            source_presets,
            source_box,
            source_prev,
            source_next,
            tog_media,
            tog_media_ctrl,
            bridge_status_rc,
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
            tog_edge_subtitles,
            edge_mon_box,
            win_card,
            tog_mini,
            tog_topmost,
            tog_autohide,
            uiaccess_btn,
            desk_fps_lbl,
            desk_fps_btns,
            fs_fps_lbl,
            fs_fps_btns,
            exit_btn,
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
        let del_rc = BoxRc {
            l: rc.r - scale(24, dpi),
            t: rc.t + scale(3, dpi),
            r: rc.r - scale(3, dpi),
            b: rc.b - scale(3, dpi),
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
