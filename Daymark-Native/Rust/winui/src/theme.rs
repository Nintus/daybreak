use serde::{Deserialize, Serialize};
use windows_reactor::{Color, ColorScheme, WindowTheme};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    System,
    #[default]
    Paper,
    Glacier,
    Rose,
    Horizon,
    Midnight,
    Oled,
    Custom,
}
pub const THEMES: [(Theme, &str, &str); 8] = [
    (Theme::Paper, "Paper", "Warm ivory & pine"),
    (Theme::Glacier, "Glacier", "Cool white & blue"),
    (Theme::Rose, "Clay", "Soft blush & plum"),
    (Theme::Horizon, "Horizon", "Slate & periwinkle"),
    (Theme::Midnight, "Tide", "Deep blue & mint"),
    (Theme::Oled, "Ink", "Pure black & amber"),
    (Theme::System, "Windows", "Follow light or dark"),
    (Theme::Custom, "Custom", "Choose an accent"),
];
pub const fn rgb(v: u32) -> Color {
    Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub fn hex(color: Color) -> u32 {
    u32::from_be_bytes([0, color.r, color.g, color.b])
}
pub fn blend(a: Color, b: Color, amount: f32) -> Color {
    let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount).round() as u8;
    Color::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}
fn luminance(c: Color) -> f32 {
    let f = |v: u8| {
        let n = v as f32 / 255.;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
}
fn ratio(a: Color, b: Color) -> f32 {
    let a = luminance(a);
    let b = luminance(b);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
pub fn readable(mut a: Color, b: Color) -> Color {
    let target = if luminance(b) > 0.179 {
        rgb(0)
    } else {
        rgb(0xffffff)
    };
    for _ in 0..40 {
        if ratio(a, b) >= 4.5 {
            break;
        }
        a = blend(a, target, 0.10);
    }
    a
}
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub paper: Color,
    pub margin: Color,
    pub ink: Color,
    pub subtle: Color,
    pub line: Color,
    pub main: Color,
    pub on_main: Color,
    pub tint: Color,
    pub alert: Color,
    pub dark: bool,
    pub colors: [Color; 5],
}
impl Theme {
    pub fn palette(self, scheme: ColorScheme, custom: u32, custom_dark: bool) -> Palette {
        let (paper, margin, ink, accent, colors) = match self {
            Self::System => {
                return (if scheme == ColorScheme::Dark {
                    Self::Horizon
                } else {
                    Self::Glacier
                })
                .palette(scheme, custom, custom_dark);
            }
            Self::Paper => (
                0xfffefc,
                0xf6f2eb,
                0x143323,
                0x195638,
                [0x619ed2, 0x679976, 0x9e80c4, 0xcd8262, 0xc96b8e],
            ),
            Self::Glacier => (
                0xffffff,
                0xeff4fb,
                0x172a41,
                0x185daa,
                [0x578ee7, 0x368e8c, 0x8c7ccd, 0xd78342, 0xb6617c],
            ),
            Self::Rose => (
                0xfffcfb,
                0xf7eeec,
                0x422b38,
                0x93485d,
                [0x6485b3, 0x4c9785, 0x9c7abc, 0xd58450, 0xcd738e],
            ),
            Self::Horizon => (
                0x191c26,
                0x131620,
                0xf1f1fc,
                0x9eabff,
                [0x87aeff, 0x6ed6c2, 0xbca0ff, 0xf5ae7b, 0xf794af],
            ),
            Self::Midnight => (
                0x0f222a,
                0x0b1a23,
                0xe6fbf6,
                0x72e2c4,
                [0x69bded, 0x6fdbb9, 0xb4abfa, 0xf3c37d, 0xe693a9],
            ),
            Self::Oled => (
                0,
                0,
                0xf8f8fb,
                0xffad42,
                [0x82b3ff, 0x68e1bc, 0xb8a3ff, 0xffbb68, 0xff98bd],
            ),
            Self::Custom => {
                let base = if custom_dark { 0x111318 } else { 0xffffff };
                (
                    hex(blend(rgb(base), rgb(custom), 0.022)),
                    hex(blend(rgb(base), rgb(custom), 0.095)),
                    if custom_dark { 0xf8f9fb } else { 0x19212b },
                    custom,
                    [0x6e9ce0, 0x57af91, 0xaa83c6, 0xd98756, 0xd77b95],
                )
            }
        };
        let (paper, margin, ink) = (rgb(paper), rgb(margin), rgb(ink));
        let dark = luminance(paper) < 0.18;
        let main = readable(readable(rgb(accent), paper), margin);
        let on_main = if luminance(main) > 0.179 {
            rgb(0)
        } else {
            rgb(0xffffff)
        };
        let subtle = readable(blend(ink, margin, 0.38), margin);
        let line = blend(paper, ink, if dark { 0.15 } else { 0.12 });
        let tint = blend(paper, main, if dark { 0.18 } else { 0.11 });
        let alert = readable(rgb(if dark { 0xff9b94 } else { 0xad3028 }), paper);
        Palette {
            paper,
            margin,
            ink,
            subtle,
            line,
            main,
            on_main,
            tint,
            alert,
            dark,
            colors: colors.map(rgb),
        }
    }
    pub fn window(self, p: Palette) -> WindowTheme {
        if self == Self::System {
            WindowTheme::System
        } else if p.dark {
            WindowTheme::Dark
        } else {
            WindowTheme::Light
        }
    }
}
impl Palette {
    pub fn color(&self, name: &str) -> Color {
        self.colors[daymark_calendar::model::COLORS
            .iter()
            .position(|s| *s == name)
            .unwrap_or(0)]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_themes_keep_text_contrast() {
        for (theme, _, _) in THEMES {
            for accent in [
                0, 0xffffff, 0x818181, 0xff00ff, 0xf0f0e4, 0x050205, 0x7c83ff,
            ] {
                for dark in [false, true] {
                    let p = theme.palette(ColorScheme::Light, accent, dark);
                    for (a, b) in [
                        (p.ink, p.paper),
                        (p.ink, p.margin),
                        (p.main, p.paper),
                        (p.main, p.margin),
                        (p.subtle, p.margin),
                        (p.on_main, p.main),
                    ] {
                        assert!(ratio(a, b) >= 4.49, "{theme:?} {accent:x} {a:?} {b:?}");
                    }
                }
            }
        }
        let oled = Theme::Oled.palette(ColorScheme::Dark, 0, false);
        assert_eq!(hex(oled.paper) | hex(oled.margin), 0);
    }
}
