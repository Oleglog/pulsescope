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
    CyanNeon,
    Sunset,
    Emerald,
    Mono,
}

impl PaletteKind {
    pub fn next(self) -> Self {
        match self {
            Self::CyanNeon => Self::Sunset,
            Self::Sunset => Self::Emerald,
            Self::Emerald => Self::Mono,
            Self::Mono => Self::CyanNeon,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::CyanNeon => "Неон",
            Self::Sunset => "Закат",
            Self::Emerald => "Изумруд",
            Self::Mono => "Моно",
        }
    }

    pub fn colors(self) -> Palette {
        match self {
            Self::CyanNeon => Palette {
                bg: (16, 18, 24),
                border: (46, 54, 72),
                text: (238, 242, 250),
                muted: (132, 144, 168),
                start: (96, 205, 255),
                end: (168, 85, 247),
                peak: (240, 248, 255),
                glow: (40, 92, 130),
            },
            Self::Sunset => Palette {
                bg: (22, 16, 20),
                border: (72, 46, 54),
                text: (252, 240, 236),
                muted: (168, 132, 132),
                start: (255, 98, 110),
                end: (255, 212, 82),
                peak: (255, 246, 214),
                glow: (120, 48, 52),
            },
            Self::Emerald => Palette {
                bg: (14, 22, 20),
                border: (40, 68, 60),
                text: (232, 250, 244),
                muted: (120, 164, 150),
                start: (16, 185, 129),
                end: (96, 205, 255),
                peak: (224, 255, 245),
                glow: (24, 96, 78),
            },
            Self::Mono => Palette {
                bg: (20, 20, 22),
                border: (60, 60, 66),
                text: (244, 244, 245),
                muted: (152, 152, 162),
                start: (228, 228, 231),
                end: (113, 113, 122),
                peak: (255, 255, 255),
                glow: (68, 68, 76),
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: (u8, u8, u8),
    pub border: (u8, u8, u8),
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub start: (u8, u8, u8),
    pub end: (u8, u8, u8),
    pub peak: (u8, u8, u8),
    pub glow: (u8, u8, u8),
}

pub const fn rgb(c: (u8, u8, u8)) -> u32 {
    (c.0 as u32) | ((c.1 as u32) << 8) | ((c.2 as u32) << 16)
}

pub fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let k = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * k).round() as u8 };
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_palettes_cycle() {
        assert_eq!(VizMode::Bars.next(), VizMode::Mirror);
        assert_eq!(VizMode::Mirror.next(), VizMode::Radial);
        assert_eq!(VizMode::Radial.next(), VizMode::Bars);

        assert_eq!(PaletteKind::CyanNeon.next(), PaletteKind::Sunset);
        assert_eq!(PaletteKind::Mono.next(), PaletteKind::CyanNeon);
    }

    #[test]
    fn lerp_and_rgb_packing() {
        assert_eq!(lerp_rgb((0, 100, 200), (100, 200, 0), 0.5), (50, 150, 100));
        assert_eq!(rgb((0x11, 0x22, 0x33)), 0x0033_2211);
    }
}
