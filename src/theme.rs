#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VizMode {
    Bars,
    Mirror,
    Radial,
}

impl VizMode {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Mirror,
            Self::Mirror => Self::Radial,
            Self::Radial => Self::Bars,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Bars => "Спектр",
            Self::Mirror => "Волна",
            Self::Radial => "Пульс",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind {
    Aurora,
    Cyberpunk,
    Solar,
    Ocean,
    Prism,
}

impl PaletteKind {
    pub fn next(self) -> Self {
        match self {
            Self::Aurora => Self::Cyberpunk,
            Self::Cyberpunk => Self::Solar,
            Self::Solar => Self::Ocean,
            Self::Ocean => Self::Prism,
            Self::Prism => Self::Aurora,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Aurora => "Аврора",
            Self::Cyberpunk => "Киберпанк",
            Self::Solar => "Солнце",
            Self::Ocean => "Океан",
            Self::Prism => "Радуга",
        }
    }

    pub fn colors(self) -> Palette {
        match self {
            Self::Aurora => Palette {
                bg: (11, 14, 22),
                border: (44, 58, 82),
                text: (238, 244, 255),
                muted: (136, 152, 180),
                glow: (46, 168, 224),
                accent: (96, 205, 255),
                stop_a: (124, 58, 237),
                stop_b: (56, 189, 248),
                stop_c: (52, 211, 153),
            },
            Self::Cyberpunk => Palette {
                bg: (16, 11, 22),
                border: (76, 44, 92),
                text: (252, 238, 255),
                muted: (172, 138, 184),
                glow: (236, 72, 153),
                accent: (244, 114, 182),
                stop_a: (244, 63, 144),
                stop_b: (168, 85, 247),
                stop_c: (56, 189, 248),
            },
            Self::Solar => Palette {
                bg: (20, 13, 12),
                border: (82, 48, 40),
                text: (255, 244, 234),
                muted: (178, 140, 126),
                glow: (249, 115, 22),
                accent: (251, 146, 60),
                stop_a: (239, 68, 68),
                stop_b: (249, 115, 22),
                stop_c: (253, 224, 71),
            },
            Self::Ocean => Palette {
                bg: (10, 16, 26),
                border: (36, 62, 92),
                text: (234, 246, 255),
                muted: (122, 154, 186),
                glow: (14, 165, 233),
                accent: (56, 189, 248),
                stop_a: (37, 99, 235),
                stop_b: (14, 165, 233),
                stop_c: (94, 234, 212),
            },
            Self::Prism => Palette {
                bg: (13, 13, 19),
                border: (62, 62, 84),
                text: (244, 244, 250),
                muted: (152, 152, 174),
                glow: (148, 120, 255),
                accent: (167, 139, 250),
                stop_a: (255, 90, 140),
                stop_b: (90, 210, 255),
                stop_c: (120, 255, 170),
            },
        }
    }

    /// Samples a color across horizontal position `t` (0..=1), vertical brightness `v` (0..=1),
    /// and animation `phase`.
    pub fn sample_color(self, t: f32, v: f32, phase: f32) -> (u8, u8, u8) {
        let base = if self == Self::Prism {
            let hue = (t * 0.85 + phase * 0.08).rem_euclid(1.0) * 360.0;
            hsv_to_rgb(hue, 0.78, 0.98)
        } else {
            let pal = self.colors();
            let k = t.clamp(0.0, 1.0);
            if k < 0.5 {
                lerp_rgb(pal.stop_a, pal.stop_b, k * 2.0)
            } else {
                lerp_rgb(pal.stop_b, pal.stop_c, (k - 0.5) * 2.0)
            }
        };

        // Deepen base slightly and add luminous highlight near tips
        let vk = v.clamp(0.0, 1.0);
        let dark_base = lerp_rgb((18, 22, 32), base, 0.62 + vk * 0.38);
        if vk > 0.65 {
            lerp_rgb(dark_base, (255, 255, 255), (vk - 0.65) * 0.55)
        } else {
            dark_base
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub glow: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    pub stop_a: (u8, u8, u8),
    pub stop_b: (u8, u8, u8),
    pub stop_c: (u8, u8, u8),
}

pub const fn rgb(c: (u8, u8, u8)) -> u32 {
    (c.0 as u32) | ((c.1 as u32) << 8) | ((c.2 as u32) << 16)
}

pub fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let k = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * k).round() as u8 };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r + m) * 255.0).round() as u8,
        ((g + m) * 255.0).round() as u8,
        ((b + m) * 255.0).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_palettes_cycle() {
        assert_eq!(VizMode::Bars.next(), VizMode::Mirror);
        assert_eq!(VizMode::Mirror.next(), VizMode::Radial);
        assert_eq!(VizMode::Radial.next(), VizMode::Bars);

        assert_eq!(PaletteKind::Aurora.next(), PaletteKind::Cyberpunk);
        assert_eq!(PaletteKind::Prism.next(), PaletteKind::Aurora);
    }

    #[test]
    fn sample_color_changes_across_position_and_height() {
        let a = PaletteKind::Aurora.sample_color(0.0, 0.1, 0.0);
        let b = PaletteKind::Aurora.sample_color(1.0, 0.9, 0.0);
        assert_ne!(a, b);

        let p0 = PaletteKind::Prism.sample_color(0.2, 0.6, 0.0);
        let p1 = PaletteKind::Prism.sample_color(0.2, 0.6, 2.0);
        assert_ne!(p0, p1);
    }

    #[test]
    fn lerp_and_rgb_packing() {
        assert_eq!(lerp_rgb((0, 100, 200), (100, 200, 0), 0.5), (50, 150, 100));
        assert_eq!(rgb((0x11, 0x22, 0x33)), 0x0033_2211);
    }
}
