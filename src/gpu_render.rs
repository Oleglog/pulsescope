use crate::dsp::NUM_BANDS;
use crate::lyrics::LyricsWindow;
use crate::render::{gear_button_rect, mini_button_rect, FrameView};
use crate::theme::{lerp_rgb, shade_color, Palette, VizMode};
use std::f32::consts::PI;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use windows::core::{w, Interface, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1Geometry,
    ID2D1Layer, ID2D1RoundedRectangleGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_LINE_JOIN_ROUND, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0,
    D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};

#[inline]
fn color_f(rgb: (u8, u8, u8), a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb.0 as f32 / 255.0,
        g: rgb.1 as f32 / 255.0,
        b: rgb.2 as f32 / 255.0,
        a: a.clamp(0.0, 1.0),
    }
}

#[inline]
fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

pub struct OverlayText<'a> {
    pub media_title: Option<&'a str>,
    pub media_playing: bool,
    pub lyrics: Option<&'a LyricsWindow>,
    pub lyric_scroll: f32,
    pub stt_line: Option<&'a str>,
}

pub struct GpuRenderer {
    _d3d_device: ID3D11Device,
    _dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    d2d_factory: ID2D1Factory1,
    d2d_ctx: ID2D1DeviceContext,
    target_bmp: Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>,
    clip_geom: Option<ID2D1RoundedRectangleGeometry>,
    brush: ID2D1SolidColorBrush,
    round_stroke: ID2D1StrokeStyle,
    dwrite: IDWriteFactory,
    text_format: IDWriteTextFormat,
    lyrics_active_format: IDWriteTextFormat,
    lyrics_side_format: IDWriteTextFormat,
    stt_format: IDWriteTextFormat,
    width: i32,
    height: i32,
    dpi: i32,
}

impl GpuRenderer {
    pub fn new(hwnd_raw: *mut c_void, w: i32, h: i32, dpi: i32) -> Result<Self> {
        let w = w.max(1);
        let h = h.max(1);
        let scale_f = (dpi.max(72) as f32) / 96.0;

        unsafe {
            let feature_levels = [
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ];
            let mut d3d_device: Option<ID3D11Device> = None;
            let hw_res = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                None,
            );
            if hw_res.is_err() || d3d_device.is_none() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_device),
                    None,
                    None,
                )?;
            }
            let d3d_device = d3d_device.expect("D3D11 device created");
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let adapter = dxgi_device.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w as u32,
                Height: h as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: BOOL(0),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain = factory.CreateSwapChainForComposition(&dxgi_device, &desc, None)?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(HWND(hwnd_raw as isize), true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device: ID2D1Device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;

            let brush = d2d_ctx.CreateSolidColorBrush(&color_f((255, 255, 255), 1.0), None)?;
            let stroke_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            let round_stroke = d2d_factory.CreateStrokeStyle(&stroke_props, None)?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let text_format = dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.0 * scale_f,
                w!("ru-ru"),
            )?;
            text_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            text_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            text_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ellipsis = dwrite.CreateEllipsisTrimmingSign(&text_format)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            text_format.SetTrimming(&trimming, &ellipsis)?;

            let lyrics_active_format = dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                23.0 * scale_f,
                w!("ru-ru"),
            )?;
            lyrics_active_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            lyrics_active_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            lyrics_active_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let la_ellipsis = dwrite.CreateEllipsisTrimmingSign(&lyrics_active_format)?;
            lyrics_active_format.SetTrimming(&trimming, &la_ellipsis)?;

            let lyrics_side_format = dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                15.0 * scale_f,
                w!("ru-ru"),
            )?;
            lyrics_side_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            lyrics_side_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            lyrics_side_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let ls_ellipsis = dwrite.CreateEllipsisTrimmingSign(&lyrics_side_format)?;
            lyrics_side_format.SetTrimming(&trimming, &ls_ellipsis)?;

            let stt_format = dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                13.5 * scale_f,
                w!("ru-ru"),
            )?;
            stt_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            stt_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            stt_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let s_ellipsis = dwrite.CreateEllipsisTrimmingSign(&stt_format)?;
            stt_format.SetTrimming(&trimming, &s_ellipsis)?;

            let mut renderer = Self {
                _d3d_device: d3d_device,
                _dcomp_device: dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                swap_chain,
                d2d_factory,
                d2d_ctx,
                target_bmp: None,
                clip_geom: None,
                brush,
                round_stroke,
                dwrite,
                text_format,
                lyrics_active_format,
                lyrics_side_format,
                stt_format,
                width: w,
                height: h,
                dpi,
            };
            renderer.bind_surface(w, h)?;
            Ok(renderer)
        }
    }

    unsafe fn bind_surface(&mut self, w: i32, h: i32) -> Result<()> {
        let surface: IDXGISurface = self.swap_chain.GetBuffer(0)?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            colorContext: ManuallyDrop::new(None),
        };
        let bmp = self.d2d_ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
        self.d2d_ctx.SetTarget(&bmp);
        self.target_bmp = Some(bmp);

        let scale_f = (self.dpi.max(72) as f32) / 96.0;
        let radius = (18.0 * scale_f).min((w.min(h) as f32) * 0.45);
        let rrect = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w as f32,
                bottom: h as f32,
            },
            radiusX: radius,
            radiusY: radius,
        };
        self.clip_geom = Some(self.d2d_factory.CreateRoundedRectangleGeometry(&rrect)?);
        self.width = w;
        self.height = h;
        Ok(())
    }

    pub fn resize(&mut self, w: i32, h: i32) -> Result<()> {
        let w = w.max(1);
        let h = h.max(1);
        if w == self.width && h == self.height {
            return Ok(());
        }
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.target_bmp = None;
            self.swap_chain
                .ResizeBuffers(2, w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, 0)?;
            self.bind_surface(w, h)
        }
    }

    pub fn render_and_present(
        &mut self,
        view: &FrameView<'_>,
        win_alpha: f32,
        overlay: &OverlayText<'_>,
    ) -> bool {
        let w = self.width as f32;
        let h = self.height as f32;
        let scale_f = (view.dpi.max(72) as f32) / 96.0;
        let pal = view.palette.colors_with_custom(view.custom_colors);
        let radius = (18.0 * scale_f).min(w.min(h) * 0.45);

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            let layer_res: Result<ID2D1Layer> = self.d2d_ctx.CreateLayer(None);
            let pushed_layer = if let (Ok(layer), Some(geom)) = (layer_res, self.clip_geom.as_ref()) {
                let mask: Option<ID2D1Geometry> = geom.cast().ok();
                let mut params = D2D1_LAYER_PARAMETERS {
                    contentBounds: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: w,
                        bottom: h,
                    },
                    geometricMask: ManuallyDrop::new(mask),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: win_alpha.clamp(0.0, 1.0),
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                self.d2d_ctx.PushLayer(&params, &layer);
                ManuallyDrop::drop(&mut params.geometricMask);
                true
            } else {
                false
            };

            self.draw_ambient_glow(w, h, pal, view.bass, view.phase);

            match view.mode {
                VizMode::Bars => self.draw_bars(w, h, view, scale_f),
                VizMode::Mirror => self.draw_mirror(w, h, view, scale_f, pal),
                VizMode::Radial => self.draw_radial(w, h, view, scale_f, pal),
                VizMode::Particles => self.draw_particles(w, h, view, scale_f),
            }

            if let Some(text) = overlay.media_title {
                if !text.is_empty() {
                    self.draw_media_title(w, view, scale_f, pal, text, overlay.media_playing);
                }
            }

            if let Some(lyrics) = overlay.lyrics {
                self.draw_dynamic_lyrics(w, h, scale_f, pal, lyrics, overlay.lyric_scroll);
            }

            self.draw_stt_line(w, h, scale_f, pal, overlay.stt_line);

            self.draw_hover_controls(view, scale_f, pal);

            // Crisp 18px outer border
            self.brush.SetColor(&color_f(pal.border, 0.85));
            let border_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.75,
                    top: 0.75,
                    right: w - 0.75,
                    bottom: h - 0.75,
                },
                radiusX: (radius - 0.5).max(1.0),
                radiusY: (radius - 0.5).max(1.0),
            };
            self.d2d_ctx
                .DrawRoundedRectangle(&border_rr, &self.brush, 1.1, None);

            if pushed_layer {
                self.d2d_ctx.PopLayer();
            }

            if self.d2d_ctx.EndDraw(None, None).is_err() {
                return false;
            }
            self.swap_chain.Present(1, 0).is_ok()
        }
    }

    unsafe fn draw_ambient_glow(&self, w: f32, h: f32, pal: Palette, bass: f32, phase: f32) {
        self.brush.SetColor(&color_f(pal.bg, 1.0));
        self.d2d_ctx.FillRectangle(
            &D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w,
                bottom: h,
            },
            &self.brush,
        );

        let cx = w * (0.5 + 0.09 * (phase * 0.35).sin());
        let cy = h * 0.72;
        let max_r = (w * 0.64).max(100.0);
        let strength = (0.16 + bass * 0.28).clamp(0.0, 0.46);
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color_f(pal.glow, strength),
            },
            D2D1_GRADIENT_STOP {
                position: 0.55,
                color: color_f(pal.glow, strength * 0.28),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color_f(pal.glow, 0.0),
            },
        ];
        if let Ok(stop_col) = self.d2d_ctx.CreateGradientStopCollection(
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: D2D_POINT_2F { x: cx, y: cy },
                gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                radiusX: max_r,
                radiusY: max_r * 0.85,
            };
            if let Ok(rg) = self.d2d_ctx.CreateRadialGradientBrush(&props, None, &stop_col) {
                self.d2d_ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: w,
                        bottom: h,
                    },
                    &rg,
                );
            }
        }
    }

    unsafe fn draw_bars(&self, w: f32, h: f32, view: &FrameView<'_>, scale_f: f32) {
        let compact = h < 150.0 * scale_f;
        let pad_x = if compact { 14.0 } else { 22.0 } * scale_f;
        let pad_top = if compact { 30.0 } else { 44.0 } * scale_f;
        let pad_bottom = if compact { 14.0 } else { 28.0 } * scale_f;
        let area_w = (w - pad_x * 2.0).max(20.0);
        let area_h = (h - pad_top - pad_bottom).max(20.0);
        let base_y = h - pad_bottom;

        let slot_w = area_w / NUM_BANDS as f32;
        let gap = (slot_w * 0.28).max(1.2);
        let bar_w = (slot_w - gap).max(2.0);
        let hw = bar_w * 0.5;
        let radius = hw.min(5.0 * scale_f).max(1.2);
        let cap_h = (3.0 * scale_f).max(2.0);
        let refl_max = 18.0 * scale_f;

        for b in 0..NUM_BANDS {
            let t = b as f32 / (NUM_BANDS - 1) as f32;
            let base_col = view.palette.sample_base_color(view.custom_colors, t, view.phase);
            let cx = pad_x + (b as f32 + 0.5) * slot_w;
            let bar_h = (view.bands[b] * area_h).max(4.0 * scale_f);
            let y_top = base_y - bar_h;
            let left = cx - hw;
            let right = cx + hw;

            let bot_col = shade_color(base_col, 0.22);
            let top_col = shade_color(base_col, 0.94);
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_f(top_col, 1.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_f(bot_col, 1.0),
                },
            ];
            let bar_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left,
                    top: y_top,
                    right,
                    bottom: base_y,
                },
                radiusX: radius,
                radiusY: radius,
            };
            if let Ok(sc) = self.d2d_ctx.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                let lp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x: cx, y: y_top },
                    endPoint: D2D_POINT_2F { x: cx, y: base_y },
                };
                if let Ok(lg) = self.d2d_ctx.CreateLinearGradientBrush(&lp, None, &sc) {
                    self.d2d_ctx.FillRoundedRectangle(&bar_rr, &lg);
                }
            } else {
                self.brush.SetColor(&color_f(top_col, 1.0));
                self.d2d_ctx.FillRoundedRectangle(&bar_rr, &self.brush);
            }

            if !compact {
                let refl_h = (bar_h * 0.28).min(refl_max);
                let refl_col = shade_color(base_col, 0.28);
                let r_stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color_f(refl_col, 0.24),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color_f(refl_col, 0.0),
                    },
                ];
                if let Ok(rsc) = self.d2d_ctx.CreateGradientStopCollection(
                    &r_stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) {
                    let rlp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: D2D_POINT_2F { x: cx, y: base_y },
                        endPoint: D2D_POINT_2F {
                            x: cx,
                            y: base_y + refl_h,
                        },
                    };
                    if let Ok(rlg) = self.d2d_ctx.CreateLinearGradientBrush(&rlp, None, &rsc) {
                        self.d2d_ctx.FillRectangle(
                            &D2D_RECT_F {
                                left,
                                top: base_y + 1.0,
                                right,
                                bottom: base_y + refl_h,
                            },
                            &rlg,
                        );
                    }
                }
            }

            let peak_y =
                (base_y - view.peaks[b] * area_h - cap_h - 3.0 * scale_f).max(pad_top - cap_h);
            if view.peaks[b] > 0.06 && peak_y + cap_h < y_top + 0.5 {
                let peak_col = shade_color(base_col, 0.96);
                let cr = (cap_h * 0.5).max(1.0);
                let glow_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: left - 1.5,
                        top: peak_y - 1.5,
                        right: right + 1.5,
                        bottom: peak_y + cap_h + 1.5,
                    },
                    radiusX: cr + 1.5,
                    radiusY: cr + 1.5,
                };
                self.brush.SetColor(&color_f(peak_col, 0.24));
                self.d2d_ctx.FillRoundedRectangle(&glow_rr, &self.brush);

                let cap_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top: peak_y,
                        right,
                        bottom: peak_y + cap_h,
                    },
                    radiusX: cr,
                    radiusY: cr,
                };
                self.brush.SetColor(&color_f(peak_col, 0.95));
                self.d2d_ctx.FillRoundedRectangle(&cap_rr, &self.brush);
            }
        }
    }

    unsafe fn draw_mirror(
        &self,
        w: f32,
        h: f32,
        view: &FrameView<'_>,
        scale_f: f32,
        pal: Palette,
    ) {
        let compact = h < 150.0 * scale_f;
        let pad_x = if compact { 14.0 } else { 22.0 } * scale_f;
        let pad_y = if compact { 24.0 } else { 38.0 } * scale_f;
        let center_y = h * if compact { 0.58 } else { 0.54 };
        let half_h = (h * 0.5 - pad_y).max(16.0);
        let area_w = (w - pad_x * 2.0).max(20.0);

        let mut sym = [0.0f32; NUM_BANDS];
        for (i, slot) in sym.iter_mut().enumerate() {
            let src = if i < NUM_BANDS / 2 {
                NUM_BANDS / 2 - 1 - i
            } else {
                i - NUM_BANDS / 2
            };
            *slot = view.bands[src.min(NUM_BANDS - 1)];
        }

        let steps = 96usize;
        let mut xs = [0.0f32; 97];
        let mut spans = [0.0f32; 97];
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let fidx = t * (NUM_BANDS - 1) as f32;
            let i1 = fidx.floor() as usize;
            let frac = fidx - i1 as f32;
            let i0 = i1.saturating_sub(1);
            let i2 = (i1 + 1).min(NUM_BANDS - 1);
            let i3 = (i1 + 2).min(NUM_BANDS - 1);
            let amp = catmull_rom(sym[i0], sym[i1], sym[i2], sym[i3], frac).clamp(0.02, 1.0);
            xs[i] = pad_x + t * area_w;
            spans[i] = (amp * half_h).max(2.5 * scale_f);
        }

        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color_f(view.palette.sample_base_color(view.custom_colors, 0.0, view.phase), 0.72),
            },
            D2D1_GRADIENT_STOP {
                position: 0.5,
                color: color_f(view.palette.sample_base_color(view.custom_colors, 0.5, view.phase), 0.72),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color_f(view.palette.sample_base_color(view.custom_colors, 1.0, view.phase), 0.72),
            },
        ];

        if let Ok(path) = self.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: xs[0],
                        y: center_y - spans[0],
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                for i in 1..=steps {
                    let mid_x = (xs[i - 1] + xs[i]) * 0.5;
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: mid_x,
                            y: center_y - spans[i - 1],
                        },
                        point2: D2D_POINT_2F {
                            x: mid_x,
                            y: center_y - spans[i],
                        },
                        point3: D2D_POINT_2F {
                            x: xs[i],
                            y: center_y - spans[i],
                        },
                    });
                }
                for i in (0..=steps).rev() {
                    sink.AddLine(D2D_POINT_2F {
                        x: xs[i],
                        y: center_y + spans[i],
                    });
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();

                if let Ok(sc) = self.d2d_ctx.CreateGradientStopCollection(
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) {
                    let lp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: D2D_POINT_2F { x: pad_x, y: center_y },
                        endPoint: D2D_POINT_2F {
                            x: pad_x + area_w,
                            y: center_y,
                        },
                    };
                    if let Ok(lg) = self.d2d_ctx.CreateLinearGradientBrush(&lp, None, &sc) {
                        self.d2d_ctx.FillGeometry(&path, &lg, None);
                        self.d2d_ctx
                            .DrawGeometry(&path, &lg, 2.2 * scale_f, Some(&self.round_stroke));
                    }
                }
            }
        }

        self.brush.SetColor(&color_f(pal.border, 0.45));
        self.d2d_ctx.DrawLine(
            D2D_POINT_2F {
                x: pad_x,
                y: center_y,
            },
            D2D_POINT_2F {
                x: pad_x + area_w,
                y: center_y,
            },
            &self.brush,
            1.0,
            None,
        );
    }

    unsafe fn draw_radial(
        &self,
        w: f32,
        h: f32,
        view: &FrameView<'_>,
        scale_f: f32,
        pal: Palette,
    ) {
        let cx = w * 0.5;
        let cy = h * 0.54;
        let min_dim = w.min(h);
        let base_r = min_dim * 0.22 + view.bass * 10.0 * scale_f;
        let max_len = min_dim * 0.22;

        for ring in view.fx.rings_slice() {
            if ring.alpha <= 0.01 {
                continue;
            }
            let rr = base_r + ring.radius * min_dim * 0.34;
            self.brush.SetColor(&color_f(pal.accent, ring.alpha * 0.55));
            self.d2d_ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: rr,
                    radiusY: rr,
                },
                &self.brush,
                2.2 * scale_f,
                None,
            );
        }

        self.brush
            .SetColor(&color_f(pal.glow, 0.16 + view.bass * 0.18));
        self.d2d_ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: base_r,
                radiusY: base_r,
            },
            &self.brush,
            8.0 * scale_f,
            None,
        );
        self.brush.SetColor(&color_f(pal.accent, 0.8));
        self.d2d_ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: base_r,
                radiusY: base_r,
            },
            &self.brush,
            1.8 * scale_f,
            None,
        );

        let stroke_w = (3.4 * scale_f).max(2.2);
        for (b, &amp) in view.bands.iter().enumerate() {
            let t = b as f32 / (NUM_BANDS - 1) as f32;
            let base_col = view.palette.sample_base_color(view.custom_colors, t, view.phase);
            let col = shade_color(base_col, 0.85);
            let angle = t * 2.0 * PI - PI * 0.5 + view.phase * 0.08;
            let dx = angle.cos();
            let dy = angle.sin();
            let r0 = base_r + 3.0 * scale_f;
            let r1 = r0 + (amp * max_len).max(4.0 * scale_f);
            let p0 = D2D_POINT_2F {
                x: cx + dx * r0,
                y: cy + dy * r0,
            };
            let p1 = D2D_POINT_2F {
                x: cx + dx * r1,
                y: cy + dy * r1,
            };

            self.brush.SetColor(&color_f(col, 0.22));
            self.d2d_ctx
                .DrawLine(p0, p1, &self.brush, stroke_w * 2.2, Some(&self.round_stroke));
            self.brush.SetColor(&color_f(col, 0.96));
            self.d2d_ctx
                .DrawLine(p0, p1, &self.brush, stroke_w, Some(&self.round_stroke));
        }
    }

    unsafe fn draw_particles(&self, w: f32, h: f32, view: &FrameView<'_>, scale_f: f32) {
        let base_y = h * 0.86;
        let amp_h = h * 0.28;
        let steps = 64usize;

        if let Ok(path) = self.d2d_factory.CreatePathGeometry() {
            if let Ok(sink) = path.Open() {
                for i in 0..=steps {
                    let t = i as f32 / steps as f32;
                    let fidx = t * (NUM_BANDS - 1) as f32;
                    let i0 = fidx.floor() as usize;
                    let i1 = (i0 + 1).min(NUM_BANDS - 1);
                    let frac = fidx - i0 as f32;
                    let a = view.bands[i0] * (1.0 - frac) + view.bands[i1] * frac;
                    let pt = D2D_POINT_2F {
                        x: t * w,
                        y: base_y - a * amp_h,
                    };
                    if i == 0 {
                        sink.BeginFigure(pt, D2D1_FIGURE_BEGIN_HOLLOW);
                    } else {
                        sink.AddLine(pt);
                    }
                }
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();

                let c = view.palette.sample_base_color(view.custom_colors, 0.5, view.phase);
                self.brush.SetColor(&color_f(c, 0.22));
                self.d2d_ctx
                    .DrawGeometry(&path, &self.brush, 6.0 * scale_f, Some(&self.round_stroke));
                self.brush.SetColor(&color_f(c, 0.78));
                self.d2d_ctx
                    .DrawGeometry(&path, &self.brush, 1.8 * scale_f, Some(&self.round_stroke));
            }
        }

        for p in view.fx.particles_slice() {
            let px = p.x * w;
            let py = p.y * h;
            let r = (p.size * (0.9 + view.bass * 1.15)) * scale_f;
            let col = view
                .palette
                .sample_base_color(view.custom_colors, p.hue_t, view.phase);
            let brightness = (p.alpha * (0.65 + view.bass * 0.85)).clamp(0.15, 1.0);

            self.brush.SetColor(&color_f(col, brightness * 0.26));
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: px, y: py },
                    radiusX: r * 2.2,
                    radiusY: r * 2.2,
                },
                &self.brush,
            );
            self.brush.SetColor(&color_f(col, brightness * 0.75));
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: px, y: py },
                    radiusX: r,
                    radiusY: r,
                },
                &self.brush,
            );
            self.brush.SetColor(&color_f((255, 255, 255), brightness * 0.45));
            self.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: px, y: py },
                    radiusX: r * 0.45,
                    radiusY: r * 0.45,
                },
                &self.brush,
            );
        }
    }

    unsafe fn draw_media_title(
        &self,
        w: f32,
        view: &FrameView<'_>,
        scale_f: f32,
        pal: Palette,
        text: &str,
        playing: bool,
    ) {
        let (mini_left, _, _, _) = mini_button_rect(w as i32, view.dpi, view.hover_anim);
        let right_edge = (mini_left as f32 - 8.0 * scale_f).min(w - 14.0 * scale_f);
        let dot_r = (4.0 * scale_f).max(3.0);
        let dot_x = 18.0 * scale_f;
        let dot_y = 21.0 * scale_f;

        self.brush
            .SetColor(&color_f(if playing { pal.accent } else { pal.muted }, 1.0));
        self.d2d_ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: dot_x, y: dot_y },
                radiusX: dot_r,
                radiusY: dot_r,
            },
            &self.brush,
        );

        let wide: Vec<u16> = text.encode_utf16().collect();
        self.brush.SetColor(&color_f(pal.text, 1.0));
        self.d2d_ctx.DrawText(
            &wide,
            &self.text_format,
            &D2D_RECT_F {
                left: 28.0 * scale_f,
                top: 9.0 * scale_f,
                right: right_edge.max(60.0 * scale_f),
                bottom: 33.0 * scale_f,
            },
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_karaoke_line(
        &self,
        text: &str,
        format: &IDWriteTextFormat,
        pad_x: f32,
        max_w: f32,
        center_y: f32,
        box_h: f32,
        progress: f32,
        enter: f32,
        scale_f: f32,
        pal: Palette,
    ) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = self.dwrite.CreateTextLayout(&wide, format, max_w, box_h) else {
            return;
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let _ = layout.GetMetrics(&mut metrics);

        let origin = D2D_POINT_2F {
            x: pad_x,
            y: center_y - box_h * 0.5,
        };
        let text_left = (pad_x + metrics.left).max(pad_x);
        let text_w = metrics.width.min(max_w).max(1.0);
        let p = progress.clamp(0.0, 1.0);
        let s_off = 1.5 * scale_f;

        // Subtle drop shadow for legibility over visualizer bars
        self.brush.SetColor(&color_f(pal.bg, 0.55));
        self.d2d_ctx.DrawTextLayout(
            D2D_POINT_2F {
                x: origin.x + s_off,
                y: origin.y + s_off,
            },
            &layout,
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );

        // Pass 1: dimmed un-sung base text
        self.brush
            .SetColor(&color_f(pal.text, (0.28 * enter.max(0.45)).clamp(0.0, 1.0)));
        self.d2d_ctx
            .DrawTextLayout(origin, &layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);

        // Pass 2 & 3: soft-feathered glow + crisp bright left-to-right sweep
        if p > 0.001 {
            let feather = (36.0 * scale_f).min(text_w * 0.24).max(12.0 * scale_f);
            let clear_x = text_left + (text_w + feather) * p;
            let solid_x = clear_x - feather;
            let lp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: solid_x,
                    y: center_y,
                },
                endPoint: D2D_POINT_2F {
                    x: clear_x,
                    y: center_y,
                },
            };

            let glow_col = lerp_rgb(pal.text, pal.accent, 0.45);
            let glow_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_f(glow_col, (0.14 * enter).clamp(0.0, 1.0)),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_f(glow_col, 0.0),
                },
            ];
            if let Ok(sc) = self.d2d_ctx.CreateGradientStopCollection(
                &glow_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                if let Ok(glow_brush) = self.d2d_ctx.CreateLinearGradientBrush(&lp, None, &sc) {
                    let ox = 1.3 * scale_f;
                    let oy = 1.0 * scale_f;
                    for (dx, dy) in [(-ox, -oy), (ox, -oy), (-ox, oy), (ox, oy)] {
                        self.d2d_ctx.DrawTextLayout(
                            D2D_POINT_2F {
                                x: origin.x + dx,
                                y: origin.y + dy,
                            },
                            &layout,
                            &glow_brush,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        );
                    }
                }
            }

            let lit_col = lerp_rgb(pal.text, (255, 255, 255), 0.35);
            let lit_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: color_f(lit_col, (0.72 + 0.28 * enter).clamp(0.0, 1.0)),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: color_f(pal.text, 0.0),
                },
            ];
            if let Ok(sc) = self.d2d_ctx.CreateGradientStopCollection(
                &lit_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                if let Ok(lit_brush) = self.d2d_ctx.CreateLinearGradientBrush(&lp, None, &sc) {
                    self.d2d_ctx.DrawTextLayout(
                        origin,
                        &layout,
                        &lit_brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                }
            }
        }
    }

    unsafe fn draw_dynamic_lyrics(
        &self,
        w: f32,
        h: f32,
        scale_f: f32,
        pal: Palette,
        lyrics: &LyricsWindow,
        scroll: f32,
    ) {
        if (lyrics.current.trim().is_empty() && lyrics.next.trim().is_empty())
            || h < 100.0 * scale_f
        {
            return;
        }
        let pad_x = 22.0 * scale_f;
        let max_r = (w - pad_x).max(pad_x + 20.0);
        let max_w = (max_r - pad_x).max(20.0);
        let stage_top = 38.0 * scale_f;
        let compact = h < 165.0 * scale_f;
        let stage_h = if compact {
            34.0 * scale_f
        } else {
            (h * 0.44).clamp(84.0 * scale_f, 134.0 * scale_f)
        };
        let stage_rect = D2D_RECT_F {
            left: 0.0,
            top: stage_top,
            right: w,
            bottom: (stage_top + stage_h).min(h - 10.0 * scale_f),
        };

        self.d2d_ctx
            .PushAxisAlignedClip(&stage_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        if compact {
            let cur = lyrics.current.trim();
            if !cur.is_empty() {
                let box_h = (stage_rect.bottom - stage_rect.top).max(20.0 * scale_f);
                let cy = (stage_rect.top + stage_rect.bottom) * 0.5;
                self.draw_karaoke_line(
                    cur,
                    &self.lyrics_side_format,
                    pad_x,
                    max_w,
                    cy,
                    box_h,
                    lyrics.progress,
                    1.0,
                    scale_f,
                    pal,
                );
            } else {
                let next = lyrics.next.trim();
                let wide: Vec<u16> = next.encode_utf16().collect();
                self.brush.SetColor(&color_f(pal.text, 0.36));
                self.d2d_ctx.DrawText(
                    &wide,
                    &self.lyrics_side_format,
                    &D2D_RECT_F {
                        left: pad_x,
                        top: stage_rect.top,
                        right: max_r,
                        bottom: stage_rect.bottom,
                    },
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        } else {
            let sc = scroll.clamp(0.0, 1.0);
            let enter = 1.0 - sc;
            let center_y = stage_top + stage_h * 0.48;
            let line_gap = (31.0 * scale_f).min(stage_h * 0.34);
            let shift = sc * line_gap;

            // Previous line drifting upward and fading
            let prev = lyrics.prev.trim();
            if !prev.is_empty() {
                let wide: Vec<u16> = prev.encode_utf16().collect();
                let py = center_y - line_gap + shift;
                let a = (0.28 * (1.0 - sc * 0.45)).clamp(0.0, 1.0);
                self.brush.SetColor(&color_f(pal.text, a));
                self.d2d_ctx.DrawText(
                    &wide,
                    &self.lyrics_side_format,
                    &D2D_RECT_F {
                        left: pad_x,
                        top: py - 12.0 * scale_f,
                        right: max_r,
                        bottom: py + 12.0 * scale_f,
                    },
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Active line with Liner-style feathered left-to-right karaoke fill + soft glow
            let cur = lyrics.current.trim();
            if !cur.is_empty() {
                let cy = center_y + shift - 1.5 * scale_f * enter;
                let box_h = 34.0 * scale_f;
                self.draw_karaoke_line(
                    cur,
                    &self.lyrics_active_format,
                    pad_x,
                    max_w,
                    cy,
                    box_h,
                    lyrics.progress,
                    enter,
                    scale_f,
                    pal,
                );
            }

            // Upcoming line rising gently underneath
            let next = lyrics.next.trim();
            if !next.is_empty() {
                let wide: Vec<u16> = next.encode_utf16().collect();
                let ny = center_y + line_gap + shift;
                let a = (0.30 * enter).clamp(0.0, 1.0);
                self.brush.SetColor(&color_f(pal.text, a));
                self.d2d_ctx.DrawText(
                    &wide,
                    &self.lyrics_side_format,
                    &D2D_RECT_F {
                        left: pad_x,
                        top: ny - 12.0 * scale_f,
                        right: max_r,
                        bottom: ny + 12.0 * scale_f,
                    },
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        self.d2d_ctx.PopAxisAlignedClip();
    }

    unsafe fn draw_stt_line(
        &self,
        w: f32,
        h: f32,
        scale_f: f32,
        pal: Palette,
        stt_line: Option<&str>,
    ) {
        let Some(stt) = stt_line.map(str::trim).filter(|s| !s.is_empty()) else {
            return;
        };
        if h < 120.0 * scale_f {
            return;
        }

        let band_h = 36.0 * scale_f;
        let top_y = (h - band_h).max(0.0);

        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color_f(pal.bg, 0.0),
            },
            D2D1_GRADIENT_STOP {
                position: 0.45,
                color: color_f(pal.bg, 0.72),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color_f(pal.bg, 0.90),
            },
        ];
        if let Ok(sc) = self.d2d_ctx.CreateGradientStopCollection(
            &stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
            let lp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F { x: 0.0, y: top_y },
                endPoint: D2D_POINT_2F { x: 0.0, y: h },
            };
            if let Ok(lg) = self.d2d_ctx.CreateLinearGradientBrush(&lp, None, &sc) {
                self.d2d_ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: top_y,
                        right: w,
                        bottom: h,
                    },
                    &lg,
                );
            }
        }

        let pad_x = 18.0 * scale_f;
        let line_h = 22.0 * scale_f;
        let bottom_pad = 8.0 * scale_f;
        let wide: Vec<u16> = stt.encode_utf16().collect();
        let y1 = h - bottom_pad;
        let y0 = y1 - line_h;
        let col = lerp_rgb(pal.text, pal.accent, 0.35);
        self.brush.SetColor(&color_f(col, 0.96));
        self.d2d_ctx.DrawText(
            &wide,
            &self.stt_format,
            &D2D_RECT_F {
                left: pad_x,
                top: y0,
                right: (w - pad_x).max(pad_x + 20.0),
                bottom: y1,
            },
            &self.brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }

    unsafe fn draw_hover_button_bg(
        &self,
        rc: (i32, i32, i32, i32),
        hovered: bool,
        anim: f32,
        pal: Palette,
        scale_f: f32,
    ) -> (f32, f32, (u8, u8, u8)) {
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rc.0 as f32,
                top: rc.1 as f32,
                right: rc.2 as f32,
                bottom: rc.3 as f32,
            },
            radiusX: 8.0 * scale_f,
            radiusY: 8.0 * scale_f,
        };
        let fill = if hovered { (56, 62, 80) } else { (26, 30, 42) };
        let border = if hovered { pal.accent } else { pal.border };
        let icon = if hovered { (255, 255, 255) } else { pal.text };

        self.brush
            .SetColor(&color_f(fill, if hovered { 0.94 } else { 0.84 } * anim));
        self.d2d_ctx.FillRoundedRectangle(&rr, &self.brush);
        self.brush.SetColor(&color_f(border, 0.9 * anim));
        self.d2d_ctx.DrawRoundedRectangle(&rr, &self.brush, 1.0, None);

        (
            (rc.0 + rc.2) as f32 * 0.5,
            (rc.1 + rc.3) as f32 * 0.5,
            icon,
        )
    }

    unsafe fn draw_hover_controls(&self, view: &FrameView<'_>, scale_f: f32, pal: Palette) {
        let anim = view.hover_anim.clamp(0.0, 1.0);
        if anim <= 0.02 {
            return;
        }

        // Settings gear icon
        let gr = gear_button_rect(self.width, view.dpi, anim);
        let (gcx, gcy, gcol) =
            self.draw_hover_button_bg(gr, view.gear_hovered, anim, pal, scale_f);
        self.brush.SetColor(&color_f(gcol, 0.95 * anim));
        self.d2d_ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: gcx, y: gcy },
                radiusX: 4.5 * scale_f,
                radiusY: 4.5 * scale_f,
            },
            &self.brush,
            2.1 * scale_f,
            None,
        );
        for i in 0..8 {
            let ang = i as f32 * PI * 0.25;
            let (dx, dy) = (ang.cos(), ang.sin());
            self.d2d_ctx.DrawLine(
                D2D_POINT_2F {
                    x: gcx + dx * 4.8 * scale_f,
                    y: gcy + dy * 4.8 * scale_f,
                },
                D2D_POINT_2F {
                    x: gcx + dx * 7.0 * scale_f,
                    y: gcy + dy * 7.0 * scale_f,
                },
                &self.brush,
                1.8 * scale_f,
                Some(&self.round_stroke),
            );
        }

        // Mini-mode icon
        let mr = mini_button_rect(self.width, view.dpi, anim);
        let (mcx, mcy, mcol) =
            self.draw_hover_button_bg(mr, view.mini_hovered, anim, pal, scale_f);
        self.brush.SetColor(&color_f(mcol, 0.92 * anim));
        self.d2d_ctx.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: mcx - 6.0 * scale_f,
                    top: mcy - 4.5 * scale_f,
                    right: mcx + 6.0 * scale_f,
                    bottom: mcy + 4.5 * scale_f,
                },
                radiusX: 1.8 * scale_f,
                radiusY: 1.8 * scale_f,
            },
            &self.brush,
            1.3 * scale_f,
            None,
        );
        let pip_x = if view.mini_mode {
            mcx - 2.0 * scale_f
        } else {
            mcx + 2.2 * scale_f
        };
        let pip_y = if view.mini_mode {
            mcy - 1.0 * scale_f
        } else {
            mcy + 1.2 * scale_f
        };
        self.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: pip_x - 2.0 * scale_f,
                    top: pip_y - 1.6 * scale_f,
                    right: pip_x + 2.0 * scale_f,
                    bottom: pip_y + 1.6 * scale_f,
                },
                radiusX: 0.8 * scale_f,
                radiusY: 0.8 * scale_f,
            },
            &self.brush,
        );
    }
}
