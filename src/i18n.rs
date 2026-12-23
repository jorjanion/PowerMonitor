use crate::config::LanguageSetting;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Es,
    En,
}

impl Lang {
    pub fn resolve(setting: LanguageSetting) -> Self {
        match setting {
            LanguageSetting::Es => Lang::Es,
            LanguageSetting::En => Lang::En,
            LanguageSetting::Auto => detect_system_lang(),
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::Es => "ES",
            Lang::En => "EN",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Lang::Es => Lang::En,
            Lang::En => Lang::Es,
        }
    }

    pub fn to_setting(self) -> LanguageSetting {
        match self {
            Lang::Es => LanguageSetting::Es,
            Lang::En => LanguageSetting::En,
        }
    }
}

pub fn detect_system_lang() -> Lang {
    #[cfg(windows)]
    unsafe {
        let lang_id = windows::Win32::Globalization::GetUserDefaultUILanguage();
        let primary = lang_id & 0x03FF;
        if primary == 0x0A {
            Lang::Es
        } else {
            Lang::En
        }
    }
    #[cfg(not(windows))]
    {
        Lang::En
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Strings {
    pub app_name: &'static str,
    pub no_game: &'static str,
    pub auto_badge: &'static str,
    pub manual_badge: &'static str,
    pub optimize: &'static str,
    pub restore: &'static str,
    pub optimized_badge: &'static str,
    pub tab_live: &'static str,
    pub tab_session: &'static str,
    pub compact: &'static str,
    pub expand: &'static str,
    pub alerts: &'static str,
    pub cpu: &'static str,
    pub gpu: &'static str,
    pub ram: &'static str,
    pub vram: &'static str,
    pub clock: &'static str,
    pub mem_clock: &'static str,
    pub fan: &'static str,
    pub power: &'static str,
    pub temp: &'static str,
    pub cooling_ram: &'static str,
    pub mobo_fans: &'static str,
    pub no_cpu_sensor: &'static str,
    pub self_usage: &'static str,
    pub game_vs_bg: &'static str,
    pub game_label: &'static str,
    pub bg_label: &'static str,
    pub free_label: &'static str,
    pub top_bg_processes: &'static str,
    pub col_process: &'static str,
    pub col_cpu: &'static str,
    pub col_gpu: &'static str,
    pub col_ram: &'static str,
    pub end_btn: &'static str,
    pub confirm_btn: &'static str,
    pub no_bg_offenders: &'static str,
    pub session_title: &'static str,
    pub session_empty: &'static str,
    pub session_active: &'static str,
    pub session_ended: &'static str,
    pub session_duration: &'static str,
    pub session_avg: &'static str,
    pub session_peak: &'static str,
    pub session_bg_waste: &'static str,
    pub session_top_offenders: &'static str,
    pub reset_btn: &'static str,
    pub peripherals_title: &'static str,
    pub refresh: &'static str,
    pub no_peripherals: &'static str,
    pub charging: &'static str,
    pub asleep: &'static str,
    pub low_battery_title: &'static str,
    pub low_battery_body_prefix: &'static str,
    pub picker_title: &'static str,
    pub picker_auto: &'static str,
    pub picker_empty: &'static str,
    pub threshold_title: &'static str,
    pub opt_title: &'static str,
    pub opt_subtitle: &'static str,
    pub opt_safe_section: &'static str,
    pub opt_apps_section: &'static str,
    pub opt_none_detected: &'static str,
    pub opt_boost_prio: &'static str,
    pub opt_trim_ram: &'static str,
    pub opt_high_perf: &'static str,
    pub opt_apply: &'static str,
    pub opt_cancel: &'static str,
    pub opt_est_free: &'static str,
    pub opt_done_prefix: &'static str,
    pub opt_restored: &'static str,
}

pub fn strings(lang: Lang) -> Strings {
    match lang {
        Lang::Es => ES,
        Lang::En => EN,
    }
}

pub const ES: Strings = Strings {
    app_name: "PowerMonitor",
    no_game: "Sin juego activo",
    auto_badge: "AUTO",
    manual_badge: "MANUAL",
    optimize: "Optimizar",
    restore: "Restaurar",
    optimized_badge: "Optimizado",
    tab_live: "En vivo",
    tab_session: "Sesión",
    compact: "Compacto",
    expand: "Expandir",
    alerts: "Alerta",
    cpu: "CPU",
    gpu: "GPU",
    ram: "RAM",
    vram: "VRAM",
    clock: "Reloj",
    mem_clock: "Mem",
    fan: "Vent",
    power: "Consumo",
    temp: "Temp",
    cooling_ram: "RAM y Refrigeración",
    mobo_fans: "Placa / Caja",
    no_cpu_sensor: "Activa HWiNFO o LHM para temp CPU y vent placa",
    self_usage: "PowerMonitor",
    game_vs_bg: "Juego vs Segundo plano",
    game_label: "Juego",
    bg_label: "Fondo",
    free_label: "Libre",
    top_bg_processes: "Mayor consumo en segundo plano",
    col_process: "PROCESO",
    col_cpu: "CPU",
    col_gpu: "GPU",
    col_ram: "RAM",
    end_btn: "Cerrar",
    confirm_btn: "¿Seguro?",
    no_bg_offenders: "Todo despejado en segundo plano.",
    session_title: "Resumen de sesión",
    session_empty: "Abre un juego para empezar a registrar estadísticas en memoria.",
    session_active: "EN CURSO",
    session_ended: "FINALIZADA",
    session_duration: "Duración",
    session_avg: "Media",
    session_peak: "Pico",
    session_bg_waste: "Desperdicio en fondo",
    session_top_offenders: "Procesos que más molestaron",
    reset_btn: "Reiniciar",
    peripherals_title: "Periféricos",
    refresh: "Actualizar",
    no_peripherals: "No se detectaron periféricos inalámbricos compatibles.",
    charging: "Cargando",
    asleep: "Reposo",
    low_battery_title: "Batería baja",
    low_battery_body_prefix: "queda al",
    picker_title: "Seleccionar juego o proceso",
    picker_auto: "Detección automática",
    picker_empty: "No hay procesos con ventana o GPU activos.",
    threshold_title: "Umbral de batería baja",
    opt_title: "Optimizar para jugar",
    opt_subtitle: "Cierra procesos prescindibles y libera recursos sin tocar el sistema.",
    opt_safe_section: "Limpieza segura (recomendado)",
    opt_apps_section: "Navegadores y apps de voz (opcional)",
    opt_none_detected: "No hay procesos innecesarios detectados ahora mismo.",
    opt_boost_prio: "Subir prioridad del juego y bajar procesos de fondo",
    opt_trim_ram: "Liberar RAM en espera de procesos en segundo plano",
    opt_high_perf: "Activar plan de energía de Alto rendimiento",
    opt_apply: "Optimizar ahora",
    opt_cancel: "Cancelar",
    opt_est_free: "A liberar",
    opt_done_prefix: "Optimizado",
    opt_restored: "Prioridades y energía restauradas",
};

pub const EN: Strings = Strings {
    app_name: "PowerMonitor",
    no_game: "No active game",
    auto_badge: "AUTO",
    manual_badge: "MANUAL",
    optimize: "Optimize",
    restore: "Restore",
    optimized_badge: "Optimized",
    tab_live: "Live",
    tab_session: "Session",
    compact: "Compact",
    expand: "Expand",
    alerts: "Alert",
    cpu: "CPU",
    gpu: "GPU",
    ram: "RAM",
    vram: "VRAM",
    clock: "Clock",
    mem_clock: "Mem",
    fan: "Fan",
    power: "Power",
    temp: "Temp",
    cooling_ram: "RAM & Cooling",
    mobo_fans: "Board / Case",
    no_cpu_sensor: "Enable HWiNFO or LHM for CPU temp and board fans",
    self_usage: "PowerMonitor",
    game_vs_bg: "Game vs Background",
    game_label: "Game",
    bg_label: "Background",
    free_label: "Free",
    top_bg_processes: "Top background consumers",
    col_process: "PROCESS",
    col_cpu: "CPU",
    col_gpu: "GPU",
    col_ram: "RAM",
    end_btn: "End",
    confirm_btn: "Sure?",
    no_bg_offenders: "Background looks clean.",
    session_title: "Session summary",
    session_empty: "Launch a game to start recording in-memory stats.",
    session_active: "ACTIVE",
    session_ended: "ENDED",
    session_duration: "Duration",
    session_avg: "Avg",
    session_peak: "Peak",
    session_bg_waste: "Background waste",
    session_top_offenders: "Top offenders during session",
    reset_btn: "Reset",
    peripherals_title: "Peripherals",
    refresh: "Refresh",
    no_peripherals: "No compatible wireless peripherals detected.",
    charging: "Charging",
    asleep: "Sleeping",
    low_battery_title: "Low battery",
    low_battery_body_prefix: "is at",
    picker_title: "Pick game or process",
    picker_auto: "Auto-detect",
    picker_empty: "No active windowed or GPU processes found.",
    threshold_title: "Low battery alert threshold",
    opt_title: "Optimize for gaming",
    opt_subtitle: "Closes non-essential clutter and frees resources safely.",
    opt_safe_section: "Safe cleanup (recommended)",
    opt_apps_section: "Browsers and voice apps (optional)",
    opt_none_detected: "No unnecessary background processes detected right now.",
    opt_boost_prio: "Boost game priority and lower background apps",
    opt_trim_ram: "Trim standby RAM from background processes",
    opt_high_perf: "Switch to High performance power plan",
    opt_apply: "Optimize now",
    opt_cancel: "Cancel",
    opt_est_free: "Est. free",
    opt_done_prefix: "Optimized",
    opt_restored: "Priorities and power plan restored",
};

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_clean(s: &Strings) {
        let fields = [
            s.app_name,
            s.no_game,
            s.auto_badge,
            s.manual_badge,
            s.optimize,
            s.restore,
            s.optimized_badge,
            s.tab_live,
            s.tab_session,
            s.compact,
            s.expand,
            s.alerts,
            s.cpu,
            s.gpu,
            s.ram,
            s.vram,
            s.clock,
            s.mem_clock,
            s.fan,
            s.power,
            s.temp,
            s.cooling_ram,
            s.mobo_fans,
            s.no_cpu_sensor,
            s.self_usage,
            s.game_vs_bg,
            s.game_label,
            s.bg_label,
            s.free_label,
            s.top_bg_processes,
            s.col_process,
            s.col_cpu,
            s.col_gpu,
            s.col_ram,
            s.end_btn,
            s.confirm_btn,
            s.no_bg_offenders,
            s.session_title,
            s.session_empty,
            s.session_active,
            s.session_ended,
            s.session_duration,
            s.session_avg,
            s.session_peak,
            s.session_bg_waste,
            s.session_top_offenders,
            s.reset_btn,
            s.peripherals_title,
            s.refresh,
            s.no_peripherals,
            s.charging,
            s.asleep,
            s.low_battery_title,
            s.low_battery_body_prefix,
            s.picker_title,
            s.picker_auto,
            s.picker_empty,
            s.threshold_title,
            s.opt_title,
            s.opt_subtitle,
            s.opt_safe_section,
            s.opt_apps_section,
            s.opt_none_detected,
            s.opt_boost_prio,
            s.opt_trim_ram,
            s.opt_high_perf,
            s.opt_apply,
            s.opt_cancel,
            s.opt_est_free,
            s.opt_done_prefix,
            s.opt_restored,
        ];
        for f in fields {
            assert!(!f.is_empty(), "empty localized string found");
            assert!(!f.contains('\u{2014}'), "em dash found in: {f}");
        }
    }

    #[test]
    fn all_strings_present_and_clean() {
        assert_clean(&ES);
        assert_clean(&EN);
    }

    #[test]
    fn lang_toggle_round_trip() {
        assert_eq!(Lang::Es.toggled(), Lang::En);
        assert_eq!(Lang::En.toggled(), Lang::Es);
    }
}
