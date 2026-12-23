#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod battery;
mod config;
mod i18n;
mod processes;
mod telemetry;
mod ui;

fn main() {
    let _ = ui::run();
}
