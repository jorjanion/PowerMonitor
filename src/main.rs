#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
mod battery;
#[allow(dead_code)]
mod config;
#[allow(dead_code)]
mod i18n;
#[allow(dead_code)]
mod processes;
#[allow(dead_code)]
mod telemetry;

fn main() {
    let _ = config::AppConfig::default();
    let _ = i18n::strings(i18n::detect_system_lang());
}
