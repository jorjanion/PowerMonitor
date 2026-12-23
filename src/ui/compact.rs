use super::theme::{
    battery_color, temp_color, with_alpha, Fonts, ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD,
    ACCENT_INDIGO, BG_CANVAS, BG_CARD, BG_ELEVATED, BORDER_ACTIVE, BORDER_SUBTLE, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use super::{HitAction, HitZone, UiViewState};
use crate::i18n::strings;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    ID2D1HwndRenderTarget, ID2D1RenderTarget, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_ROUNDED_RECT,
};

pub const COMPACT_WIDTH: f32 = 468.0;
pub const COMPACT_HEIGHT: f32 = 132.0;

pub fn render_compact(
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    state: &UiViewState,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
) {
    let s = strings(state.lang);
    unsafe {
        let rt_base: &ID2D1RenderTarget = rt;
        rt.Clear(Some(&BG_CANVAS));
        let Ok(brush) = rt_base.CreateSolidColorBrush(&BG_CARD, None) else {
            return;
        };

        let outer = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 1.0,
                top: 1.0,
                right: w - 1.0,
                bottom: h - 1.0,
            },
            radiusX: 12.0,
            radiusY: 12.0,
        };
        brush.SetColor(&BG_CARD);
        rt.FillRoundedRectangle(&outer, &brush);
        brush.SetColor(&BORDER_ACTIVE);
        rt.DrawRoundedRectangle(&outer, &brush, 1.0, None);

        // Top header bar
        let game_active = state.split.game.is_some();
        let dot_color = if game_active {
            ACCENT_EMERALD
        } else {
            TEXT_MUTED
        };
        brush.SetColor(&dot_color);
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: 20.0, y: 24.0 },
                radiusX: 4.5,
                radiusY: 4.5,
            },
            &brush,
        );

        let title = state
            .split
            .game
            .as_ref()
            .map(|g| g.display_name.as_str())
            .unwrap_or(s.no_game);
        brush.SetColor(&TEXT_PRIMARY);
        draw_text(
            rt,
            fonts,
            &fonts.card_title,
            &brush,
            title,
            D2D_RECT_F {
                left: 32.0,
                top: 12.0,
                right: w - 178.0,
                bottom: 36.0,
            },
        );

        // Optimize pill
        let opt_rect = D2D_RECT_F {
            left: w - 168.0,
            top: 12.0,
            right: w - 92.0,
            bottom: 36.0,
        };
        let opt_hover = state.hover_rect_matches(opt_rect);
        brush.SetColor(&if state.optimizer_active {
            with_alpha(ACCENT_EMERALD, if opt_hover { 0.34 } else { 0.22 })
        } else {
            with_alpha(ACCENT_CYAN, if opt_hover { 0.28 } else { 0.16 })
        });
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: opt_rect,
                radiusX: 6.0,
                radiusY: 6.0,
            },
            &brush,
        );
        brush.SetColor(&if state.optimizer_active {
            ACCENT_EMERALD
        } else {
            ACCENT_CYAN
        });
        let opt_label = if state.optimizer_active {
            s.restore
        } else {
            s.optimize
        };
        draw_text(rt, fonts, &fonts.tiny_bold, &brush, opt_label, D2D_RECT_F {
            left: opt_rect.left + 8.0,
            top: opt_rect.top,
            right: opt_rect.right - 4.0,
            bottom: opt_rect.bottom,
        });
        hits.push(HitZone {
            rect: opt_rect,
            action: if state.optimizer_active {
                HitAction::RestoreOptimization
            } else {
                HitAction::OpenOptimizeFromCompact
            },
        });

        // Expand pill
        let exp_rect = D2D_RECT_F {
            left: w - 84.0,
            top: 12.0,
            right: w - 12.0,
            bottom: 36.0,
        };
        let exp_hover = state.hover_rect_matches(exp_rect);
        brush.SetColor(&if exp_hover { BORDER_ACTIVE } else { BG_ELEVATED });
        rt.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: exp_rect,
                radiusX: 6.0,
                radiusY: 6.0,
            },
            &brush,
        );
        brush.SetColor(&TEXT_PRIMARY);
        draw_text(rt, fonts, &fonts.tiny_bold, &brush, s.expand, D2D_RECT_F {
            left: exp_rect.left + 10.0,
            top: exp_rect.top,
            right: exp_rect.right - 4.0,
            bottom: exp_rect.bottom,
        });
        hits.push(HitZone {
            rect: exp_rect,
            action: HitAction::ToggleCompact,
        });

        // Divider
        brush.SetColor(&BORDER_SUBTLE);
        rt.DrawLine(
            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: 14.0, y: 44.0 },
            windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F {
                x: w - 14.0,
                y: 44.0,
            },
            &brush,
            1.0,
            None,
        );

        // 4 compact metric tiles: CPU, GPU, RAM, BG+Battery
        let pad = 12.0;
        let gap = 8.0;
        let tile_w = (w - pad * 2.0 - gap * 3.0) / 4.0;
        let y0 = 54.0;
        let y1 = h - 12.0;

        // CPU
        let r0 = D2D_RECT_F {
            left: pad,
            top: y0,
            right: pad + tile_w,
            bottom: y1,
        };
        let cpu_sub = if let Some(t) = state.hw.sensors.cpu_temp_c {
            format!("{:.1}G  {:.0}°", state.hw.cpu_ram.cpu_clock_mhz / 1000.0, t)
        } else {
            format!("{:.2} GHz", state.hw.cpu_ram.cpu_clock_mhz / 1000.0)
        };
        draw_metric_tile(
            rt,
            fonts,
            &brush,
            r0,
            "CPU",
            &format!("{:.0}%", state.hw.cpu_ram.cpu_pct),
            &cpu_sub,
            ACCENT_INDIGO,
        );

        // GPU
        let r1 = D2D_RECT_F {
            left: r0.right + gap,
            top: y0,
            right: r0.right + gap + tile_w,
            bottom: y1,
        };
        let gpu_color = state
            .hw
            .gpu
            .temp_c
            .map(temp_color)
            .unwrap_or(ACCENT_CYAN);
        let gpu_sub = match (state.hw.gpu.temp_c, state.hw.gpu.fan_rpm) {
            (Some(t), Some(rpm)) => format!("{t:.0}°  {rpm}r"),
            (Some(t), None) => format!("{t:.0}°C"),
            (None, Some(rpm)) => format!("{rpm} RPM"),
            _ => state
                .hw
                .gpu
                .graphics_clock_mhz
                .map(|c| format!("{c} MHz"))
                .unwrap_or_else(|| "--".to_string()),
        };
        draw_metric_tile(
            rt,
            fonts,
            &brush,
            r1,
            "GPU",
            &format!("{:.0}%", state.hw.gpu.gpu_pct),
            &gpu_sub,
            gpu_color,
        );

        // RAM
        let r2 = D2D_RECT_F {
            left: r1.right + gap,
            top: y0,
            right: r1.right + gap + tile_w,
            bottom: y1,
        };
        let ram_gb = state.hw.cpu_ram.ram_used_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let ram_total = state.hw.cpu_ram.ram_total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        draw_metric_tile(
            rt,
            fonts,
            &brush,
            r2,
            "RAM",
            &format!("{ram_gb:.1}G"),
            &format!("/ {ram_total:.0}G"),
            ACCENT_CYAN,
        );

        // BG waste / Lowest peripheral battery
        let r3 = D2D_RECT_F {
            left: r2.right + gap,
            top: y0,
            right: r2.right + gap + tile_w,
            bottom: y1,
        };
        let lowest = state
            .devices
            .iter()
            .filter(|d| d.is_connected)
            .min_by_key(|d| d.percentage);
        if let Some(dev) = lowest {
            let bc = battery_color(dev.percentage, dev.is_charging, state.low_battery_threshold);
            draw_metric_tile(
                rt,
                fonts,
                &brush,
                r3,
                "BAT / BG",
                &format!("{}%", dev.percentage),
                &format!("BG {:.0}%", state.split.bg_cpu_pct),
                bc,
            );
        } else {
            let bg_c = if state.split.bg_cpu_pct >= 15.0 {
                ACCENT_AMBER
            } else {
                ACCENT_EMERALD
            };
            draw_metric_tile(
                rt,
                fonts,
                &brush,
                r3,
                "BG",
                &format!("{:.0}%", state.split.bg_cpu_pct),
                &format!("{:.1}G", state.split.bg_ram_bytes as f64 / (1024.0 * 1024.0 * 1024.0)),
                bg_c,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_metric_tile(
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    label: &str,
    value: &str,
    sub: &str,
    accent: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
) {
    brush.SetColor(&BG_ELEVATED);
    rt.FillRoundedRectangle(
        &D2D1_ROUNDED_RECT {
            rect,
            radiusX: 8.0,
            radiusY: 8.0,
        },
        brush,
    );
    brush.SetColor(&TEXT_MUTED);
    draw_text(
        rt,
        fonts,
        &fonts.tiny_bold,
        brush,
        label,
        D2D_RECT_F {
            left: rect.left + 8.0,
            top: rect.top + 5.0,
            right: rect.right - 6.0,
            bottom: rect.top + 20.0,
        },
    );
    brush.SetColor(&accent);
    draw_text(
        rt,
        fonts,
        &fonts.title,
        brush,
        value,
        D2D_RECT_F {
            left: rect.left + 8.0,
            top: rect.top + 19.0,
            right: rect.right - 6.0,
            bottom: rect.top + 45.0,
        },
    );
    brush.SetColor(&TEXT_SECONDARY);
    draw_text(
        rt,
        fonts,
        &fonts.tiny,
        brush,
        sub,
        D2D_RECT_F {
            left: rect.left + 8.0,
            top: rect.bottom - 20.0,
            right: rect.right - 6.0,
            bottom: rect.bottom - 4.0,
        },
    );
}

unsafe fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    _fonts: &Fonts,
    fmt: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    text: &str,
    rect: D2D_RECT_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    rt.DrawText(
        &wide,
        fmt,
        &rect,
        brush,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
    );
}
