//! The colours, the icons and the sizes of text that every window of Glyphs shares. src/renderer/tokens.css has the same ones.
use crate::{paint::Rgba, text::Style};

pub const MIC: &str = "M10 2.5a2.6 2.6 0 0 0-2.6 2.6v4.4a2.6 2.6 0 0 0 5.2 0V5.1A2.6 2.6 0 0 0 10 2.5ZM4.8 9.2a5.2 5.2 0 0 0 10.4 0M10 14.4v3.1";
pub const GEAR: &str = "M8.62 4.26L8.76 2.20A7.9 7.9 0 0 1 11.24 2.20L11.38 4.26A5.9 5.9 0 0 1 13.08 4.97L13.08 4.97L14.64 3.61A7.9 7.9 0 0 1 16.39 5.36L15.03 6.92A5.9 5.9 0 0 1 15.74 8.62L15.74 8.62L17.80 8.76A7.9 7.9 0 0 1 17.80 11.24L15.74 11.38A5.9 5.9 0 0 1 15.03 13.08L15.03 13.08L16.39 14.64A7.9 7.9 0 0 1 14.64 16.39L13.08 15.03A5.9 5.9 0 0 1 11.38 15.74L11.38 15.74L11.24 17.80A7.9 7.9 0 0 1 8.76 17.80L8.62 15.74A5.9 5.9 0 0 1 6.92 15.03L6.92 15.03L5.36 16.39A7.9 7.9 0 0 1 3.61 14.64L4.97 13.08A5.9 5.9 0 0 1 4.26 11.38L4.26 11.38L2.20 11.24A7.9 7.9 0 0 1 2.20 8.76L4.26 8.62A5.9 5.9 0 0 1 4.97 6.92L4.97 6.92L3.61 5.36A7.9 7.9 0 0 1 5.36 3.61L6.92 4.97A5.9 5.9 0 0 1 8.62 4.26ZM10 7.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5Z";
pub const SEND: &str = "M10 16V4.5M5.2 9.2 10 4.4l4.8 4.8";
pub const CHEVRON: &str = "m6 8 4 4 4-4";
pub const CHECK: &str = "m4.5 10.5 3.7 3.7 7.3-8";
pub const CLOSE: &str = "m5.5 5.5 9 9M14.5 5.5l-9 9";
pub const PLUS: &str = "M10 4.5v11M4.5 10h11";
pub const CLIP: &str = "m16.8 9.3-6.62 6.62a4.32 4.32 0 0 1-6.11-6.11l6.62-6.62a2.88 2.88 0 0 1 4.08 4.08l-6.62 6.62a1.44 1.44 0 0 1-2.04-2.04l6.11-6.11";
pub const DOC: &str = "M5 2.5h6.5L15 6v11.5H5V2.5ZM11.5 2.5V6H15M7.8 10h4.4M7.8 13.2h4.4";
pub const PAUSE: &str = "M7.2 5v10M12.8 5v10";
pub const DOWN: &str = "M10 3.5v9M6 8.8l4 4 4-4M4.5 16.3h11";
pub const UP: &str = "m6 12 4-4 4 4";
#[cfg(test)]
pub const ICONS: [&str; 12] = [MIC, GEAR, SEND, CHEVRON, CHECK, CLOSE, PLUS, CLIP, DOC, PAUSE, DOWN, UP];

pub const BODY: Style = Style { size: 14.0, line: 20.3, weight: 400 };
pub const SMALL: Style = Style { size: 13.0, line: 18.85, weight: 400 };
pub const LIVE: Style = Style { weight: 550, ..BODY };
pub const BUTTON: Style = Style { weight: 600, ..BODY };

pub struct Look {
    pub tint: Rgba,
    pub opaque: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub fill: Rgba,
    pub strong: Rgba,
    pub solid: Rgba,
    pub on_solid: Rgba,
    pub good: Rgba,
    pub on_good: Rgba,
    pub bad: Rgba,
    pub sheen: Rgba,
    pub rim: [(f32, Rgba); 4],
}

pub fn look(dark: bool) -> Look {
    let ink = |a: f32| Rgba(16.0 / 255.0, 24.0 / 255.0, 34.0 / 255.0, a);
    let white = |a: f32| Rgba::grey(255, a);
    if dark {
        Look {
            tint: Rgba::hex(0x0e1218).fade(0.72),
            opaque: Rgba::hex(0x151a21),
            text: Rgba::hex(0xf5f8fb),
            muted: Rgba::hex(0xd5dce3),
            fill: white(0.09),
            strong: white(0.16),
            solid: Rgba::hex(0xffffff),
            on_solid: Rgba::hex(0x10161d),
            good: Rgba::hex(0x5fd9aa),
            on_good: Rgba::hex(0x06281b),
            bad: Rgba::hex(0xffa396),
            sheen: white(0.07),
            rim: [(0.0, white(0.5)), (0.34, white(0.12)), (0.7, white(0.08)), (1.0, white(0.28))],
        }
    } else {
        Look {
            tint: Rgba::hex(0xf8fafc).fade(0.72),
            opaque: Rgba::hex(0xf4f6f9),
            text: Rgba::hex(0x10161d),
            muted: Rgba::hex(0x36424e),
            fill: ink(0.07),
            strong: ink(0.12),
            solid: Rgba::hex(0x10161d),
            on_solid: Rgba::hex(0xffffff),
            good: Rgba::hex(0x0a7350),
            on_good: Rgba::hex(0xffffff),
            bad: Rgba::hex(0xa51d16),
            sheen: white(0.5),
            rim: [(0.0, white(0.95)), (0.34, white(0.4)), (0.7, ink(0.12)), (1.0, white(0.7))],
        }
    }
}
