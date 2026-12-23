pub mod toast;

pub use batterydock_core::{BatteryEngine, DeviceBattery, EngineConfig};
use crate::i18n::{strings, Lang};
use std::collections::HashSet;
use std::time::Duration;

#[derive(Default)]
pub struct LowBatteryTracker {
    alerted_ids: HashSet<String>,
}

impl LowBatteryTracker {
    /// Returns devices that just crossed below `threshold` and should trigger a notification.
    /// Uses a +5% hysteresis band and resets when charging so users do not get spammed.
    pub fn evaluate<'a>(
        &mut self,
        devices: &'a [DeviceBattery],
        threshold: u8,
    ) -> Vec<&'a DeviceBattery> {
        let mut newly_low = Vec::new();
        let reset_level = threshold.saturating_add(5);
        let mut present = HashSet::with_capacity(devices.len());

        for dev in devices {
            present.insert(dev.id.clone());
            if !dev.is_connected || dev.is_charging || dev.percentage > reset_level {
                self.alerted_ids.remove(&dev.id);
                continue;
            }
            if dev.percentage <= threshold && self.alerted_ids.insert(dev.id.clone()) {
                newly_low.push(dev);
            }
        }

        self.alerted_ids.retain(|id| present.contains(id));
        newly_low
    }
}

pub struct BatteryMonitor {
    engine: BatteryEngine,
    tracker: LowBatteryTracker,
}

impl BatteryMonitor {
    pub fn start() -> Self {
        let engine = BatteryEngine::start_with_config(EngineConfig {
            poll_interval: Duration::from_secs(15),
            disconnect_debounce_polls: 3,
            enable_intelligence: true,
            history_path: None,
        });
        Self {
            engine,
            tracker: LowBatteryTracker::default(),
        }
    }

    #[allow(dead_code)]
    pub fn latest_devices(&self) -> Vec<DeviceBattery> {
        self.engine.latest_battery_snapshot().devices
    }

    pub fn trigger_refresh(&self) {
        self.engine.trigger_refresh();
    }

    pub fn poll_and_notify(&mut self, threshold: u8, lang: Lang) -> Vec<DeviceBattery> {
        let devices = self.engine.latest_battery_snapshot().devices;
        let newly_low = self.tracker.evaluate(&devices, threshold);
        if !newly_low.is_empty() {
            let s = strings(lang);
            for dev in newly_low {
                let title = format!("{}: {}", s.low_battery_title, dev.name);
                let body = format!(
                    "{} {} {}%",
                    dev.name, s.low_battery_body_prefix, dev.percentage
                );
                toast::show_low_battery_toast(&title, &body);
            }
        }
        devices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use batterydock_core::{BatterySource, DeviceType};

    fn mk_dev(id: &str, pct: u8, charging: bool) -> DeviceBattery {
        DeviceBattery::new(
            id,
            "Test Mouse",
            DeviceType::Mouse,
            pct,
            charging,
            true,
            BatterySource::LogitechHidpp,
        )
    }

    #[test]
    fn low_battery_tracker_uses_hysteresis_and_resets_on_charge() {
        let mut tracker = LowBatteryTracker::default();

        // Above threshold -> no alert
        assert!(tracker.evaluate(&[mk_dev("m1", 25, false)], 20).is_empty());

        // Hits threshold -> alert once
        assert_eq!(tracker.evaluate(&[mk_dev("m1", 20, false)], 20).len(), 1);
        assert!(tracker.evaluate(&[mk_dev("m1", 19, false)], 20).is_empty());

        // Bounces within hysteresis band (21..=25) -> still suppressed
        assert!(tracker.evaluate(&[mk_dev("m1", 22, false)], 20).is_empty());

        // Rises above reset band (> 25) -> resets
        assert!(tracker.evaluate(&[mk_dev("m1", 30, false)], 20).is_empty());
        assert_eq!(tracker.evaluate(&[mk_dev("m1", 18, false)], 20).len(), 1);

        // Plugging in to charge resets alert state
        assert!(tracker.evaluate(&[mk_dev("m1", 18, true)], 20).is_empty());
        assert_eq!(tracker.evaluate(&[mk_dev("m1", 18, false)], 20).len(), 1);
    }
}
