use super::theme::{
    battery_color, fmt_duration, fmt_gb, fmt_mb_or_gb, temp_color, with_alpha, Fonts,
    ACCENT_AMBER, ACCENT_CYAN, ACCENT_EMERALD, ACCENT_INDIGO, ACCENT_ROSE, BG_CANVAS, BG_CARD,
    BG_CARD_HOVER, BG_ELEVATED, BG_SCRIM, BG_TRACK, BORDER_ACTIVE, BORDER_SUBTLE, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use super::{HitAction, HitZone, Popover, UiTab, UiViewState};
use crate::i18n::{strings, Strings};
use crate::processes::optimizer::OptimizeCategory;
use crate::telemetry::sensors::SensorSource;
use batterydock_core::DeviceType;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget, ID2D1SolidColorBrush,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_RANGE,
};

#[inline]
fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

#[inline]
fn rc(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

#[inline]
fn rr(rect: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect,
        radiusX: radius,
        radiusY: radius,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_dashboard(
    factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    state: &UiViewState,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
) {
    let s = strings(state.lang);
    let is_portrait = h > w || w < 920.0;
    let pad = if w >= 900.0 { 22.0 } else { 14.0 };
    let gap = if w >= 900.0 { 16.0 } else { 12.0 };

    unsafe {
        let rt_base: &ID2D1RenderTarget = rt;
        rt.Clear(Some(&BG_CANVAS));
        let Ok(brush) = rt_base.CreateSolidColorBrush(&BG_CARD, None) else {
            return;
        };

        let header_h = if is_portrait { 94.0 } else { 54.0 };
        let header_rect = rc(pad, 14.0, w - pad, 14.0 + header_h);
        draw_header(rt, dwrite, fonts, &brush, s, state, header_rect, is_portrait, hits);

        let mut y = header_rect.bottom + gap;

        // Optional transient status toast banner (e.g., after Optimize / Restore)
        if let Some(ref msg) = state.status_banner {
            let banner_rect = rc(pad, y, w - pad, y + 32.0);
            brush.SetColor(&with_alpha(ACCENT_EMERALD, 0.14));
            rt.FillRoundedRectangle(&rr(banner_rect, 8.0), &brush);
            brush.SetColor(&with_alpha(ACCENT_EMERALD, 0.4));
            rt.DrawRoundedRectangle(&rr(banner_rect, 8.0), &brush, 1.0, None);
            brush.SetColor(&ACCENT_EMERALD);
            draw_text(rt, &fonts.small_medium, &brush, msg, rc(banner_rect.left + 12.0, banner_rect.top, banner_rect.right - 12.0, banner_rect.bottom));
            y += 32.0 + gap * 0.7;
        }

        if is_portrait {
            // 1. CPU & GPU Hero cards
            let cpu_gpu_h = if w >= 560.0 { 218.0 } else { 196.0 };
            if w >= 560.0 {
                let cw = (w - pad * 2.0 - gap) / 2.0;
                let cpu_r = rc(pad, y, pad + cw, y + cpu_gpu_h);
                let gpu_r = rc(cpu_r.right + gap, y, w - pad, y + cpu_gpu_h);
                draw_cpu_card(factory, dwrite, rt, fonts, &brush, s, state, cpu_r, hits);
                draw_gpu_card(factory, dwrite, rt, fonts, &brush, s, state, gpu_r);
                y = cpu_r.bottom + gap;
            } else {
                let cpu_r = rc(pad, y, w - pad, y + cpu_gpu_h);
                draw_cpu_card(factory, dwrite, rt, fonts, &brush, s, state, cpu_r, hits);
                y = cpu_r.bottom + gap;
                let gpu_r = rc(pad, y, w - pad, y + cpu_gpu_h);
                draw_gpu_card(factory, dwrite, rt, fonts, &brush, s, state, gpu_r);
                y = gpu_r.bottom + gap;
            }

            // 2. Full-width RAM & Cooling strip
            let ram_h = 92.0;
            let ram_r = rc(pad, y, w - pad, y + ram_h);
            draw_ram_cooling_strip(dwrite, rt, fonts, &brush, s, state, ram_r);
            y = ram_r.bottom + gap;

            // 3. Peripherals card height (bottom anchored cleanly)
            let cols = if w >= 820.0 { 3 } else { 2 };
            let rows = if state.devices.is_empty() {
                1
            } else {
                state.devices.len().div_ceil(cols).clamp(1, 3)
            };
            let peri_h = 54.0 + rows as f32 * 76.0 + (rows.saturating_sub(1)) as f32 * 10.0 + 16.0;
            let min_game_h = 260.0;
            let avail_for_game = (h - pad - peri_h - gap - y).max(min_game_h);

            let game_r = rc(pad, y, w - pad, y + avail_for_game);
            draw_game_panel(dwrite, rt, fonts, &brush, s, state, game_r, hits);
            y = game_r.bottom + gap;

            let peri_r = rc(pad, y, w - pad, (y + peri_h).min(h - pad).max(y + 110.0));
            draw_peripherals_card(rt, dwrite, fonts, &brush, s, state, peri_r, cols, hits);
        } else {
            // Landscape: 3 equal hardware cards on top, 2 columns below
            let top_h = 224.0;
            let cw = (w - pad * 2.0 - gap * 2.0) / 3.0;
            let cpu_r = rc(pad, y, pad + cw, y + top_h);
            let gpu_r = rc(cpu_r.right + gap, y, cpu_r.right + gap + cw, y + top_h);
            let ram_r = rc(gpu_r.right + gap, y, w - pad, y + top_h);

            draw_cpu_card(factory, dwrite, rt, fonts, &brush, s, state, cpu_r, hits);
            draw_gpu_card(factory, dwrite, rt, fonts, &brush, s, state, gpu_r);
            draw_ram_cooling_card(factory, dwrite, rt, fonts, &brush, s, state, ram_r);
            y = cpu_r.bottom + gap;

            let left_w = ((w - pad * 2.0 - gap) * 0.62).round();
            let game_r = rc(pad, y, pad + left_w, h - pad);
            let peri_r = rc(game_r.right + gap, y, w - pad, h - pad);
            draw_game_panel(dwrite, rt, fonts, &brush, s, state, game_r, hits);
            draw_peripherals_card(rt, dwrite, fonts, &brush, s, state, peri_r, 1, hits);
        }

        // Inline Popovers (rendered above main content with subtle dim scrim)
        match state.popover {
            Popover::None => {}
            Popover::Optimize => {
                draw_optimize_popover(dwrite, rt, fonts, &brush, s, state, w, h, hits);
            }
            Popover::ProcessPicker => {
                draw_picker_popover(dwrite, rt, fonts, &brush, s, state, w, h, hits);
            }
            Popover::Threshold => {
                draw_threshold_popover(rt, fonts, &brush, s, state, w, h, hits);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_header(
    rt: &ID2D1HwndRenderTarget,
    _dwrite: &IDWriteFactory,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
    is_portrait: bool,
    hits: &mut Vec<HitZone>,
) {
    let row1_cy = if is_portrait {
        rect.top + 20.0
    } else {
        (rect.top + rect.bottom) / 2.0
    };

    // Logo mark (rounded square + pulse line)
    let logo = rc(rect.left, row1_cy - 15.0, rect.left + 30.0, row1_cy + 15.0);
    brush.SetColor(&BG_ELEVATED);
    rt.FillRoundedRectangle(&rr(logo, 8.0), brush);
    brush.SetColor(&with_alpha(ACCENT_CYAN, 0.7));
    rt.DrawRoundedRectangle(&rr(logo, 8.0), brush, 1.2, None);
    brush.SetColor(&ACCENT_CYAN);
    let lx = logo.left;
    let ly = logo.top;
    let pts = [
        pt(lx + 5.5, ly + 16.0),
        pt(lx + 10.0, ly + 16.0),
        pt(lx + 13.0, ly + 8.5),
        pt(lx + 17.0, ly + 21.5),
        pt(lx + 20.0, ly + 13.5),
        pt(lx + 24.5, ly + 16.0),
    ];
    for seg in pts.windows(2) {
        rt.DrawLine(seg[0], seg[1], brush, 2.0, None);
    }

    // App Title
    brush.SetColor(&TEXT_PRIMARY);
    draw_text(
        rt,
        &fonts.title,
        brush,
        s.app_name,
        rc(rect.left + 40.0, row1_cy - 16.0, rect.left + 190.0, row1_cy + 16.0),
    );

    // Active Game Pill
    let pill_left = rect.left + 172.0;
    let pill_right = if is_portrait {
        rect.right
    } else {
        (pill_left + 260.0).min(rect.right - 410.0)
    };
    if pill_right > pill_left + 100.0 {
        let game_pill = rc(pill_left, row1_cy - 16.0, pill_right, row1_cy + 16.0);
        let hovered = state.hover_rect_matches(game_pill);
        brush.SetColor(&if hovered { BG_CARD_HOVER } else { BG_CARD });
        rt.FillRoundedRectangle(&rr(game_pill, 16.0), brush);
        brush.SetColor(&if state.split.game.is_some() {
            with_alpha(ACCENT_EMERALD, 0.45)
        } else {
            BORDER_SUBTLE
        });
        rt.DrawRoundedRectangle(&rr(game_pill, 16.0), brush, 1.0, None);

        let dot_c = if state.split.game.is_some() {
            ACCENT_EMERALD
        } else {
            TEXT_MUTED
        };
        brush.SetColor(&dot_c);
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: pt(game_pill.left + 14.0, row1_cy),
                radiusX: 4.0,
                radiusY: 4.0,
            },
            brush,
        );

        let pill_text = if let Some(ref g) = state.split.game {
            if let Some(dur) = state.active_session_duration {
                format!("{}  {}", g.display_name, fmt_duration(dur.as_secs()))
            } else {
                g.display_name.clone()
            }
        } else {
            s.no_game.to_string()
        };
        let badge = state
            .split
            .game
            .as_ref()
            .map(|g| if g.is_manual { s.manual_badge } else { s.auto_badge })
            .unwrap_or(s.auto_badge);

        brush.SetColor(&TEXT_PRIMARY);
        draw_text(
            rt,
            &fonts.small_medium,
            brush,
            &pill_text,
            rc(game_pill.left + 26.0, game_pill.top, game_pill.right - 64.0, game_pill.bottom),
        );
        brush.SetColor(&TEXT_MUTED);
        draw_text(
            rt,
            &fonts.tiny_bold_center,
            brush,
            badge,
            rc(game_pill.right - 64.0, game_pill.top, game_pill.right - 8.0, game_pill.bottom),
        );
        hits.push(HitZone {
            rect: game_pill,
            action: HitAction::TogglePopover(Popover::ProcessPicker),
        });
    }

    // Action buttons row
    let btn_y0 = if is_portrait { rect.top + 52.0 } else { row1_cy - 15.0 };
    let btn_y1 = btn_y0 + 32.0;

    let mut x = if is_portrait { rect.left } else { rect.right - 404.0 };
    if is_portrait {
        // Optimize pill (primary CTA)
        let w_opt = 104.0;
        let opt_r = rc(x, btn_y0, x + w_opt, btn_y1);
        draw_accent_pill(rt, fonts, brush, opt_r, s.optimize, ACCENT_EMERALD, state.hover_rect_matches(opt_r));
        hits.push(HitZone {
            rect: opt_r,
            action: HitAction::TogglePopover(Popover::Optimize),
        });
        x += w_opt + 8.0;

        if state.optimizer_active {
            let w_res = 82.0;
            let res_r = rc(x, btn_y0, x + w_res, btn_y1);
            draw_pill_btn(rt, fonts, brush, res_r, s.restore, false, state.hover_rect_matches(res_r));
            hits.push(HitZone {
                rect: res_r,
                action: HitAction::RestoreOptimization,
            });
            x += w_res + 8.0;
        }

        // Right-aligned utility pills
        let mut rx = rect.right;
        let lang_r = rc(rx - 44.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, lang_r, state.lang.code(), false, state.hover_rect_matches(lang_r));
        hits.push(HitZone {
            rect: lang_r,
            action: HitAction::ToggleLang,
        });
        rx = lang_r.left - 8.0;

        let thr_label = format!("{} {}%", s.alerts, state.low_battery_threshold);
        let thr_r = rc(rx - 86.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, thr_r, &thr_label, false, state.hover_rect_matches(thr_r));
        hits.push(HitZone {
            rect: thr_r,
            action: HitAction::TogglePopover(Popover::Threshold),
        });
        rx = thr_r.left - 8.0;

        let cmp_r = rc(rx - 84.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, cmp_r, s.compact, false, state.hover_rect_matches(cmp_r));
        hits.push(HitZone {
            rect: cmp_r,
            action: HitAction::ToggleCompact,
        });
        rx = cmp_r.left - 8.0;

        if rx - x >= 110.0 {
            let tab_w = 64.0;
            let sess_r = rc(rx - tab_w, btn_y0, rx, btn_y1);
            draw_pill_btn(rt, fonts, brush, sess_r, s.tab_session, state.tab == UiTab::Session, state.hover_rect_matches(sess_r));
            hits.push(HitZone {
                rect: sess_r,
                action: HitAction::SetTab(UiTab::Session),
            });
            let live_r = rc(sess_r.left - tab_w - 4.0, btn_y0, sess_r.left - 4.0, btn_y1);
            draw_pill_btn(rt, fonts, brush, live_r, s.tab_live, state.tab == UiTab::Live, state.hover_rect_matches(live_r));
            hits.push(HitZone {
                rect: live_r,
                action: HitAction::SetTab(UiTab::Live),
            });
        }
    } else {
        // Landscape compact single-row action buttons on the right
        let mut rx = rect.right;
        let lang_r = rc(rx - 40.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, lang_r, state.lang.code(), false, state.hover_rect_matches(lang_r));
        hits.push(HitZone {
            rect: lang_r,
            action: HitAction::ToggleLang,
        });
        rx = lang_r.left - 6.0;

        let thr_label = format!("{}%", state.low_battery_threshold);
        let thr_r = rc(rx - 52.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, thr_r, &thr_label, false, state.hover_rect_matches(thr_r));
        hits.push(HitZone {
            rect: thr_r,
            action: HitAction::TogglePopover(Popover::Threshold),
        });
        rx = thr_r.left - 6.0;

        let cmp_r = rc(rx - 76.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, cmp_r, s.compact, false, state.hover_rect_matches(cmp_r));
        hits.push(HitZone {
            rect: cmp_r,
            action: HitAction::ToggleCompact,
        });
        rx = cmp_r.left - 6.0;

        let sess_r = rc(rx - 58.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, sess_r, s.tab_session, state.tab == UiTab::Session, state.hover_rect_matches(sess_r));
        hits.push(HitZone {
            rect: sess_r,
            action: HitAction::SetTab(UiTab::Session),
        });
        rx = sess_r.left - 4.0;

        let live_r = rc(rx - 54.0, btn_y0, rx, btn_y1);
        draw_pill_btn(rt, fonts, brush, live_r, s.tab_live, state.tab == UiTab::Live, state.hover_rect_matches(live_r));
        hits.push(HitZone {
            rect: live_r,
            action: HitAction::SetTab(UiTab::Live),
        });
        rx = live_r.left - 8.0;

        let opt_r = rc(rx - 86.0, btn_y0, rx, btn_y1);
        draw_accent_pill(rt, fonts, brush, opt_r, s.optimize, ACCENT_EMERALD, state.hover_rect_matches(opt_r));
        hits.push(HitZone {
            rect: opt_r,
            action: HitAction::TogglePopover(Popover::Optimize),
        });
        let _ = x;
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_cpu_card(
    factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
    hits: &mut Vec<HitZone>,
) {
    draw_card_bg(rt, brush, rect);
    let pad = 16.0;
    let inner_l = rect.left + pad;
    let inner_r = rect.right - pad;

    // Header row
    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.card_title, brush, s.cpu, rc(inner_l, rect.top + 14.0, inner_l + 60.0, rect.top + 32.0));

    // Temperature pill or one-click Admin elevation pill when PawnIO is installed
    if let Some(t) = state.hw.sensors.cpu_temp_c {
        let tc = temp_color(t);
        draw_small_badge(rt, fonts, brush, &format!("{t:.0} °C"), tc, inner_r, rect.top + 14.0);
    } else if state.hw.sensors.needs_admin_for_pawnio {
        let bw = 78.0;
        let br = rc(inner_r - bw, rect.top + 12.0, inner_r, rect.top + 34.0);
        draw_accent_pill(
            rt,
            fonts,
            brush,
            br,
            s.enable_cpu_temp_btn,
            ACCENT_AMBER,
            state.hover_rect_matches(br),
        );
        hits.push(HitZone {
            rect: br,
            action: HitAction::RelaunchAsAdmin,
        });
    } else {
        draw_small_badge(rt, fonts, brush, "-- °C", TEXT_MUTED, inner_r, rect.top + 14.0);
    }

    // Hero percentage
    brush.SetColor(&TEXT_PRIMARY);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.hero_num,
        brush,
        &format!("{:.0}%", state.hw.cpu_ram.cpu_pct),
        rc(inner_l, rect.top + 38.0, inner_l + 140.0, rect.top + 82.0),
    );

    // Clock readout next to hero %
    let ghz = state.hw.cpu_ram.cpu_clock_mhz / 1000.0;
    brush.SetColor(&ACCENT_INDIGO);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.body_right,
        brush,
        &format!("{ghz:.2} GHz"),
        rc(inner_r - 110.0, rect.top + 48.0, inner_r, rect.top + 74.0),
    );

    // Model subtitle
    brush.SetColor(&TEXT_MUTED);
    draw_text(
        rt,
        &fonts.small,
        brush,
        &state.hw.cpu_ram.cpu_model,
        rc(inner_l, rect.top + 82.0, inner_r, rect.top + 100.0),
    );

    // Sparkline
    let spark_r = rc(inner_l, rect.top + 108.0, inner_r, rect.bottom - 38.0);
    let samples = state.history.cpu_pct.ordered_vec();
    draw_sparkline(factory, rt, brush, spark_r, &samples, 100.0, ACCENT_INDIGO);

    // Bottom Game vs BG mini bar
    let bar_y = rect.bottom - 24.0;
    draw_split_bar(
        rt,
        brush,
        rc(inner_l, bar_y, inner_r, bar_y + 6.0),
        state.split.game_cpu_pct,
        state.split.bg_cpu_pct,
        100.0,
    );
    brush.SetColor(&TEXT_MUTED);
    draw_text(
        rt,
        &fonts.tiny,
        brush,
        &format!(
            "{} {:.0}%   {} {:.0}%",
            s.game_label, state.split.game_cpu_pct, s.bg_label, state.split.bg_cpu_pct
        ),
        rc(inner_l, rect.bottom - 16.0, inner_r, rect.bottom - 2.0),
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_gpu_card(
    factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
) {
    draw_card_bg(rt, brush, rect);
    let pad = 16.0;
    let inner_l = rect.left + pad;
    let inner_r = rect.right - pad;

    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.card_title, brush, s.gpu, rc(inner_l, rect.top + 14.0, inner_l + 60.0, rect.top + 32.0));

    if let Some(t) = state.hw.gpu.temp_c {
        let tc = temp_color(t);
        draw_small_badge(rt, fonts, brush, &format!("{t:.0} °C"), tc, inner_r, rect.top + 14.0);
    } else {
        draw_small_badge(rt, fonts, brush, "-- °C", TEXT_MUTED, inner_r, rect.top + 14.0);
    }

    // Hero %
    brush.SetColor(&TEXT_PRIMARY);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.hero_num,
        brush,
        &format!("{:.0}%", state.hw.gpu.gpu_pct),
        rc(inner_l, rect.top + 38.0, inner_l + 130.0, rect.top + 82.0),
    );

    // Clock & Power on right
    let clk_text = state
        .hw
        .gpu
        .graphics_clock_mhz
        .map(|c| format!("{c} MHz"))
        .unwrap_or_else(|| "-- MHz".to_string());
    brush.SetColor(&ACCENT_CYAN);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.body_right,
        brush,
        &clk_text,
        rc(inner_r - 120.0, rect.top + 42.0, inner_r, rect.top + 62.0),
    );
    let power_fan = match (state.hw.gpu.power_watts, state.hw.gpu.fan_rpm, state.hw.gpu.fan_pct) {
        (Some(w), Some(rpm), _) => format!("{w:.0} W  |  {rpm} RPM"),
        (Some(w), None, Some(p)) => format!("{w:.0} W  |  {p}%"),
        (None, Some(rpm), _) => format!("{rpm} RPM"),
        (Some(w), None, None) => format!("{w:.0} W"),
        _ => String::new(),
    };
    brush.SetColor(&TEXT_SECONDARY);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.small_right,
        brush,
        &power_fan,
        rc(inner_r - 160.0, rect.top + 62.0, inner_r, rect.top + 80.0),
    );

    // GPU Model subtitle
    brush.SetColor(&TEXT_MUTED);
    draw_text(
        rt,
        &fonts.small,
        brush,
        &state.hw.gpu.name,
        rc(inner_l, rect.top + 82.0, inner_r, rect.top + 100.0),
    );

    // Sparkline
    let spark_r = rc(inner_l, rect.top + 108.0, inner_r, rect.bottom - 38.0);
    let samples = state.history.gpu_pct.ordered_vec();
    draw_sparkline(factory, rt, brush, spark_r, &samples, 100.0, ACCENT_CYAN);

    // Bottom VRAM bar with percentage
    let bar_y = rect.bottom - 24.0;
    let vram_frac = if state.hw.gpu.vram_total_bytes > 0 {
        state.hw.gpu.vram_used_bytes as f32 / state.hw.gpu.vram_total_bytes as f32
    } else {
        0.0
    };
    let vram_pct = (vram_frac * 100.0).clamp(0.0, 100.0);
    draw_single_bar(rt, brush, rc(inner_l, bar_y, inner_r, bar_y + 6.0), vram_frac, ACCENT_CYAN);
    let mem_extra = state
        .hw
        .gpu
        .memory_clock_mhz
        .map(|m| format!("  |  {} {m} MHz", s.mem_clock))
        .unwrap_or_default();
    brush.SetColor(&TEXT_MUTED);
    draw_text(
        rt,
        &fonts.tiny,
        brush,
        &format!(
            "{} {} / {} ({:.0}%){}",
            s.vram,
            fmt_gb(state.hw.gpu.vram_used_bytes),
            fmt_gb(state.hw.gpu.vram_total_bytes),
            vram_pct,
            mem_extra
        ),
        rc(inner_l, rect.bottom - 16.0, inner_r, rect.bottom - 2.0),
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_ram_cooling_strip(
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
) {
    draw_card_bg(rt, brush, rect);
    let inner_l = rect.left + 16.0;
    let inner_r = rect.right - 16.0;

    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.card_title, brush, s.cooling_ram, rc(inner_l, rect.top + 12.0, inner_l + 200.0, rect.top + 30.0));

    let ram_label = format!(
        "{} / {}  ({:.0}%)",
        fmt_gb(state.hw.cpu_ram.ram_used_bytes),
        fmt_gb(state.hw.cpu_ram.ram_total_bytes),
        state.hw.cpu_ram.ram_pct
    );
    brush.SetColor(&TEXT_PRIMARY);
    draw_tabular_text(rt, dwrite, fonts, &fonts.body_right, brush, &ram_label, rc(inner_r - 220.0, rect.top + 11.0, inner_r, rect.top + 31.0));

    // Full-width segmented RAM bar (game vs background+self == exact ram_used_bytes)
    let total = state.hw.cpu_ram.ram_total_bytes.max(1) as f32;
    let bg_plus_self = state
        .split
        .bg_ram_bytes
        .saturating_add(state.split.self_ram_bytes);
    draw_split_bar(
        rt,
        brush,
        rc(inner_l, rect.top + 38.0, inner_r, rect.top + 46.0),
        state.split.game_ram_bytes as f32,
        bg_plus_self as f32,
        total,
    );

    // Bottom info pills: GPU fan, mobo fans or subtle sensor hint, self-footprint
    let y0 = rect.top + 56.0;
    let mut x = inner_l;
    if let Some(rpm) = state.hw.gpu.fan_rpm {
        let txt = format!("GPU {} {rpm} RPM", s.fan);
        let w = draw_inline_chip(rt, fonts, brush, x, y0, &txt, ACCENT_CYAN);
        x += w + 8.0;
    } else if let Some(p) = state.hw.gpu.fan_pct {
        let txt = format!("GPU {} {p}%", s.fan);
        let w = draw_inline_chip(rt, fonts, brush, x, y0, &txt, ACCENT_CYAN);
        x += w + 8.0;
    }

    if !state.hw.sensors.mobo_fans.is_empty() {
        for f in state.hw.sensors.mobo_fans.iter().take(2) {
            let txt = format!("{}: {} RPM", f.name, f.rpm);
            let w = draw_inline_chip(rt, fonts, brush, x, y0, &txt, ACCENT_INDIGO);
            x += w + 8.0;
        }
    } else if state.hw.sensors.source == SensorSource::None {
        let hint = if state.hw.sensors.needs_admin_for_pawnio {
            s.pawnio_admin_hint
        } else {
            s.no_cpu_sensor
        };
        brush.SetColor(&if state.hw.sensors.needs_admin_for_pawnio {
            ACCENT_AMBER
        } else {
            TEXT_MUTED
        });
        draw_text(rt, &fonts.tiny, brush, hint, rc(x + 2.0, y0, inner_r - 130.0, y0 + 22.0));
    }

    // Right-aligned self footprint
    let self_txt = format!("{}  {}", s.self_usage, fmt_mb_or_gb(state.split.self_ram_bytes));
    brush.SetColor(&TEXT_MUTED);
    draw_tabular_text(rt, dwrite, fonts, &fonts.tiny_right, brush, &self_txt, rc(inner_r - 150.0, y0, inner_r, y0 + 22.0));
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_ram_cooling_card(
    factory: &ID2D1Factory,
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
) {
    draw_card_bg(rt, brush, rect);
    let pad = 16.0;
    let inner_l = rect.left + pad;
    let inner_r = rect.right - pad;

    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.card_title, brush, s.ram, rc(inner_l, rect.top + 14.0, inner_l + 60.0, rect.top + 32.0));

    let src = state.hw.sensors.source.label();
    if !src.is_empty() {
        draw_small_badge(rt, fonts, brush, src, ACCENT_INDIGO, inner_r, rect.top + 14.0);
    }

    brush.SetColor(&TEXT_PRIMARY);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.hero_num,
        brush,
        &format!("{:.0}%", state.hw.cpu_ram.ram_pct),
        rc(inner_l, rect.top + 38.0, inner_l + 120.0, rect.top + 82.0),
    );
    brush.SetColor(&TEXT_SECONDARY);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.small_right,
        brush,
        &format!(
            "{} / {}",
            fmt_gb(state.hw.cpu_ram.ram_used_bytes),
            fmt_gb(state.hw.cpu_ram.ram_total_bytes)
        ),
        rc(inner_r - 135.0, rect.top + 52.0, inner_r, rect.top + 74.0),
    );

    let spark_r = rc(inner_l, rect.top + 108.0, inner_r, rect.bottom - 52.0);
    let samples = state.history.ram_pct.ordered_vec();
    draw_sparkline(factory, rt, brush, spark_r, &samples, 100.0, ACCENT_EMERALD);

    // Fans / self footer
    let fan_line = match (state.hw.gpu.fan_rpm, state.hw.sensors.mobo_fans.first()) {
        (Some(gr), Some(mf)) => format!("GPU {gr} RPM   {} {} RPM", mf.name, mf.rpm),
        (Some(gr), None) => format!("GPU {gr} RPM"),
        (None, Some(mf)) => format!("{}: {} RPM", mf.name, mf.rpm),
        _ => s.no_cpu_sensor.to_string(),
    };
    brush.SetColor(&TEXT_MUTED);
    draw_text(rt, &fonts.tiny, brush, &fan_line, rc(inner_l, rect.bottom - 38.0, inner_r, rect.bottom - 20.0));
    draw_text(
        rt,
        &fonts.tiny,
        brush,
        &format!("{}  {}", s.self_usage, fmt_mb_or_gb(state.split.self_ram_bytes)),
        rc(inner_l, rect.bottom - 18.0, inner_r, rect.bottom - 4.0),
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_game_panel(
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
    hits: &mut Vec<HitZone>,
) {
    draw_card_bg(rt, brush, rect);
    let inner_l = rect.left + 18.0;
    let inner_r = rect.right - 18.0;

    if state.tab == UiTab::Session {
        draw_session_content(dwrite, rt, fonts, brush, s, state, rect, hits);
        return;
    }

    // Header
    brush.SetColor(&TEXT_PRIMARY);
    draw_text(rt, &fonts.card_title, brush, s.game_vs_bg, rc(inner_l, rect.top + 16.0, inner_l + 240.0, rect.top + 36.0));

    // Legend dots on right
    let mut lx = inner_r;
    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.tiny, brush, s.bg_label, rc(lx - 66.0, rect.top + 16.0, lx, rect.top + 36.0));
    brush.SetColor(&ACCENT_AMBER);
    rt.FillEllipse(&D2D1_ELLIPSE { point: pt(lx - 76.0, rect.top + 26.0), radiusX: 3.5, radiusY: 3.5 }, brush);
    lx -= 92.0;
    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.tiny, brush, s.game_label, rc(lx - 44.0, rect.top + 16.0, lx, rect.top + 36.0));
    brush.SetColor(&ACCENT_CYAN);
    rt.FillEllipse(&D2D1_ELLIPSE { point: pt(lx - 54.0, rect.top + 26.0), radiusX: 3.5, radiusY: 3.5 }, brush);

    // 4 segmented split bars: CPU, GPU, VRAM, RAM (all reconciled with canonical hardware totals)
    let mut y = rect.top + 46.0;
    let ram_total = state.hw.cpu_ram.ram_total_bytes.max(1) as f32;
    let vram_total = state.hw.gpu.vram_total_bytes.max(1) as f32;
    let ram_bg_shown = state
        .split
        .bg_ram_bytes
        .saturating_add(state.split.self_ram_bytes);
    let rows = [
        (
            "CPU",
            state.split.game_cpu_pct,
            state.split.bg_cpu_pct,
            100.0,
            format!("{:.1}%", state.split.game_cpu_pct),
            format!("{:.1}%", state.split.bg_cpu_pct),
        ),
        (
            "GPU",
            state.split.game_gpu_pct,
            state.split.bg_gpu_pct,
            100.0,
            format!("{:.1}%", state.split.game_gpu_pct),
            format!("{:.1}%", state.split.bg_gpu_pct),
        ),
        (
            "VRAM",
            state.split.game_vram_bytes as f32,
            state.split.bg_vram_bytes as f32,
            vram_total,
            fmt_gb(state.split.game_vram_bytes),
            fmt_gb(state.split.bg_vram_bytes),
        ),
        (
            "RAM",
            state.split.game_ram_bytes as f32,
            ram_bg_shown as f32,
            ram_total,
            fmt_gb(state.split.game_ram_bytes),
            fmt_gb(ram_bg_shown),
        ),
    ];

    for (label, g_val, b_val, max_v, g_txt, b_txt) in rows {
        brush.SetColor(&TEXT_SECONDARY);
        draw_text(rt, &fonts.small_medium, brush, label, rc(inner_l, y, inner_l + 46.0, y + 20.0));
        draw_split_bar(rt, brush, rc(inner_l + 50.0, y + 6.0, inner_r - 134.0, y + 14.0), g_val, b_val, max_v);
        brush.SetColor(&ACCENT_CYAN);
        draw_tabular_text(rt, dwrite, fonts, &fonts.small_right, brush, &g_txt, rc(inner_r - 130.0, y, inner_r - 66.0, y + 20.0));
        brush.SetColor(&ACCENT_AMBER);
        draw_tabular_text(rt, dwrite, fonts, &fonts.small_right, brush, &b_txt, rc(inner_r - 64.0, y, inner_r, y + 20.0));
        y += 26.0;
    }

    // Divider
    y += 8.0;
    brush.SetColor(&BORDER_SUBTLE);
    rt.DrawLine(pt(inner_l, y), pt(inner_r, y), brush, 1.0, None);
    y += 12.0;

    // Top background offenders table header
    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.card_title, brush, s.top_bg_processes, rc(inner_l, y, inner_r, y + 22.0));
    y += 28.0;

    let col_action_w = 68.0;
    let col_ram_r = inner_r - col_action_w - 8.0;
    let col_gpu_r = col_ram_r - 66.0;
    let col_cpu_r = col_gpu_r - 56.0;

    brush.SetColor(&TEXT_MUTED);
    draw_text(rt, &fonts.tiny_bold, brush, s.col_process, rc(inner_l, y, col_cpu_r - 54.0, y + 18.0));
    draw_text(rt, &fonts.tiny_bold, brush, s.col_cpu, rc(col_cpu_r - 50.0, y, col_cpu_r, y + 18.0));
    draw_text(rt, &fonts.tiny_bold, brush, s.col_gpu, rc(col_gpu_r - 50.0, y, col_gpu_r, y + 18.0));
    draw_text(rt, &fonts.tiny_bold, brush, s.col_ram, rc(col_ram_r - 58.0, y, col_ram_r, y + 18.0));
    y += 22.0;

    if state.split.top_bg_offenders.is_empty() {
        brush.SetColor(&TEXT_MUTED);
        draw_text(rt, &fonts.body, brush, s.no_bg_offenders, rc(inner_l, y + 10.0, inner_r, y + 36.0));
        return;
    }

    let row_h = 34.0;
    let max_rows = ((rect.bottom - 14.0 - y) / row_h).floor().max(1.0) as usize;

    for proc_info in state.split.top_bg_offenders.iter().take(max_rows) {
        let row_r = rc(inner_l - 4.0, y, inner_r + 4.0, y + row_h - 4.0);
        if state.hover_rect_matches(row_r) {
            brush.SetColor(&with_alpha(BG_ELEVATED, 0.7));
            rt.FillRoundedRectangle(&rr(row_r, 6.0), brush);
        }

        let label = proc_info.display_label();
        brush.SetColor(&TEXT_PRIMARY);
        draw_text(
            rt,
            &fonts.body,
            brush,
            &label,
            rc(inner_l + 2.0, row_r.top, col_cpu_r - 56.0, row_r.bottom),
        );

        let cpu_c = if proc_info.cpu_pct >= 5.0 {
            ACCENT_AMBER
        } else {
            TEXT_SECONDARY
        };
        brush.SetColor(&cpu_c);
        draw_tabular_text(
            rt,
            dwrite,
            fonts,
            &fonts.small_right,
            brush,
            &format!("{:.1}%", proc_info.cpu_pct),
            rc(col_cpu_r - 52.0, row_r.top, col_cpu_r, row_r.bottom),
        );

        let gpu_c = if proc_info.gpu_pct >= 5.0 {
            ACCENT_AMBER
        } else {
            TEXT_MUTED
        };
        brush.SetColor(&gpu_c);
        draw_tabular_text(
            rt,
            dwrite,
            fonts,
            &fonts.small_right,
            brush,
            &format!("{:.0}%", proc_info.gpu_pct),
            rc(col_gpu_r - 52.0, row_r.top, col_gpu_r, row_r.bottom),
        );

        brush.SetColor(&TEXT_SECONDARY);
        draw_tabular_text(
            rt,
            dwrite,
            fonts,
            &fonts.small_right,
            brush,
            &fmt_mb_or_gb(proc_info.ram_bytes),
            rc(col_ram_r - 62.0, row_r.top, col_ram_r, row_r.bottom),
        );

        // Safe 2-click End pill (kills all non-protected PIDs in this grouped app)
        let is_confirm = state.confirm_kill_key.as_deref() == Some(proc_info.key.as_str());
        let btn_r = rc(inner_r - col_action_w, row_r.top + 3.0, inner_r, row_r.bottom - 3.0);
        let hover_btn = state.hover_rect_matches(btn_r);
        brush.SetColor(&if is_confirm {
            with_alpha(ACCENT_ROSE, 0.28)
        } else if hover_btn {
            BORDER_ACTIVE
        } else {
            BG_ELEVATED
        });
        rt.FillRoundedRectangle(&rr(btn_r, 6.0), brush);
        brush.SetColor(&if is_confirm {
            ACCENT_ROSE
        } else {
            TEXT_SECONDARY
        });
        draw_text(
            rt,
            &fonts.tiny_bold_center,
            brush,
            if is_confirm { s.confirm_btn } else { s.end_btn },
            btn_r,
        );
        hits.push(HitZone {
            rect: btn_r,
            action: HitAction::KillProcessGroup {
                key: proc_info.key.clone(),
                name: proc_info.name.clone(),
                pids: proc_info.pids.clone(),
            },
        });

        y += row_h;
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_session_content(
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
    hits: &mut Vec<HitZone>,
) {
    let inner_l = rect.left + 18.0;
    let inner_r = rect.right - 18.0;

    brush.SetColor(&TEXT_PRIMARY);
    draw_text(rt, &fonts.card_title, brush, s.session_title, rc(inner_l, rect.top + 16.0, inner_l + 220.0, rect.top + 36.0));

    let reset_r = rc(inner_r - 76.0, rect.top + 14.0, inner_r, rect.top + 38.0);
    draw_pill_btn(rt, fonts, brush, reset_r, s.reset_btn, false, state.hover_rect_matches(reset_r));
    hits.push(HitZone {
        rect: reset_r,
        action: HitAction::ResetSession,
    });

    let Some(ref sum) = state.session else {
        brush.SetColor(&TEXT_MUTED);
        draw_text(rt, &fonts.wrap_small, brush, s.session_empty, rc(inner_l, rect.top + 60.0, inner_r, rect.bottom - 20.0));
        return;
    };

    let mut y = rect.top + 48.0;
    brush.SetColor(&TEXT_PRIMARY);
    draw_text(rt, &fonts.title, brush, &sum.game_name, rc(inner_l, y, inner_r - 120.0, y + 26.0));
    let badge_c = if sum.is_active { ACCENT_EMERALD } else { TEXT_MUTED };
    draw_small_badge(rt, fonts, brush, if sum.is_active { s.session_active } else { s.session_ended }, badge_c, inner_r, y + 4.0);
    y += 32.0;

    brush.SetColor(&TEXT_SECONDARY);
    draw_text(
        rt,
        &fonts.small,
        brush,
        &format!("{}: {}", s.session_duration, fmt_duration(sum.duration.as_secs())),
        rc(inner_l, y, inner_r, y + 18.0),
    );
    y += 28.0;

    // Metric table: Avg vs Peak
    let avg_r = inner_r - 110.0;
    brush.SetColor(&TEXT_MUTED);
    draw_text(rt, &fonts.tiny_bold, brush, s.session_avg, rc(avg_r - 80.0, y, avg_r, y + 18.0));
    draw_text(rt, &fonts.tiny_bold, brush, s.session_peak, rc(inner_r - 80.0, y, inner_r, y + 18.0));
    y += 22.0;

    let metrics: Vec<(&str, String, String)> = vec![
        ("CPU %", format!("{:.1}%", sum.avg_cpu_pct), format!("{:.1}%", sum.max_cpu_pct)),
        ("CPU GHz", format!("{:.2} GHz", sum.avg_cpu_clock_mhz / 1000.0), format!("{:.2} GHz", sum.max_cpu_clock_mhz / 1000.0)),
        (
            "CPU Temp",
            sum.avg_cpu_temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "--".to_string()),
            sum.max_cpu_temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "--".to_string()),
        ),
        ("GPU %", format!("{:.1}%", sum.avg_gpu_pct), format!("{:.1}%", sum.max_gpu_pct)),
        (
            "GPU Temp",
            sum.avg_gpu_temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "--".to_string()),
            sum.max_gpu_temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "--".to_string()),
        ),
        (
            "GPU Clock",
            sum.avg_gpu_clock_mhz.map(|c| format!("{c:.0} MHz")).unwrap_or_else(|| "--".to_string()),
            sum.max_gpu_clock_mhz.map(|c| format!("{c} MHz")).unwrap_or_else(|| "--".to_string()),
        ),
        ("RAM", fmt_gb(sum.avg_ram_used_bytes), fmt_gb(sum.max_ram_used_bytes)),
        (s.session_bg_waste, format!("{:.1}%", sum.avg_bg_cpu_pct), format!("{:.1}%", sum.max_bg_cpu_pct)),
    ];

    for (lbl, avg, peak) in metrics {
        brush.SetColor(&TEXT_SECONDARY);
        draw_text(rt, &fonts.body, brush, lbl, rc(inner_l, y, avg_r - 88.0, y + 24.0));
        brush.SetColor(&TEXT_PRIMARY);
        draw_tabular_text(rt, dwrite, fonts, &fonts.small_right, brush, &avg, rc(avg_r - 82.0, y, avg_r, y + 24.0));
        brush.SetColor(&ACCENT_CYAN);
        draw_tabular_text(rt, dwrite, fonts, &fonts.small_right, brush, &peak, rc(inner_r - 82.0, y, inner_r, y + 24.0));
        y += 26.0;
    }

    if !sum.top_offenders.is_empty() && y + 40.0 < rect.bottom {
        y += 10.0;
        brush.SetColor(&BORDER_SUBTLE);
        rt.DrawLine(pt(inner_l, y), pt(inner_r, y), brush, 1.0, None);
        y += 10.0;
        brush.SetColor(&TEXT_SECONDARY);
        draw_text(rt, &fonts.card_title, brush, s.session_top_offenders, rc(inner_l, y, inner_r, y + 22.0));
        y += 24.0;
        for off in &sum.top_offenders {
            if y + 24.0 > rect.bottom - 10.0 {
                break;
            }
            brush.SetColor(&TEXT_PRIMARY);
            draw_text(rt, &fonts.small, brush, &off.name, rc(inner_l, y, inner_r - 130.0, y + 22.0));
            brush.SetColor(&ACCENT_AMBER);
            draw_tabular_text(
                rt,
                dwrite,
                fonts,
                &fonts.small_right,
                brush,
                &format!("{:.1}%  {}", off.peak_cpu_pct, fmt_mb_or_gb(off.peak_ram_bytes)),
                rc(inner_r - 130.0, y, inner_r, y + 22.0),
            );
            y += 24.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_peripherals_card(
    rt: &ID2D1HwndRenderTarget,
    dwrite: &IDWriteFactory,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    rect: D2D_RECT_F,
    cols: usize,
    hits: &mut Vec<HitZone>,
) {
    draw_card_bg(rt, brush, rect);
    let inner_l = rect.left + 16.0;
    let inner_r = rect.right - 16.0;

    brush.SetColor(&TEXT_PRIMARY);
    draw_text(rt, &fonts.card_title, brush, s.peripherals_title, rc(inner_l, rect.top + 14.0, inner_l + 180.0, rect.top + 34.0));

    let ref_r = rc(inner_r - 78.0, rect.top + 12.0, inner_r, rect.top + 36.0);
    draw_pill_btn(rt, fonts, brush, ref_r, s.refresh, false, state.hover_rect_matches(ref_r));
    hits.push(HitZone {
        rect: ref_r,
        action: HitAction::RefreshBatteries,
    });

    let y0 = rect.top + 48.0;
    if state.devices.is_empty() {
        brush.SetColor(&TEXT_MUTED);
        draw_text(rt, &fonts.wrap_small, brush, s.no_peripherals, rc(inner_l, y0 + 4.0, inner_r, rect.bottom - 14.0));
        return;
    }

    let cols = cols.max(1);
    let gap = 10.0;
    let card_w = (inner_r - inner_l - gap * (cols.saturating_sub(1)) as f32) / cols as f32;
    let card_h = 74.0;

    for (idx, dev) in state.devices.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x = inner_l + col as f32 * (card_w + gap);
        let y = y0 + row as f32 * (card_h + gap);
        if y + card_h > rect.bottom - 8.0 {
            break;
        }
        let dr = rc(x, y, x + card_w, y + card_h);
        let bc = battery_color(dev.percentage, dev.is_charging, state.low_battery_threshold);
        let is_low = !dev.is_charging && dev.percentage <= state.low_battery_threshold;

        brush.SetColor(&BG_ELEVATED);
        rt.FillRoundedRectangle(&rr(dr, 10.0), brush);
        if is_low {
            brush.SetColor(&with_alpha(bc, 0.55));
            rt.DrawRoundedRectangle(&rr(dr, 10.0), brush, 1.0, None);
        }

        // Vector peripheral icon
        draw_device_icon(rt, brush, dev.device_type, pt(dr.left + 18.0, dr.top + 24.0), bc);

        // Name & percentage
        brush.SetColor(&TEXT_PRIMARY);
        draw_text(rt, &fonts.small_medium, brush, &dev.name, rc(dr.left + 36.0, dr.top + 10.0, dr.right - 52.0, dr.top + 30.0));
        brush.SetColor(&bc);
        draw_tabular_text(
            rt,
            dwrite,
            fonts,
            &fonts.body_right,
            brush,
            &format!("{}%", dev.percentage),
            rc(dr.right - 52.0, dr.top + 8.0, dr.right - 12.0, dr.top + 32.0),
        );

        // Battery bar
        draw_single_bar(
            rt,
            brush,
            rc(dr.left + 12.0, dr.top + 42.0, dr.right - 12.0, dr.top + 48.0),
            dev.percentage as f32 / 100.0,
            bc,
        );

        // Status subtitle
        let status = if dev.is_charging {
            s.charging.to_string()
        } else if dev.is_asleep {
            s.asleep.to_string()
        } else if let Some(mins) = dev.estimated_minutes_left {
            let h = mins / 60;
            let m = mins % 60;
            if h > 0 {
                format!("~{h}h {m:02}m")
            } else {
                format!("~{m}m")
            }
        } else {
            dev.device_type.display_name().to_string()
        };
        brush.SetColor(&TEXT_MUTED);
        draw_text(rt, &fonts.tiny, brush, &status, rc(dr.left + 12.0, dr.top + 52.0, dr.right - 12.0, dr.bottom - 6.0));
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_optimize_popover(
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
) {
    // Scrim backdrop closes popover on click
    brush.SetColor(&BG_SCRIM);
    rt.FillRectangle(&rc(0.0, 0.0, w, h), brush);
    hits.push(HitZone {
        rect: rc(0.0, 0.0, w, h),
        action: HitAction::ClosePopover,
    });

    let pw = (w - 48.0).clamp(360.0, 560.0);
    let ph = (h - 80.0).clamp(420.0, 620.0);
    let px = ((w - pw) / 2.0).round();
    let py = ((h - ph) / 2.0).round();
    let card = rc(px, py, px + pw, py + ph);

    brush.SetColor(&BG_CARD);
    rt.FillRoundedRectangle(&rr(card, 14.0), brush);
    brush.SetColor(&BORDER_ACTIVE);
    rt.DrawRoundedRectangle(&rr(card, 14.0), brush, 1.0, None);
    hits.push(HitZone {
        rect: card,
        action: HitAction::Noop,
    });

    let l = card.left + 20.0;
    let r = card.right - 20.0;
    let mut y = card.top + 18.0;

    brush.SetColor(&TEXT_PRIMARY);
    draw_text(rt, &fonts.title, brush, s.opt_title, rc(l, y, r, y + 26.0));
    y += 26.0;
    brush.SetColor(&TEXT_SECONDARY);
    draw_text(rt, &fonts.small, brush, s.opt_subtitle, rc(l, y, r, y + 20.0));
    y += 30.0;

    // Candidate list area
    let list_bottom = card.bottom - 166.0;
    if state.optimize_plan.is_empty() {
        brush.SetColor(&TEXT_MUTED);
        draw_text(rt, &fonts.small, brush, s.opt_none_detected, rc(l, y + 8.0, r, y + 32.0));
    } else {
        for (cat, title) in [
            (OptimizeCategory::SafeBloat, s.opt_safe_section),
            (OptimizeCategory::AppsAndBrowsers, s.opt_apps_section),
        ] {
            let any = state.optimize_plan.iter().any(|c| c.category == cat);
            if !any || y + 26.0 > list_bottom {
                continue;
            }
            brush.SetColor(&TEXT_MUTED);
            draw_text(rt, &fonts.tiny_bold, brush, title, rc(l, y, r, y + 18.0));
            y += 22.0;

            for (idx, cand) in state.optimize_plan.iter().enumerate() {
                if cand.category != cat {
                    continue;
                }
                if y + 28.0 > list_bottom {
                    break;
                }
                let row_r = rc(l - 4.0, y, r + 4.0, y + 28.0);
                if state.hover_rect_matches(row_r) {
                    brush.SetColor(&BG_ELEVATED);
                    rt.FillRoundedRectangle(&rr(row_r, 6.0), brush);
                }
                draw_checkbox(rt, brush, l + 2.0, y + 6.0, cand.selected, ACCENT_EMERALD);
                brush.SetColor(&TEXT_PRIMARY);
                draw_text(rt, &fonts.small_medium, brush, &cand.group_name, rc(l + 26.0, y, r - 120.0, y + 28.0));
                brush.SetColor(&TEXT_SECONDARY);
                draw_tabular_text(
                    rt,
                    dwrite,
                    fonts,
                    &fonts.small_right,
                    brush,
                    &format!("{:.0}%  {}", cand.cpu_pct, fmt_mb_or_gb(cand.ram_bytes)),
                    rc(r - 120.0, y, r - 4.0, y + 28.0),
                );
                hits.push(HitZone {
                    rect: row_r,
                    action: HitAction::ToggleOptimizeCandidate(idx),
                });
                y += 30.0;
            }
            y += 6.0;
        }
    }

    // System tweak checkboxes
    let mut oy = card.bottom - 156.0;
    brush.SetColor(&BORDER_SUBTLE);
    rt.DrawLine(pt(l, oy - 8.0), pt(r, oy - 8.0), brush, 1.0, None);

    let toggles = [
        (state.optimize_options.boost_priority, s.opt_boost_prio, HitAction::ToggleOptBoostPriority),
        (state.optimize_options.trim_ram, s.opt_trim_ram, HitAction::ToggleOptTrimRam),
        (state.optimize_options.high_perf_power, s.opt_high_perf, HitAction::ToggleOptHighPerf),
    ];
    for (checked, label, action) in toggles {
        let tr = rc(l, oy, r, oy + 26.0);
        draw_checkbox(rt, brush, l + 2.0, oy + 5.0, checked, ACCENT_CYAN);
        brush.SetColor(&TEXT_PRIMARY);
        draw_text(rt, &fonts.small, brush, label, rc(l + 26.0, oy, r, oy + 26.0));
        hits.push(HitZone { rect: tr, action });
        oy += 28.0;
    }

    // Footer buttons + estimated RAM freed
    let est_ram: u64 = state
        .optimize_plan
        .iter()
        .filter(|c| c.selected)
        .map(|c| c.ram_bytes)
        .sum();
    let fy = card.bottom - 52.0;
    brush.SetColor(&ACCENT_EMERALD);
    draw_tabular_text(
        rt,
        dwrite,
        fonts,
        &fonts.small_medium,
        brush,
        &format!("{}: ~{}", s.opt_est_free, fmt_mb_or_gb(est_ram)),
        rc(l, fy, l + 190.0, fy + 34.0),
    );

    let apply_r = rc(r - 146.0, fy, r, fy + 34.0);
    draw_accent_pill(rt, fonts, brush, apply_r, s.opt_apply, ACCENT_EMERALD, state.hover_rect_matches(apply_r));
    hits.push(HitZone {
        rect: apply_r,
        action: HitAction::ApplyOptimization,
    });

    let cancel_r = rc(apply_r.left - 96.0, fy, apply_r.left - 10.0, fy + 34.0);
    draw_pill_btn(rt, fonts, brush, cancel_r, s.opt_cancel, false, state.hover_rect_matches(cancel_r));
    hits.push(HitZone {
        rect: cancel_r,
        action: HitAction::ClosePopover,
    });
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_picker_popover(
    dwrite: &IDWriteFactory,
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
) {
    brush.SetColor(&BG_SCRIM);
    rt.FillRectangle(&rc(0.0, 0.0, w, h), brush);
    hits.push(HitZone {
        rect: rc(0.0, 0.0, w, h),
        action: HitAction::ClosePopover,
    });

    let pw = (w - 48.0).clamp(320.0, 440.0);
    let ph = (h - 100.0).clamp(260.0, 440.0);
    let px = ((w - pw) / 2.0).round();
    let py = ((h - ph) / 2.0).round();
    let card = rc(px, py, px + pw, py + ph);

    brush.SetColor(&BG_CARD);
    rt.FillRoundedRectangle(&rr(card, 14.0), brush);
    brush.SetColor(&BORDER_ACTIVE);
    rt.DrawRoundedRectangle(&rr(card, 14.0), brush, 1.0, None);
    hits.push(HitZone {
        rect: card,
        action: HitAction::Noop,
    });

    let l = card.left + 18.0;
    let r = card.right - 18.0;
    let mut y = card.top + 16.0;

    brush.SetColor(&TEXT_PRIMARY);
    draw_text(rt, &fonts.card_title, brush, s.picker_title, rc(l, y, r, y + 24.0));
    y += 32.0;

    // Auto-detect option
    let auto_r = rc(l - 4.0, y, r + 4.0, y + 30.0);
    if state.hover_rect_matches(auto_r) {
        brush.SetColor(&BG_ELEVATED);
        rt.FillRoundedRectangle(&rr(auto_r, 6.0), brush);
    }
    brush.SetColor(&ACCENT_CYAN);
    draw_text(rt, &fonts.small_medium, brush, s.picker_auto, rc(l + 6.0, y, r - 6.0, y + 30.0));
    hits.push(HitZone {
        rect: auto_r,
        action: HitAction::SelectGameAuto,
    });
    y += 36.0;

    if state.split.picker_candidates.is_empty() {
        brush.SetColor(&TEXT_MUTED);
        draw_text(rt, &fonts.small, brush, s.picker_empty, rc(l, y, r, y + 24.0));
    } else {
        for p in &state.split.picker_candidates {
            if y + 30.0 > card.bottom - 14.0 {
                break;
            }
            let pr = rc(l - 4.0, y, r + 4.0, y + 30.0);
            if state.hover_rect_matches(pr) {
                brush.SetColor(&BG_ELEVATED);
                rt.FillRoundedRectangle(&rr(pr, 6.0), brush);
            }
            brush.SetColor(&TEXT_PRIMARY);
            draw_text(rt, &fonts.small, brush, &p.name, rc(l + 6.0, y, r - 110.0, y + 30.0));
            brush.SetColor(&TEXT_SECONDARY);
            draw_tabular_text(
                rt,
                dwrite,
                fonts,
                &fonts.small_right,
                brush,
                &format!("{:.0}%  {}", p.cpu_pct, fmt_mb_or_gb(p.ram_bytes)),
                rc(r - 110.0, y, r - 6.0, y + 30.0),
            );
            hits.push(HitZone {
                rect: pr,
                action: HitAction::SelectGameManual(p.pid),
            });
            y += 32.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_threshold_popover(
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    s: Strings,
    state: &UiViewState,
    w: f32,
    h: f32,
    hits: &mut Vec<HitZone>,
) {
    brush.SetColor(&BG_SCRIM);
    rt.FillRectangle(&rc(0.0, 0.0, w, h), brush);
    hits.push(HitZone {
        rect: rc(0.0, 0.0, w, h),
        action: HitAction::ClosePopover,
    });

    let pw = 310.0;
    let ph = 114.0;
    let px = ((w - pw) / 2.0).round();
    let py = ((h - ph) / 2.0).round();
    let card = rc(px, py, px + pw, py + ph);

    brush.SetColor(&BG_CARD);
    rt.FillRoundedRectangle(&rr(card, 14.0), brush);
    brush.SetColor(&BORDER_ACTIVE);
    rt.DrawRoundedRectangle(&rr(card, 14.0), brush, 1.0, None);
    hits.push(HitZone {
        rect: card,
        action: HitAction::Noop,
    });

    brush.SetColor(&TEXT_PRIMARY);
    draw_text(rt, &fonts.card_title, brush, s.threshold_title, rc(card.left + 18.0, card.top + 16.0, card.right - 18.0, card.top + 38.0));

    let values = [10u8, 15, 20, 25, 30];
    let gap = 8.0;
    let bw = (pw - 36.0 - gap * 4.0) / 5.0;
    let y0 = card.top + 54.0;
    for (i, val) in values.iter().enumerate() {
        let bx = card.left + 18.0 + i as f32 * (bw + gap);
        let br = rc(bx, y0, bx + bw, y0 + 36.0);
        let active = state.low_battery_threshold == *val;
        draw_pill_btn(rt, fonts, brush, br, &format!("{val}%"), active, state.hover_rect_matches(br));
        hits.push(HitZone {
            rect: br,
            action: HitAction::SetThreshold(*val),
        });
    }
}

unsafe fn draw_card_bg(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
) {
    brush.SetColor(&BG_CARD);
    rt.FillRoundedRectangle(&rr(rect, 12.0), brush);
    brush.SetColor(&BORDER_SUBTLE);
    rt.DrawRoundedRectangle(&rr(rect, 12.0), brush, 1.0, None);
}

unsafe fn draw_pill_btn(
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    label: &str,
    active: bool,
    hover: bool,
) {
    brush.SetColor(&if active {
        BORDER_ACTIVE
    } else if hover {
        BG_CARD_HOVER
    } else {
        BG_CARD
    });
    rt.FillRoundedRectangle(&rr(rect, 8.0), brush);
    brush.SetColor(&if active {
        with_alpha(ACCENT_CYAN, 0.55)
    } else {
        BORDER_SUBTLE
    });
    rt.DrawRoundedRectangle(&rr(rect, 8.0), brush, 1.0, None);
    brush.SetColor(&if active { TEXT_PRIMARY } else { TEXT_SECONDARY });
    draw_text(rt, &fonts.tiny_bold_center, brush, label, rect);
}

unsafe fn draw_accent_pill(
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    label: &str,
    accent: D2D1_COLOR_F,
    hover: bool,
) {
    brush.SetColor(&with_alpha(accent, if hover { 0.28 } else { 0.18 }));
    rt.FillRoundedRectangle(&rr(rect, 8.0), brush);
    brush.SetColor(&with_alpha(accent, 0.65));
    rt.DrawRoundedRectangle(&rr(rect, 8.0), brush, 1.0, None);
    brush.SetColor(&accent);
    draw_text(rt, &fonts.tiny_bold_center, brush, label, rect);
}

unsafe fn draw_small_badge(
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    label: &str,
    accent: D2D1_COLOR_F,
    right: f32,
    top: f32,
) {
    let w = (label.len() as f32 * 6.8 + 16.0).max(46.0);
    let r = rc(right - w, top, right, top + 20.0);
    brush.SetColor(&with_alpha(accent, 0.15));
    rt.FillRoundedRectangle(&rr(r, 6.0), brush);
    brush.SetColor(&accent);
    draw_text(rt, &fonts.tiny_bold_center, brush, label, r);
}

unsafe fn draw_inline_chip(
    rt: &ID2D1HwndRenderTarget,
    fonts: &Fonts,
    brush: &ID2D1SolidColorBrush,
    left: f32,
    top: f32,
    label: &str,
    accent: D2D1_COLOR_F,
) -> f32 {
    let w = (label.len() as f32 * 6.2 + 18.0).max(60.0);
    let r = rc(left, top, left + w, top + 22.0);
    brush.SetColor(&BG_ELEVATED);
    rt.FillRoundedRectangle(&rr(r, 6.0), brush);
    brush.SetColor(&accent);
    draw_text(rt, &fonts.tiny_bold_center, brush, label, r);
    w
}

unsafe fn draw_checkbox(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    x: f32,
    y: f32,
    checked: bool,
    accent: D2D1_COLOR_F,
) {
    let r = rc(x, y, x + 15.0, y + 15.0);
    if checked {
        brush.SetColor(&with_alpha(accent, 0.25));
        rt.FillRoundedRectangle(&rr(r, 4.0), brush);
        brush.SetColor(&accent);
        rt.DrawRoundedRectangle(&rr(r, 4.0), brush, 1.3, None);
        rt.DrawLine(pt(x + 3.5, y + 7.5), pt(x + 6.5, y + 10.5), brush, 1.8, None);
        rt.DrawLine(pt(x + 6.5, y + 10.5), pt(x + 11.5, y + 4.5), brush, 1.8, None);
    } else {
        brush.SetColor(&BG_ELEVATED);
        rt.FillRoundedRectangle(&rr(r, 4.0), brush);
        brush.SetColor(&BORDER_ACTIVE);
        rt.DrawRoundedRectangle(&rr(r, 4.0), brush, 1.1, None);
    }
}

unsafe fn draw_single_bar(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    frac: f32,
    color: D2D1_COLOR_F,
) {
    let rad = (rect.bottom - rect.top) / 2.0;
    brush.SetColor(&BG_TRACK);
    rt.FillRoundedRectangle(&rr(rect, rad), brush);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.005 {
        let w = (rect.right - rect.left) * f;
        let fill = rc(rect.left, rect.top, (rect.left + w).max(rect.left + rad * 2.0).min(rect.right), rect.bottom);
        brush.SetColor(&color);
        rt.FillRoundedRectangle(&rr(fill, rad), brush);
    }
}

unsafe fn draw_split_bar(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    game_val: f32,
    bg_val: f32,
    max_val: f32,
) {
    let rad = (rect.bottom - rect.top) / 2.0;
    let total_w = (rect.right - rect.left).max(1.0);
    brush.SetColor(&BG_TRACK);
    rt.FillRoundedRectangle(&rr(rect, rad), brush);

    let g_frac = (game_val / max_val).clamp(0.0, 1.0);
    let b_frac = (bg_val / max_val).clamp(0.0, 1.0 - g_frac);
    let mut x = rect.left;

    if g_frac > 0.004 {
        let gw = (total_w * g_frac).max(3.0).min(total_w);
        brush.SetColor(&ACCENT_CYAN);
        rt.FillRoundedRectangle(&rr(rc(x, rect.top, x + gw, rect.bottom), rad), brush);
        x += gw + 1.5;
    }
    if b_frac > 0.004 && x < rect.right {
        let bw = (total_w * b_frac).max(3.0).min(rect.right - x);
        brush.SetColor(&ACCENT_AMBER);
        rt.FillRoundedRectangle(&rr(rc(x, rect.top, x + bw, rect.bottom), rad), brush);
    }
}

unsafe fn draw_sparkline(
    factory: &ID2D1Factory,
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    rect: D2D_RECT_F,
    samples: &[f32],
    max_val: f32,
    accent: D2D1_COLOR_F,
) {
    let w = (rect.right - rect.left).max(1.0);
    let h = (rect.bottom - rect.top).max(1.0);

    // Subtle baseline
    brush.SetColor(&with_alpha(BORDER_SUBTLE, 0.9));
    rt.DrawLine(pt(rect.left, rect.bottom), pt(rect.right, rect.bottom), brush, 1.0, None);

    if samples.len() < 2 {
        return;
    }
    let step_x = w / 59.0;
    let offset_x = rect.right - (samples.len() - 1) as f32 * step_x;

    let Ok(line_geo) = factory.CreatePathGeometry() else {
        return;
    };
    let Ok(fill_geo) = factory.CreatePathGeometry() else {
        return;
    };

    if let (Ok(ls), Ok(fs)) = (line_geo.Open(), fill_geo.Open()) {
        let p0_y = rect.bottom - (samples[0] / max_val).clamp(0.0, 1.0) * h;
        let p0 = pt(offset_x, p0_y);
        ls.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
        fs.BeginFigure(pt(offset_x, rect.bottom), D2D1_FIGURE_BEGIN_FILLED);
        fs.AddLine(p0);

        for (i, &val) in samples.iter().enumerate().skip(1) {
            let x = offset_x + i as f32 * step_x;
            let y = rect.bottom - (val / max_val).clamp(0.0, 1.0) * h;
            let p = pt(x, y);
            ls.AddLine(p);
            fs.AddLine(p);
        }

        fs.AddLine(pt(rect.right, rect.bottom));
        ls.EndFigure(D2D1_FIGURE_END_OPEN);
        fs.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = ls.Close();
        let _ = fs.Close();

        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: with_alpha(accent, 0.28),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: with_alpha(accent, 0.01),
            },
        ];
        if let Ok(stop_col) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: pt(rect.left, rect.top),
                endPoint: pt(rect.left, rect.bottom),
            };
            let rt_base: &ID2D1RenderTarget = rt;
            if let Ok(grad) = rt_base.CreateLinearGradientBrush(&props, None, &stop_col) {
                rt.FillGeometry(&fill_geo, &grad, None);
            }
        }
        brush.SetColor(&accent);
        rt.DrawGeometry(&line_geo, brush, 1.8, None);
    }
}

unsafe fn draw_device_icon(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    kind: DeviceType,
    center: D2D_POINT_2F,
    color: D2D1_COLOR_F,
) {
    brush.SetColor(&color);
    let cx = center.x;
    let cy = center.y;
    match kind {
        DeviceType::Mouse => {
            rt.DrawRoundedRectangle(&rr(rc(cx - 5.5, cy - 8.0, cx + 5.5, cy + 8.0), 5.0), brush, 1.4, None);
            rt.DrawLine(pt(cx, cy - 5.0), pt(cx, cy - 1.0), brush, 1.4, None);
        }
        DeviceType::Keyboard => {
            rt.DrawRoundedRectangle(&rr(rc(cx - 8.5, cy - 5.5, cx + 8.5, cy + 5.5), 2.5), brush, 1.4, None);
            for dx in [-4.5f32, 0.0, 4.5] {
                rt.DrawLine(pt(cx + dx - 1.0, cy - 1.5), pt(cx + dx + 1.0, cy - 1.5), brush, 1.4, None);
            }
            rt.DrawLine(pt(cx - 4.0, cy + 2.2), pt(cx + 4.0, cy + 2.2), brush, 1.4, None);
        }
        DeviceType::Headset => {
            rt.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy - 1.0), radiusX: 7.0, radiusY: 7.0 }, brush, 1.4, None);
            rt.FillRoundedRectangle(&rr(rc(cx - 8.5, cy, cx - 5.0, cy + 7.0), 1.5), brush);
            rt.FillRoundedRectangle(&rr(rc(cx + 5.0, cy, cx + 8.5, cy + 7.0), 1.5), brush);
        }
        DeviceType::Gamepad => {
            rt.DrawRoundedRectangle(&rr(rc(cx - 9.0, cy - 5.0, cx + 9.0, cy + 5.5), 4.5), brush, 1.4, None);
            rt.DrawLine(pt(cx - 5.5, cy), pt(cx - 2.0, cy), brush, 1.4, None);
            rt.DrawLine(pt(cx - 3.75, cy - 1.75), pt(cx - 3.75, cy + 1.75), brush, 1.4, None);
            rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx + 4.2, cy - 0.8), radiusX: 1.3, radiusY: 1.3 }, brush);
        }
        _ => {
            rt.DrawRoundedRectangle(&rr(rc(cx - 6.0, cy - 7.5, cx + 6.0, cy + 7.5), 2.5), brush, 1.4, None);
            rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy + 4.5), radiusX: 1.0, radiusY: 1.0 }, brush);
        }
    }
}

unsafe fn draw_text(
    rt: &ID2D1HwndRenderTarget,
    fmt: &IDWriteTextFormat,
    brush: &ID2D1SolidColorBrush,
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
        DWRITE_MEASURING_MODE_NATURAL,
    );
}

unsafe fn draw_tabular_text(
    rt: &ID2D1HwndRenderTarget,
    dwrite: &IDWriteFactory,
    fonts: &Fonts,
    fmt: &IDWriteTextFormat,
    brush: &ID2D1SolidColorBrush,
    text: &str,
    rect: D2D_RECT_F,
) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let max_w = (rect.right - rect.left).max(1.0);
    let max_h = (rect.bottom - rect.top).max(1.0);
    if let Ok(layout) = dwrite.CreateTextLayout(&wide, fmt, max_w, max_h) {
        if let Some(ref typo) = fonts.tabular {
            let _ = layout.SetTypography(
                typo,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: wide.len() as u32,
                },
            );
        }
        rt.DrawTextLayout(pt(rect.left, rect.top), &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
    } else {
        rt.DrawText(&wide, fmt, &rect, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
}
