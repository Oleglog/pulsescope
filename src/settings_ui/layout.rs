pub(super) use crate::theme::{EdgeLayoutPreset, PaletteKind, WindowForm};
use windows_sys::Win32::Foundation::RECT;

pub(super) fn scale(px: i32, dpi: i32) -> i32 {
    (px * dpi + 48) / 96
}

pub(super) const MIN_W: i32 = 760;
pub(super) const MIN_H: i32 = 590;
pub(super) const BASE_W: i32 = 846;
pub(super) const BASE_H: i32 = 642;
pub(super) const INSP_W: i32 = 236;
pub(super) const HEADER_H: i32 = 44;
pub(super) const TAB_BAR_H: i32 = 42;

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
    InspSignalBtn,
    Tab(usize),
    InspDropBtn,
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
    if lay.signal_btn.contains(x, y) {
        return HoverTarget::InspSignalBtn;
    }
    for (i, t) in lay.tabs.iter().enumerate() {
        if t.contains(x, y) {
            return HoverTarget::Tab(i);
        }
    }
    if lay.insp_drop_btn.contains(x, y) {
        return HoverTarget::InspDropBtn;
    }
    if lay.rail_status_btn.contains(x, y) {
        return HoverTarget::RailStatus;
    }
    if lay.rail_exit_btn.contains(x, y) {
        return HoverTarget::RailExit;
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
                if lay.edge_int_slider.contains(x, y) {
                    return HoverTarget::EdgeIntSlider;
                }
                if lay.edge_h_slider.contains(x, y) {
                    return HoverTarget::EdgeHeightSlider;
                }
                for (i, r) in lay.edge_presets.iter().enumerate() {
                    if r.contains(x, y) {
                        return HoverTarget::EdgePreset(i);
                    }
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
            if lay.source_prev.contains(x, y) {
                return HoverTarget::SourcePrev;
            }
            if lay.source_next.contains(x, y) {
                return HoverTarget::SourceNext;
            }
            if lay.source_box.contains(x, y) {
                return HoverTarget::SourceBox;
            }
            if lay.bridge_ext_btn.contains(x, y) {
                return HoverTarget::BridgeExtBtn;
            }
            if lay.tog_bridge.contains(x, y) {
                return HoverTarget::Toggle(23);
            }
            if lay.tog_autohide.contains(x, y) {
                return HoverTarget::Toggle(11);
            }
            if lay.tog_min_restore.contains(x, y) {
                return HoverTarget::Toggle(24);
            }
            if lay.tog_topmost.contains(x, y) {
                return HoverTarget::Toggle(2);
            }
            if lay.tog_mini.contains(x, y) {
                return HoverTarget::Toggle(1);
            }
            if lay.tog_media.contains(x, y) {
                return HoverTarget::Toggle(0);
            }
            if lay.tog_media_ctrl.contains(x, y) {
                return HoverTarget::Toggle(12);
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
            if !vis.uiaccess_active && lay.uiaccess_btn.contains(x, y) {
                return HoverTarget::UiAccessBtn;
            }
        }
        5 => {
            if lay.hk_reset_btn.contains(x, y) {
                return HoverTarget::HotkeyResetBtn;
            }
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
    pub(super) dpi: i32,
    pub(super) header_h: i32,
    pub(super) body_t: i32,
    pub(super) main_r: i32,
    pub(super) insp_l: i32,
    pub(super) mx: i32,
    pub(super) mr: i32,
    pub(super) h1_rc: BoxRc,
    pub(super) h1_note_rc: BoxRc,
    // Header
    pub(super) signal_btn: BoxRc,
    pub(super) min_btn: BoxRc,
    pub(super) max_btn: BoxRc,
    pub(super) close_btn: BoxRc,
    // Top horizontal tab bar
    pub(super) tab_bar: BoxRc,
    pub(super) tabs: [BoxRc; TAB_COUNT],
    // Persistent right inspector
    pub(super) insp_hdr_rc: BoxRc,
    pub(super) insp_fps_rc: BoxRc,
    pub(super) insp_preview_rc: BoxRc,
    pub(super) insp_vu_l: BoxRc,
    pub(super) insp_vu_r: BoxRc,
    pub(super) insp_track_rc: BoxRc,
    pub(super) insp_sub_rc: BoxRc,
    pub(super) insp_ro: [BoxRc; 4],
    pub(super) insp_status_widget: BoxRc,
    pub(super) insp_status_bridge: BoxRc,
    pub(super) insp_toast_rc: BoxRc,
    pub(super) insp_drop_btn: BoxRc,
    pub(super) rail_status_btn: BoxRc,
    pub(super) rail_exit_btn: BoxRc,
    // Tab 0: Scene
    pub(super) mode_strip: BoxRc,
    pub(super) modes: [BoxRc; 5],
    pub(super) mode_desc_rc: BoxRc,
    pub(super) grp_beh_rc: BoxRc,
    pub(super) tog_adaptive: BoxRc,
    pub(super) adaptive_sub_rc: BoxRc,
    pub(super) scene_preset_row: BoxRc,
    pub(super) scene_preset_bar: BoxRc,
    pub(super) scene_presets: [BoxRc; 3],
    pub(super) tog_atmosphere: BoxRc,
    pub(super) atmosphere_sub_rc: BoxRc,
    pub(super) opacity_row: BoxRc,
    pub(super) opacity_lbl_rc: BoxRc,
    pub(super) slider_rect: BoxRc,
    // Tab 1: Colors (6-row precision list)
    pub(super) pal_hint_rc: BoxRc,
    pub(super) pals: [BoxRc; 6],
    // Tab 2: Characters
    pub(super) joker_row: BoxRc,
    pub(super) tog_joker: BoxRc,
    pub(super) joker_desc_rc: BoxRc,
    pub(super) joker_pack_btn: BoxRc,
    pub(super) joker_reload_btn: BoxRc,
    pub(super) dancer_row: BoxRc,
    pub(super) tog_dancer: BoxRc,
    pub(super) dancer_lib_lbl_rc: BoxRc,
    pub(super) dancer_side_btn: BoxRc,
    pub(super) dancer_pack_btn: BoxRc,
    pub(super) dancer_add_btn: BoxRc,
    pub(super) dancer_page_prev: BoxRc,
    pub(super) dancer_page_lbl_rc: BoxRc,
    pub(super) dancer_page_next: BoxRc,
    pub(super) dancer_list_rows: [BoxRc; HEROES_PER_PAGE],
    pub(super) dancer_status_rc: BoxRc,
    // Tab 3: Lyrics
    pub(super) tog_lyrics: BoxRc,
    pub(super) lyrics_desc_rc: BoxRc,
    pub(super) tog_living_lyrics: BoxRc,
    pub(super) offset_row: BoxRc,
    pub(super) offset_box: BoxRc,
    pub(super) offset_minus: BoxRc,
    pub(super) offset_plus: BoxRc,
    pub(super) offset_chips: [BoxRc; MAX_OFFSET_CHIPS],
    pub(super) lyrics_status_rc: BoxRc,
    pub(super) lyrics_clear_cache_btn: BoxRc,
    pub(super) tog_edge_subtitles: BoxRc,
    pub(super) edge_sub_desc_rc: BoxRc,
    pub(super) lyrics_preview_rc: BoxRc,
    pub(super) lyrics_badge_rc: BoxRc,
    pub(super) lyrics_retry_btn: BoxRc,
    // Tab 4: Window & Sources
    pub(super) form_grp_rc: BoxRc,
    pub(super) form_row: BoxRc,
    pub(super) form_desc_rc: BoxRc,
    pub(super) forms_bar: BoxRc,
    pub(super) forms: [BoxRc; 3],
    pub(super) tog_dock: BoxRc,
    pub(super) reset_island_btn: BoxRc,
    pub(super) edge_int_lbl_rc: BoxRc,
    pub(super) edge_int_slider: BoxRc,
    pub(super) edge_h_lbl_rc: BoxRc,
    pub(super) edge_h_slider: BoxRc,
    pub(super) edge_presets_bar: BoxRc,
    pub(super) edge_presets: [BoxRc; 3],
    pub(super) edge_mon_box: BoxRc,
    pub(super) src_grp_rc: BoxRc,
    pub(super) source_presets_bar: BoxRc,
    pub(super) source_presets: [BoxRc; 3],
    pub(super) source_box: BoxRc,
    pub(super) source_prev: BoxRc,
    pub(super) source_next: BoxRc,
    pub(super) tog_bridge: BoxRc,
    pub(super) bridge_status_rc: BoxRc,
    pub(super) bridge_ext_btn: BoxRc,
    pub(super) win_grp_rc: BoxRc,
    pub(super) tog_autohide: BoxRc,
    pub(super) tog_min_restore: BoxRc,
    pub(super) tog_topmost: BoxRc,
    pub(super) tog_mini: BoxRc,
    pub(super) tog_media: BoxRc,
    pub(super) tog_media_ctrl: BoxRc,
    pub(super) desk_fps_lbl: BoxRc,
    pub(super) desk_fps_bar: BoxRc,
    pub(super) desk_fps_btns: [BoxRc; 4],
    pub(super) fs_fps_lbl: BoxRc,
    pub(super) fs_fps_bar: BoxRc,
    pub(super) fs_fps_btns: [BoxRc; 4],
    pub(super) uiaccess_row: BoxRc,
    pub(super) uiaccess_btn: BoxRc,
    // Tab 5: Hotkeys
    pub(super) hk_reset_btn: BoxRc,
    pub(super) tog_hk_global: BoxRc,
    pub(super) tog_hk_safe: BoxRc,
    pub(super) tog_hk_fs: BoxRc,
    pub(super) hk_hdr0_rc: BoxRc,
    pub(super) hk_hdr1_rc: BoxRc,
    pub(super) hk_rows: [BoxRc; 10],
    // Tab 6: Updates & Backup
    pub(super) update_ver_rc: BoxRc,
    pub(super) update_status_rc: BoxRc,
    pub(super) update_check_btn: BoxRc,
    pub(super) update_install_btn: BoxRc,
    pub(super) update_prog_rc: BoxRc,
    pub(super) update_info_box: BoxRc,
    pub(super) update_notes_rc: BoxRc,
    pub(super) update_open_btn: BoxRc,
    pub(super) update_hint_rc: BoxRc,
    pub(super) backup_grp_rc: BoxRc,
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
        let header_h = s(HEADER_H);
        let tab_bar_h = s(TAB_BAR_H);
        let body_t = header_h + tab_bar_h;
        let insp_w = s(INSP_W);
        let insp_l = w - insp_w;
        let main_r = insp_l;
        let pad_x = s(24);
        let mx = pad_x;
        let mr = main_r - pad_x;
        let mw = (mr - mx).max(s(360));
        let gap = s(8);

        // Header controls
        let cbw = s(30);
        let cbh = s(26);
        let ctop = (header_h - cbh) / 2;
        let bgap = s(5);
        let close_btn = BoxRc { l: w - s(12) - cbw, t: ctop, r: w - s(12), b: ctop + cbh };
        let max_btn = BoxRc { l: close_btn.l - bgap - cbw, t: ctop, r: close_btn.l - bgap, b: ctop + cbh };
        let min_btn = BoxRc { l: max_btn.l - bgap - cbw, t: ctop, r: max_btn.l - bgap, b: ctop + cbh };
        let sig_w = s(116);
        let signal_btn = BoxRc { l: min_btn.l - s(12) - sig_w, t: ctop, r: min_btn.l - s(12), b: ctop + cbh };

        // Top horizontal tab bar (7 tabs with room for icons + Russian labels)
        let tab_bar = BoxRc { l: 0, t: header_h, r: w, b: body_t };
        let tab_widths: [i32; TAB_COUNT] = [74, 66, 72, 70, 68, 86, 108];
        let mut tx = s(14);
        let tabs = std::array::from_fn(|i| {
            let tw = s(tab_widths[i]);
            let rc = BoxRc { l: tx, t: header_h, r: tx + tw, b: body_t };
            tx += tw + s(2);
            rc
        });

        // Persistent right inspector
        let ix = insp_l + s(16);
        let ir = w - s(16);
        let iw = (ir - ix).max(s(140));
        let insp_hdr_rc = BoxRc { l: ix, t: body_t + s(16), r: ir - s(56), b: body_t + s(32) };
        let insp_fps_rc = BoxRc { l: ir - s(56), t: body_t + s(16), r: ir, b: body_t + s(32) };
        let insp_preview_rc = BoxRc { l: ix, t: insp_hdr_rc.b + s(6), r: ir, b: insp_hdr_rc.b + s(6) + s(106) };
        let vu_lbl_w = s(16);
        let insp_vu_l = BoxRc { l: ix + vu_lbl_w, t: insp_preview_rc.b + s(10), r: ir, b: insp_preview_rc.b + s(16) };
        let insp_vu_r = BoxRc { l: ix + vu_lbl_w, t: insp_vu_l.b + s(4), r: ir, b: insp_vu_l.b + s(10) };
        let insp_track_rc = BoxRc { l: ix, t: insp_vu_r.b + s(10), r: ir, b: insp_vu_r.b + s(28) };
        let insp_sub_rc = BoxRc { l: ix, t: insp_track_rc.b + s(1), r: ir, b: insp_track_rc.b + s(17) };
        let ro_t = insp_sub_rc.b + s(14);
        let ro_cw = (iw - s(12)) / 2;
        let ro_h = s(32);
        let insp_ro = [
            BoxRc { l: ix, t: ro_t, r: ix + ro_cw, b: ro_t + ro_h },
            BoxRc { l: ix + ro_cw + s(12), t: ro_t, r: ir, b: ro_t + ro_h },
            BoxRc { l: ix, t: ro_t + ro_h + s(6), r: ix + ro_cw, b: ro_t + ro_h * 2 + s(6) },
            BoxRc { l: ix + ro_cw + s(12), t: ro_t + ro_h + s(6), r: ir, b: ro_t + ro_h * 2 + s(6) },
        ];
        let st_t = insp_ro[2].b + s(14);
        let insp_status_widget = BoxRc { l: ix, t: st_t, r: ir, b: st_t + s(18) };
        let insp_status_bridge = BoxRc { l: ix, t: insp_status_widget.b + s(4), r: ir, b: insp_status_widget.b + s(22) };

        let rail_exit_btn = BoxRc { l: ix, t: h - s(12) - s(27), r: ir, b: h - s(12) };
        let rail_status_btn = BoxRc { l: ix, t: rail_exit_btn.t - s(6) - s(28), r: ir, b: rail_exit_btn.t - s(6) };
        let insp_drop_btn = BoxRc { l: ix, t: rail_status_btn.t - s(6) - s(28), r: ir, b: rail_status_btn.t - s(6) };
        let insp_toast_rc = BoxRc { l: ix, t: insp_drop_btn.t - s(10) - s(16), r: ir, b: insp_drop_btn.t - s(10) };

        // Shared left-pane heading line
        let top = body_t + s(16);
        let h1_rc = BoxRc { l: mx, t: top, r: mr - s(156), b: top + s(26) };
        let h1_note_rc = BoxRc { l: mr - s(156), t: top + s(4), r: mr, b: top + s(24) };

        // Tab 0: Scene
        let mode_strip = BoxRc { l: mx, t: h1_rc.b + s(12), r: mr, b: h1_rc.b + s(12) + s(68) };
        let m5w = mode_strip.w() / 5;
        let modes = std::array::from_fn(|i| {
            let l = mode_strip.l + i as i32 * m5w;
            let r = if i == 4 { mode_strip.r } else { l + m5w };
            BoxRc { l, t: mode_strip.t, r, b: mode_strip.b }
        });
        let mode_desc_rc = BoxRc { l: mx, t: mode_strip.b + s(8), r: mr, b: mode_strip.b + s(26) };
        let grp_beh_rc = BoxRc { l: mx, t: mode_desc_rc.b + s(14), r: mr, b: mode_desc_rc.b + s(30) };
        let row_h = s(44);
        let r0_t = grp_beh_rc.b + s(6);
        let tog_adaptive = BoxRc { l: mx, t: r0_t, r: mr, b: r0_t + row_h };
        let adaptive_sub_rc = BoxRc { l: mx, t: tog_adaptive.t + s(22), r: mr - s(52), b: tog_adaptive.b - s(2) };

        let r1_t = tog_adaptive.b + s(4);
        let scene_preset_row = BoxRc { l: mx, t: r1_t, r: mr, b: r1_t + row_h };
        let sp_bar_w = s(228);
        let scene_preset_bar = BoxRc { l: mr - sp_bar_w, t: r1_t + s(8), r: mr, b: r1_t + s(36) };
        let sp_pad = s(2);
        let sp_inner_w = (scene_preset_bar.w() - sp_pad * 2) / 3;
        let scene_presets = std::array::from_fn(|i| {
            let l = scene_preset_bar.l + sp_pad + i as i32 * sp_inner_w;
            let r = if i == 2 { scene_preset_bar.r - sp_pad } else { l + sp_inner_w };
            BoxRc { l, t: scene_preset_bar.t + sp_pad, r, b: scene_preset_bar.b - sp_pad }
        });

        let r2_t = scene_preset_row.b + s(4);
        let tog_atmosphere = BoxRc { l: mx, t: r2_t, r: mr, b: r2_t + row_h };
        let atmosphere_sub_rc = BoxRc { l: mx, t: tog_atmosphere.t + s(22), r: mr - s(52), b: tog_atmosphere.b - s(2) };

        let r3_t = tog_atmosphere.b + s(4);
        let opacity_row = BoxRc { l: mx, t: r3_t, r: mr, b: r3_t + s(48) };
        let opacity_lbl_rc = BoxRc { l: mr - s(44), t: r3_t + s(12), r: mr, b: r3_t + s(34) };
        let slider_rect = BoxRc { l: mr - s(228), t: r3_t + s(11), r: opacity_lbl_rc.l - s(10), b: r3_t + s(39) };

        // Tab 1: Colors (6 hairline list rows)
        let pal_hint_rc = BoxRc { l: mx, t: h1_rc.b + s(4), r: mr, b: h1_rc.b + s(26) };
        let py0 = pal_hint_rc.b + s(10);
        let pal_rh = ((h - py0 - s(24)) / 6).clamp(s(48), s(62));
        let pals = std::array::from_fn(|i| {
            let t = py0 + i as i32 * pal_rh;
            BoxRc { l: mx, t, r: mr, b: t + pal_rh }
        });

        // Tab 2: Characters
        let jy0 = h1_rc.b + s(8);
        let joker_row = BoxRc { l: mx, t: jy0, r: mr, b: jy0 + s(46) };
        let tog_joker = BoxRc { l: mr - s(42), t: jy0 + s(10), r: mr, b: jy0 + s(36) };
        let joker_desc_rc = BoxRc { l: mx, t: jy0 + s(24), r: mr - (if joker_on { s(220) } else { s(52) }), b: joker_row.b - s(2) };
        let joker_reload_btn = BoxRc { l: tog_joker.l - s(10) - s(92), t: jy0 + s(10), r: tog_joker.l - s(10), b: jy0 + s(36) };
        let joker_pack_btn = BoxRc { l: joker_reload_btn.l - s(6) - s(68), t: jy0 + s(10), r: joker_reload_btn.l - s(6), b: jy0 + s(36) };

        let dy0 = joker_row.b + s(4);
        let dancer_row = BoxRc { l: mx, t: dy0, r: mr, b: dy0 + s(46) };
        let tog_dancer = BoxRc { l: mr - s(42), t: dy0 + s(10), r: mr, b: dy0 + s(36) };

        let tb_y = dancer_row.b + s(12);
        let dancer_add_btn = BoxRc { l: mr - s(104), t: tb_y, r: mr, b: tb_y + s(28) };
        let dancer_pack_btn = BoxRc { l: dancer_add_btn.l - s(6) - s(62), t: tb_y, r: dancer_add_btn.l - s(6), b: tb_y + s(28) };
        let dancer_side_btn = BoxRc { l: dancer_pack_btn.l - s(6) - s(96), t: tb_y, r: dancer_pack_btn.l - s(6), b: tb_y + s(28) };
        let dancer_page_next = BoxRc { l: dancer_side_btn.l - s(8) - s(22), t: tb_y + s(3), r: dancer_side_btn.l - s(8), b: tb_y + s(25) };
        let dancer_page_lbl_rc = BoxRc { l: dancer_page_next.l - s(28), t: tb_y + s(4), r: dancer_page_next.l, b: tb_y + s(24) };
        let dancer_page_prev = BoxRc { l: dancer_page_lbl_rc.l - s(22), t: tb_y + s(3), r: dancer_page_lbl_rc.l, b: tb_y + s(25) };
        let dancer_lib_lbl_rc = BoxRc { l: mx, t: tb_y + s(4), r: dancer_page_prev.l - s(6), b: tb_y + s(24) };

        let list_y0 = tb_y + s(36);
        let list_avail = (h - list_y0 - s(36)).max(s(220));
        let drh = ((list_avail) / HEROES_PER_PAGE as i32).clamp(s(36), s(46));
        let dancer_list_rows = std::array::from_fn(|i| {
            let t = list_y0 + i as i32 * drh;
            BoxRc { l: mx, t, r: mr, b: t + drh }
        });
        let dancer_status_rc = BoxRc { l: mx, t: dancer_list_rows[5].b + s(6), r: mr, b: (dancer_list_rows[5].b + s(26)).min(h - s(8)) };

        // Tab 3: Lyrics
        let ly0 = h1_rc.b + s(8);
        let tog_lyrics = BoxRc { l: mx, t: ly0, r: mr, b: ly0 + s(44) };
        let lyrics_desc_rc = BoxRc { l: mx, t: ly0 + s(23), r: mr - s(52), b: tog_lyrics.b - s(2) };

        let tog_living_lyrics = BoxRc { l: mx, t: tog_lyrics.b + s(4), r: mr, b: tog_lyrics.b + s(48) };
        let off_t = tog_living_lyrics.b + s(4);
        let offset_row = BoxRc { l: mx, t: off_t, r: mr, b: off_t + s(44) };
        let ob_w = s(126);
        let offset_box = BoxRc { l: mr - ob_w, t: off_t + s(8), r: mr, b: off_t + s(36) };
        let oaw = s(28);
        let offset_minus = BoxRc { l: offset_box.l, t: offset_box.t, r: offset_box.l + oaw, b: offset_box.b };
        let offset_plus = BoxRc { l: offset_box.r - oaw, t: offset_box.t, r: offset_box.r, b: offset_box.b };

        let och_y = offset_row.b + s(4);
        let clr_w = s(112);
        let lyrics_clear_cache_btn = BoxRc { l: mr - clr_w, t: och_y + s(2), r: mr, b: och_y + s(28) };
        let chips_space = (lyrics_clear_cache_btn.l - mx - s(8)).max(s(120));
        let ocw = (chips_space - s(12)) / 3;
        let offset_chips = std::array::from_fn(|i| {
            let l = mx + i as i32 * (ocw + s(6));
            let r = l + ocw;
            BoxRc { l, t: och_y + s(3), r, b: och_y + s(27) }
        });
        let lyrics_status_rc = BoxRc { l: mx, t: och_y + s(4), r: lyrics_clear_cache_btn.l - s(8), b: och_y + s(26) };

        let es_t = if lyrics_on { och_y + s(34) } else { tog_lyrics.b + s(4) };
        let tog_edge_subtitles = BoxRc { l: mx, t: es_t, r: mr, b: es_t + s(44) };
        let edge_sub_desc_rc = BoxRc { l: mx, t: es_t + s(23), r: mr - s(52), b: tog_edge_subtitles.b - s(2) };

        let lp_t = tog_edge_subtitles.b + s(14);
        let lp_b = (h - s(22)).min(lp_t + s(166)).max(lp_t + s(110));
        let lyrics_preview_rc = BoxRc { l: mx, t: lp_t, r: mr, b: lp_b };
        let lyrics_badge_rc = BoxRc { l: mr - s(148), t: lp_t + s(10), r: mr - s(14), b: lp_t + s(32) };
        let retry_w = s(146);
        let retry_cx = (mx + mr) / 2;
        let retry_y = (lp_t + (lp_b - lp_t) / 2 + s(16)).min(lp_b - s(40));
        let lyrics_retry_btn = BoxRc { l: retry_cx - retry_w / 2, t: retry_y, r: retry_cx + retry_w / 2, b: retry_y + s(28) };

        // Tab 4: Window & Sources — clean horizontal rows, ZERO clipping at MIN_W=760 / MIN_H=590!
        let hw = (mw - s(18)) / 2;
        let col1_l = mx + hw + s(18);
        let form_grp_rc = BoxRc { l: mx, t: h1_rc.b + s(6), r: mr, b: h1_rc.b + s(22) };
        let frow_t = form_grp_rc.b + s(4);
        let form_row = BoxRc { l: mx, t: frow_t, r: mr, b: frow_t + s(38) };
        let fbar_w = s(222);
        let forms_bar = BoxRc { l: mr - fbar_w, t: frow_t + s(5), r: mr, b: frow_t + s(33) };
        let f_iw = (forms_bar.w() - s(4)) / 3;
        let forms = std::array::from_fn(|i| {
            let l = forms_bar.l + s(2) + i as i32 * f_iw;
            let r = if i == 2 { forms_bar.r - s(2) } else { l + f_iw };
            BoxRc { l, t: forms_bar.t + s(2), r, b: forms_bar.b - s(2) }
        });
        let form_desc_rc = BoxRc { l: mx, t: frow_t + s(20), r: forms_bar.l - s(10), b: form_row.b - s(2) };

        let cond_t = form_row.b + s(6);
        let tog_dock = BoxRc { l: mx, t: cond_t, r: mr, b: cond_t + s(34) };
        let reset_island_btn = BoxRc { l: mr - s(196), t: cond_t + s(3), r: mr, b: cond_t + s(31) };
        // EdgeAura 2-column sliders + layout/monitor row
        let edge_int_lbl_rc = BoxRc { l: mx, t: cond_t, r: mx + hw, b: cond_t + s(15) };
        let edge_int_slider = BoxRc { l: mx, t: edge_int_lbl_rc.b + s(1), r: mx + hw, b: edge_int_lbl_rc.b + s(23) };
        let edge_h_lbl_rc = BoxRc { l: col1_l, t: cond_t, r: mr, b: cond_t + s(15) };
        let edge_h_slider = BoxRc { l: col1_l, t: edge_h_lbl_rc.b + s(1), r: mr, b: edge_h_lbl_rc.b + s(23) };
        let ep_y = edge_int_slider.b + s(5);
        let edge_presets_bar = BoxRc { l: mx, t: ep_y, r: mx + s(198), b: ep_y + s(26) };
        let ep_iw = (edge_presets_bar.w() - s(4)) / 3;
        let edge_presets = std::array::from_fn(|i| {
            let l = edge_presets_bar.l + s(2) + i as i32 * ep_iw;
            let r = if i == 2 { edge_presets_bar.r - s(2) } else { l + ep_iw };
            BoxRc { l, t: edge_presets_bar.t + s(2), r, b: edge_presets_bar.b - s(2) }
        });
        let edge_mon_box = BoxRc { l: edge_presets_bar.r + s(12), t: ep_y, r: mr, b: ep_y + s(26) };

        let src_grp_t = ep_y + s(36);
        let src_grp_rc = BoxRc { l: mx, t: src_grp_t, r: mr, b: src_grp_t + s(16) };
        let sr_y = src_grp_rc.b + s(4);
        let spbar_w = s(186);
        let source_presets_bar = BoxRc { l: mx, t: sr_y + s(2), r: mx + spbar_w, b: sr_y + s(28) };
        let s_iw = (source_presets_bar.w() - s(4)) / 3;
        let source_presets = std::array::from_fn(|i| {
            let l = source_presets_bar.l + s(2) + i as i32 * s_iw;
            let r = if i == 2 { source_presets_bar.r - s(2) } else { l + s_iw };
            BoxRc { l, t: source_presets_bar.t + s(2), r, b: source_presets_bar.b - s(2) }
        });
        let source_box = BoxRc { l: source_presets_bar.r + s(10), t: sr_y + s(2), r: mr, b: sr_y + s(28) };
        let aw = s(24);
        let source_prev = BoxRc { l: source_box.l, t: source_box.t, r: source_box.l + aw, b: source_box.b };
        let source_next = BoxRc { l: source_box.r - aw, t: source_box.t, r: source_box.r, b: source_box.b };

        let br_y = source_box.b + s(6);
        let tog_bridge = BoxRc { l: mx, t: br_y, r: mr, b: br_y + s(36) };
        let bridge_ext_btn = BoxRc { l: mr - s(44) - s(98), t: br_y + s(5), r: mr - s(44), b: br_y + s(31) };
        let bridge_status_rc = BoxRc { l: mx, t: br_y + s(19), r: bridge_ext_btn.l - s(8), b: br_y + s(35) };

        let win_grp_t = tog_bridge.b + s(10);
        let win_grp_rc = BoxRc { l: mx, t: win_grp_t, r: mr, b: win_grp_t + s(16) };
        let p0_y = win_grp_rc.b + s(4);
        let prh = s(30);
        let tog_autohide = BoxRc { l: mx, t: p0_y, r: mx + hw, b: p0_y + prh };
        let tog_min_restore = BoxRc { l: col1_l, t: p0_y, r: mr, b: p0_y + prh };
        let p1_y = p0_y + prh + s(3);
        let tog_topmost = BoxRc { l: mx, t: p1_y, r: mx + hw, b: p1_y + prh };
        let tog_mini = BoxRc { l: col1_l, t: p1_y, r: mr, b: p1_y + prh };
        let p2_y = p1_y + prh + s(3);
        let tog_media = BoxRc { l: mx, t: p2_y, r: mx + hw, b: p2_y + prh };
        let tog_media_ctrl = BoxRc { l: col1_l, t: p2_y, r: mr, b: p2_y + prh };

        let fps_y = p2_y + prh + s(6);
        let fbar_seg_w = s(150);
        let desk_fps_lbl = BoxRc { l: mx, t: fps_y, r: mx + hw - fbar_seg_w - s(4), b: fps_y + s(26) };
        let desk_fps_bar = BoxRc { l: mx + hw - fbar_seg_w, t: fps_y, r: mx + hw, b: fps_y + s(26) };
        let fw4 = [30, 30, 30, 56];
        let desk_fps_btns = build_fps_rects(desk_fps_bar, &fw4, dpi);
        let fs_fps_lbl = BoxRc { l: col1_l, t: fps_y, r: mr - fbar_seg_w - s(4), b: fps_y + s(26) };
        let fs_fps_bar = BoxRc { l: mr - fbar_seg_w, t: fps_y, r: mr, b: fps_y + s(26) };
        let fs_fps_btns = build_fps_rects(fs_fps_bar, &fw4, dpi);

        let uia_y = fps_y + s(32);
        let uiaccess_row = BoxRc { l: mx, t: uia_y, r: mr, b: uia_y + s(32) };
        let uiaccess_btn = BoxRc { l: mr - s(112), t: uia_y + s(3), r: mr, b: uia_y + s(29) };

        // Tab 5: Hotkeys
        let hk_reset_btn = BoxRc { l: mr - s(84), t: top + s(1), r: mr, b: top + s(25) };
        let hkt0 = h1_rc.b + s(6);
        let tog_hk_global = BoxRc { l: mx, t: hkt0, r: mr, b: hkt0 + s(32) };
        let tog_hk_safe = BoxRc { l: mx, t: tog_hk_global.b + s(2), r: mr, b: tog_hk_global.b + s(34) };
        let tog_hk_fs = BoxRc { l: mx, t: tog_hk_safe.b + s(2), r: mr, b: tog_hk_safe.b + s(24) };

        let hk_list_t = tog_hk_fs.b + s(8);
        let hk_avail = (h - hk_list_t - s(76)).max(s(220));
        let hk_rh = (hk_avail / 10).clamp(s(24), s(33));
        let hk_rg = s(2);
        let hk_hdr0_rc = BoxRc { l: mx, t: hk_list_t, r: mr, b: hk_list_t + s(16) };
        let g0_y = hk_hdr0_rc.b + s(3);
        let g0_end = g0_y + 7 * hk_rh + 6 * hk_rg;
        let hk_hdr1_rc = BoxRc { l: mx, t: g0_end + s(8), r: mr, b: g0_end + s(24) };
        let g1_y = hk_hdr1_rc.b + s(3);
        let hk_rows = std::array::from_fn(|i| {
            let rt = if i < 7 {
                g0_y + i as i32 * (hk_rh + hk_rg)
            } else {
                g1_y + (i - 7) as i32 * (hk_rh + hk_rg)
            };
            BoxRc { l: mx, t: rt, r: mr, b: rt + hk_rh }
        });

        // Tab 6: Updates & Backup
        let uy0 = h1_rc.b + s(12);
        let update_ver_rc = BoxRc { l: mx, t: uy0, r: mr - s(246), b: uy0 + s(24) };
        let update_status_rc = BoxRc { l: mx, t: update_ver_rc.b + s(2), r: mr - s(246), b: update_ver_rc.b + s(22) };
        let update_install_btn = BoxRc { l: mr - s(134), t: uy0 + s(7), r: mr, b: uy0 + s(37) };
        let update_check_btn = BoxRc { l: update_install_btn.l - s(8) - s(96), t: uy0 + s(7), r: update_install_btn.l - s(8), b: uy0 + s(37) };
        let update_prog_rc = BoxRc { l: mx, t: update_status_rc.b + s(10), r: mr, b: update_status_rc.b + s(16) };

        let info_t = update_prog_rc.b + s(14);
        let info_h = (h - info_t - s(188)).clamp(s(128), s(240));
        let update_info_box = BoxRc { l: mx, t: info_t, r: mr, b: info_t + info_h };
        let update_notes_rc = BoxRc { l: mx + s(14), t: info_t + s(12), r: mr - s(14), b: update_info_box.b - s(46) };
        let update_open_btn = BoxRc { l: mx + s(14), t: update_info_box.b - s(38), r: mx + s(230), b: update_info_box.b - s(10) };
        let update_hint_rc = BoxRc { l: mx, t: update_info_box.b + s(8), r: mr, b: update_info_box.b + s(26) };

        let backup_grp_rc = BoxRc { l: mx, t: update_hint_rc.b + s(16), r: mr, b: update_hint_rc.b + s(32) };
        let by = backup_grp_rc.b + s(8);
        let open_data_btn = BoxRc { l: mr - s(76), t: by, r: mr, b: by + s(30) };
        let import_btn = BoxRc { l: open_data_btn.l - s(6) - s(84), t: by, r: open_data_btn.l - s(6), b: by + s(30) };
        let export_btn = BoxRc { l: import_btn.l - s(6) - s(84), t: by, r: import_btn.l - s(6), b: by + s(30) };
        let backup_status_rc = BoxRc { l: mx, t: by + s(2), r: export_btn.l - s(10), b: by + s(36) };

        Self {
            dpi,
            header_h,
            body_t,
            main_r,
            insp_l,
            mx,
            mr,
            h1_rc,
            h1_note_rc,
            signal_btn,
            min_btn,
            max_btn,
            close_btn,
            tab_bar,
            tabs,
            insp_hdr_rc,
            insp_fps_rc,
            insp_preview_rc,
            insp_vu_l,
            insp_vu_r,
            insp_track_rc,
            insp_sub_rc,
            insp_ro,
            insp_status_widget,
            insp_status_bridge,
            insp_toast_rc,
            insp_drop_btn,
            rail_status_btn,
            rail_exit_btn,
            mode_strip,
            modes,
            mode_desc_rc,
            grp_beh_rc,
            tog_adaptive,
            adaptive_sub_rc,
            scene_preset_row,
            scene_preset_bar,
            scene_presets,
            tog_atmosphere,
            atmosphere_sub_rc,
            opacity_row,
            opacity_lbl_rc,
            slider_rect,
            pal_hint_rc,
            pals,
            joker_row,
            tog_joker,
            joker_desc_rc,
            joker_pack_btn,
            joker_reload_btn,
            dancer_row,
            tog_dancer,
            dancer_lib_lbl_rc,
            dancer_side_btn,
            dancer_pack_btn,
            dancer_add_btn,
            dancer_page_prev,
            dancer_page_lbl_rc,
            dancer_page_next,
            dancer_list_rows,
            dancer_status_rc,
            tog_lyrics,
            lyrics_desc_rc,
            tog_living_lyrics,
            offset_row,
            offset_box,
            offset_minus,
            offset_plus,
            offset_chips,
            lyrics_status_rc,
            lyrics_clear_cache_btn,
            tog_edge_subtitles,
            edge_sub_desc_rc,
            lyrics_preview_rc,
            lyrics_badge_rc,
            lyrics_retry_btn,
            form_grp_rc,
            form_row,
            form_desc_rc,
            forms_bar,
            forms,
            tog_dock,
            reset_island_btn,
            edge_int_lbl_rc,
            edge_int_slider,
            edge_h_lbl_rc,
            edge_h_slider,
            edge_presets_bar,
            edge_presets,
            edge_mon_box,
            src_grp_rc,
            source_presets_bar,
            source_presets,
            source_box,
            source_prev,
            source_next,
            tog_bridge,
            bridge_status_rc,
            bridge_ext_btn,
            win_grp_rc,
            tog_autohide,
            tog_min_restore,
            tog_topmost,
            tog_mini,
            tog_media,
            tog_media_ctrl,
            desk_fps_lbl,
            desk_fps_bar,
            desk_fps_btns,
            fs_fps_lbl,
            fs_fps_bar,
            fs_fps_btns,
            uiaccess_row,
            uiaccess_btn,
            hk_reset_btn,
            tog_hk_global,
            tog_hk_safe,
            tog_hk_fs,
            hk_hdr0_rc,
            hk_hdr1_rc,
            hk_rows,
            update_ver_rc,
            update_status_rc,
            update_check_btn,
            update_install_btn,
            update_prog_rc,
            update_info_box,
            update_notes_rc,
            update_open_btn,
            update_hint_rc,
            backup_grp_rc,
            export_btn,
            import_btn,
            open_data_btn,
            backup_status_rc,
        }
    }
}

fn build_fps_rects(bar: BoxRc, weights: &[i32; 4], dpi: i32) -> [BoxRc; 4] {
    let pad = scale(2, dpi);
    let inner_w = (bar.w() - pad * 2).max(4);
    let total_wt: i32 = weights.iter().sum();
    let mut cur_x = bar.l + pad;
    std::array::from_fn(|i| {
        let bw = if i == 3 {
            (bar.r - pad) - cur_x
        } else {
            (inner_w * weights[i]) / total_wt
        };
        let rc = BoxRc { l: cur_x, t: bar.t + pad, r: cur_x + bw.max(1), b: bar.b - pad };
        cur_x = rc.r;
        rc
    })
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
        let del_w = scale(54, dpi);
        let del_h = scale(22, dpi).min(rc.h() - scale(6, dpi)).max(scale(18, dpi));
        let del_t = rc.t + (rc.h() - del_h) / 2;
        let del_rc = BoxRc { l: rc.r - del_w, t: del_t, r: rc.r, b: del_t + del_h };
        let badge_w = scale(48, dpi);
        let badge_rc = BoxRc { l: del_rc.l - scale(6, dpi) - badge_w, t: del_t, r: del_rc.l - scale(6, dpi), b: del_t + del_h };
        let sel_rc = BoxRc { l: rc.l, t: rc.t, r: badge_rc.l - scale(6, dpi), b: rc.b };
        (sel_rc, badge_rc, Some(del_rc))
    } else {
        let badge_w = scale(62, dpi);
        let bh = scale(22, dpi).min(rc.h() - scale(6, dpi)).max(scale(18, dpi));
        let bt = rc.t + (rc.h() - bh) / 2;
        let badge_rc = BoxRc { l: rc.r - badge_w, t: bt, r: rc.r, b: bt + bh };
        let sel_rc = BoxRc { l: rc.l, t: rc.t, r: badge_rc.l - scale(6, dpi), b: rc.b };
        (sel_rc, badge_rc, None)
    }
}

pub(super) fn clamped_hero_page(page: usize, total: usize) -> (usize, usize) {
    let pages = total.div_ceil(HEROES_PER_PAGE).max(1);
    (page.min(pages - 1), pages)
}
