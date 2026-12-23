use windows::core::w;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, IDWriteTypography, DWRITE_FONT_FEATURE,
    DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

pub const BG_CANVAS: D2D1_COLOR_F = rgba(11, 14, 20, 1.0); // #0B0E14
pub const BG_CARD: D2D1_COLOR_F = rgba(19, 24, 34, 1.0); // #131822
pub const BG_CARD_HOVER: D2D1_COLOR_F = rgba(25, 32, 46, 1.0); // #19202E
pub const BG_ELEVATED: D2D1_COLOR_F = rgba(27, 35, 50, 1.0); // #1B2332
pub const BG_TRACK: D2D1_COLOR_F = rgba(31, 39, 54, 1.0); // #1F2736
pub const BG_SCRIM: D2D1_COLOR_F = rgba(5, 7, 11, 0.72);
pub const BORDER_SUBTLE: D2D1_COLOR_F = rgba(31, 39, 54, 1.0); // #1F2736
pub const BORDER_ACTIVE: D2D1_COLOR_F = rgba(46, 59, 82, 1.0); // #2E3B52

pub const TEXT_PRIMARY: D2D1_COLOR_F = rgba(243, 246, 250, 1.0); // #F3F6FA
pub const TEXT_SECONDARY: D2D1_COLOR_F = rgba(139, 152, 176, 1.0); // #8B98B0
pub const TEXT_MUTED: D2D1_COLOR_F = rgba(92, 104, 128, 1.0); // #5C6880

pub const ACCENT_CYAN: D2D1_COLOR_F = rgba(34, 211, 238, 1.0); // #22D3EE (Game / GPU)
pub const ACCENT_INDIGO: D2D1_COLOR_F = rgba(129, 140, 248, 1.0); // #818CF8 (CPU)
pub const ACCENT_EMERALD: D2D1_COLOR_F = rgba(52, 211, 153, 1.0); // #34D399 (Healthy / Optimize)
pub const ACCENT_AMBER: D2D1_COLOR_F = rgba(245, 158, 11, 1.0); // #F59E0B (Background / Warn)
pub const ACCENT_ROSE: D2D1_COLOR_F = rgba(244, 63, 94, 1.0); // #F43F5E (Hot / Critical)

pub struct Fonts {
    pub title: IDWriteTextFormat,
    pub hero_num: IDWriteTextFormat,
    pub card_title: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub body_right: IDWriteTextFormat,
    pub small: IDWriteTextFormat,
    pub small_medium: IDWriteTextFormat,
    pub small_right: IDWriteTextFormat,
    pub tiny: IDWriteTextFormat,
    pub tiny_right: IDWriteTextFormat,
    pub tiny_bold: IDWriteTextFormat,
    pub tiny_bold_center: IDWriteTextFormat,
    pub wrap_small: IDWriteTextFormat,
    pub tabular: Option<IDWriteTypography>,
}

impl Fonts {
    pub fn new(dwrite: &IDWriteFactory) -> windows::core::Result<Self> {
        let make = |size: f32,
                    weight: DWRITE_FONT_WEIGHT,
                    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
                    wrap: bool|
         -> windows::core::Result<IDWriteTextFormat> {
            unsafe {
                let fmt = dwrite.CreateTextFormat(
                    w!("Segoe UI Variable Display"),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?;
                let _ = fmt.SetTextAlignment(align);
                let _ = fmt.SetParagraphAlignment(if wrap {
                    DWRITE_PARAGRAPH_ALIGNMENT_NEAR
                } else {
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER
                });
                let _ = fmt.SetWordWrapping(if wrap {
                    DWRITE_WORD_WRAPPING_WRAP
                } else {
                    DWRITE_WORD_WRAPPING_NO_WRAP
                });
                Ok(fmt)
            }
        };

        let tabular = unsafe {
            dwrite.CreateTypography().ok().and_then(|t| {
                let feat = DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                };
                if t.AddFontFeature(feat).is_ok() {
                    Some(t)
                } else {
                    None
                }
            })
        };

        Ok(Self {
            title: make(18.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            hero_num: make(34.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            card_title: make(
                13.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            )?,
            body: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            body_right: make(
                13.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            )?,
            small: make(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            small_medium: make(
                11.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            )?,
            small_right: make(
                11.5,
                DWRITE_FONT_WEIGHT_MEDIUM,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            )?,
            tiny: make(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            tiny_right: make(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, false)?,
            tiny_bold: make(10.5, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false)?,
            tiny_bold_center: make(
                10.5,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            )?,
            wrap_small: make(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true)?,
            tabular,
        })
    }
}

pub fn with_alpha(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a,
    }
}

pub fn temp_color(temp_c: f32) -> D2D1_COLOR_F {
    if temp_c >= 82.0 {
        ACCENT_ROSE
    } else if temp_c >= 70.0 {
        ACCENT_AMBER
    } else {
        ACCENT_EMERALD
    }
}

pub fn battery_color(pct: u8, charging: bool, threshold: u8) -> D2D1_COLOR_F {
    if charging {
        ACCENT_CYAN
    } else if pct <= threshold.min(10) {
        ACCENT_ROSE
    } else if pct <= threshold {
        ACCENT_AMBER
    } else {
        ACCENT_EMERALD
    }
}

pub fn fmt_gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
}

pub fn fmt_mb_or_gb(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{:.0} MB", mb)
    }
}

pub fn fmt_duration(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
