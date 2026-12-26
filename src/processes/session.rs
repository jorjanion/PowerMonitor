use super::game_detect::ResourceSplit;
use crate::telemetry::HardwareSnapshot;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct SessionOffender {
    pub name: String,
    pub peak_cpu_pct: f32,
    pub peak_gpu_pct: f32,
    pub peak_ram_bytes: u64,
    pub total_impact: f64,
}

#[derive(Debug, Clone)]
pub struct SessionSummary {
    pub game_name: String,
    pub is_active: bool,
    pub duration: Duration,
    #[allow(dead_code)]
    pub samples: u64,
    pub avg_cpu_pct: f32,
    pub max_cpu_pct: f32,
    pub avg_cpu_clock_mhz: f32,
    pub max_cpu_clock_mhz: f32,
    #[allow(dead_code)]
    pub avg_cpu_temp_c: Option<f32>,
    #[allow(dead_code)]
    pub max_cpu_temp_c: Option<f32>,
    pub avg_gpu_pct: f32,
    pub max_gpu_pct: f32,
    pub avg_gpu_temp_c: Option<f32>,
    pub max_gpu_temp_c: Option<f32>,
    pub avg_gpu_clock_mhz: Option<f32>,
    pub max_gpu_clock_mhz: Option<u32>,
    #[allow(dead_code)]
    pub max_gpu_fan_rpm: Option<u32>,
    pub avg_ram_used_bytes: u64,
    pub max_ram_used_bytes: u64,
    pub avg_bg_cpu_pct: f32,
    pub max_bg_cpu_pct: f32,
    #[allow(dead_code)]
    pub avg_bg_ram_bytes: u64,
    pub top_offenders: Vec<SessionOffender>,
}

struct RunningSession {
    game_pid: u32,
    game_name: String,
    started_at: Instant,
    samples: u64,
    sum_cpu_pct: f64,
    max_cpu_pct: f32,
    sum_cpu_clock: f64,
    max_cpu_clock: f32,
    sum_cpu_temp: f64,
    count_cpu_temp: u64,
    max_cpu_temp: f32,
    sum_gpu_pct: f64,
    max_gpu_pct: f32,
    sum_gpu_temp: f64,
    count_gpu_temp: u64,
    max_gpu_temp: f32,
    sum_gpu_clock: f64,
    count_gpu_clock: u64,
    max_gpu_clock: u32,
    max_gpu_fan_rpm: u32,
    sum_ram_used: f64,
    max_ram_used: u64,
    sum_bg_cpu: f64,
    max_bg_cpu: f32,
    sum_bg_ram: f64,
    offenders: HashMap<String, SessionOffender>,
}

impl RunningSession {
    fn new(game_pid: u32, game_name: String) -> Self {
        Self {
            game_pid,
            game_name,
            started_at: Instant::now(),
            samples: 0,
            sum_cpu_pct: 0.0,
            max_cpu_pct: 0.0,
            sum_cpu_clock: 0.0,
            max_cpu_clock: 0.0,
            sum_cpu_temp: 0.0,
            count_cpu_temp: 0,
            max_cpu_temp: 0.0,
            sum_gpu_pct: 0.0,
            max_gpu_pct: 0.0,
            sum_gpu_temp: 0.0,
            count_gpu_temp: 0,
            max_gpu_temp: 0.0,
            sum_gpu_clock: 0.0,
            count_gpu_clock: 0,
            max_gpu_clock: 0,
            max_gpu_fan_rpm: 0,
            sum_ram_used: 0.0,
            max_ram_used: 0,
            sum_bg_cpu: 0.0,
            max_bg_cpu: 0.0,
            sum_bg_ram: 0.0,
            offenders: HashMap::new(),
        }
    }

    fn record(&mut self, hw: &HardwareSnapshot, split: &ResourceSplit) {
        self.samples += 1;
        let cpu = hw.cpu_ram.cpu_pct;
        self.sum_cpu_pct += cpu as f64;
        self.max_cpu_pct = self.max_cpu_pct.max(cpu);

        let clock = hw.cpu_ram.cpu_clock_mhz;
        self.sum_cpu_clock += clock as f64;
        self.max_cpu_clock = self.max_cpu_clock.max(clock);

        if let Some(t) = hw.sensors.cpu_temp_c {
            self.sum_cpu_temp += t as f64;
            self.count_cpu_temp += 1;
            self.max_cpu_temp = self.max_cpu_temp.max(t);
        }

        let gpu = hw.gpu.gpu_pct;
        self.sum_gpu_pct += gpu as f64;
        self.max_gpu_pct = self.max_gpu_pct.max(gpu);

        if let Some(t) = hw.gpu.temp_c {
            self.sum_gpu_temp += t as f64;
            self.count_gpu_temp += 1;
            self.max_gpu_temp = self.max_gpu_temp.max(t);
        }

        if let Some(c) = hw.gpu.graphics_clock_mhz {
            self.sum_gpu_clock += c as f64;
            self.count_gpu_clock += 1;
            self.max_gpu_clock = self.max_gpu_clock.max(c);
        }

        if let Some(rpm) = hw.gpu.fan_rpm {
            self.max_gpu_fan_rpm = self.max_gpu_fan_rpm.max(rpm);
        }

        self.sum_ram_used += hw.cpu_ram.ram_used_bytes as f64;
        self.max_ram_used = self.max_ram_used.max(hw.cpu_ram.ram_used_bytes);

        self.sum_bg_cpu += split.bg_cpu_pct as f64;
        self.max_bg_cpu = self.max_bg_cpu.max(split.bg_cpu_pct);
        self.sum_bg_ram += split.bg_ram_bytes as f64;

        for p in split.top_bg_offenders.iter().take(6) {
            let entry = self
                .offenders
                .entry(p.name.clone())
                .or_insert_with(|| SessionOffender {
                    name: p.name.clone(),
                    peak_cpu_pct: 0.0,
                    peak_gpu_pct: 0.0,
                    peak_ram_bytes: 0,
                    total_impact: 0.0,
                });
            entry.peak_cpu_pct = entry.peak_cpu_pct.max(p.cpu_pct);
            entry.peak_gpu_pct = entry.peak_gpu_pct.max(p.gpu_pct);
            entry.peak_ram_bytes = entry.peak_ram_bytes.max(p.ram_bytes);
            entry.total_impact += p.impact_score() as f64;
        }
    }

    fn to_summary(&self, is_active: bool) -> SessionSummary {
        let n = self.samples.max(1) as f64;
        let mut offenders: Vec<SessionOffender> = self.offenders.values().cloned().collect();
        offenders.sort_by(|a, b| {
            b.total_impact
                .partial_cmp(&a.total_impact)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        offenders.truncate(5);

        SessionSummary {
            game_name: self.game_name.clone(),
            is_active,
            duration: self.started_at.elapsed(),
            samples: self.samples,
            avg_cpu_pct: (self.sum_cpu_pct / n) as f32,
            max_cpu_pct: self.max_cpu_pct,
            avg_cpu_clock_mhz: (self.sum_cpu_clock / n) as f32,
            max_cpu_clock_mhz: self.max_cpu_clock,
            avg_cpu_temp_c: if self.count_cpu_temp > 0 {
                Some((self.sum_cpu_temp / self.count_cpu_temp as f64) as f32)
            } else {
                None
            },
            max_cpu_temp_c: if self.count_cpu_temp > 0 {
                Some(self.max_cpu_temp)
            } else {
                None
            },
            avg_gpu_pct: (self.sum_gpu_pct / n) as f32,
            max_gpu_pct: self.max_gpu_pct,
            avg_gpu_temp_c: if self.count_gpu_temp > 0 {
                Some((self.sum_gpu_temp / self.count_gpu_temp as f64) as f32)
            } else {
                None
            },
            max_gpu_temp_c: if self.count_gpu_temp > 0 {
                Some(self.max_gpu_temp)
            } else {
                None
            },
            avg_gpu_clock_mhz: if self.count_gpu_clock > 0 {
                Some((self.sum_gpu_clock / self.count_gpu_clock as f64) as f32)
            } else {
                None
            },
            max_gpu_clock_mhz: if self.max_gpu_clock > 0 {
                Some(self.max_gpu_clock)
            } else {
                None
            },
            max_gpu_fan_rpm: if self.max_gpu_fan_rpm > 0 {
                Some(self.max_gpu_fan_rpm)
            } else {
                None
            },
            avg_ram_used_bytes: (self.sum_ram_used / n) as u64,
            max_ram_used_bytes: self.max_ram_used,
            avg_bg_cpu_pct: (self.sum_bg_cpu / n) as f32,
            max_bg_cpu_pct: self.max_bg_cpu,
            avg_bg_ram_bytes: (self.sum_bg_ram / n) as u64,
            top_offenders: offenders,
        }
    }
}

#[derive(Default)]
pub struct GameSessionTracker {
    active: Option<RunningSession>,
    last_summary: Option<SessionSummary>,
}

impl GameSessionTracker {
    pub fn update(&mut self, hw: &HardwareSnapshot, split: &ResourceSplit) -> Option<SessionSummary> {
        if let Some(ref game) = split.game {
            let needs_new = self
                .active
                .as_ref()
                .map(|a| a.game_pid != game.pid)
                .unwrap_or(true);
            if needs_new {
                if let Some(prev) = self.active.take() {
                    if prev.samples >= 2 {
                        self.last_summary = Some(prev.to_summary(false));
                    }
                }
                self.active = Some(RunningSession::new(game.pid, game.display_name.clone()));
            }
            if let Some(ref mut session) = self.active {
                session.record(hw, split);
                return Some(session.to_summary(true));
            }
        } else if let Some(prev) = self.active.take() {
            if prev.samples >= 2 {
                self.last_summary = Some(prev.to_summary(false));
            }
        }

        self.last_summary.clone()
    }

    pub fn active_duration(&self) -> Option<Duration> {
        self.active.as_ref().map(|a| a.started_at.elapsed())
    }

    pub fn reset(&mut self) {
        self.last_summary = None;
        if let Some(ref mut active) = self.active {
            let pid = active.game_pid;
            let name = active.game_name.clone();
            *active = RunningSession::new(pid, name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processes::game_detect::{DetectedGame, GroupedOffender};
    use std::collections::HashSet;

    #[test]
    fn session_tracker_computes_averages_and_peaks() {
        let mut tracker = GameSessionTracker::default();
        let mut group = HashSet::new();
        group.insert(100);

        let split = ResourceSplit {
            game: Some(DetectedGame {
                pid: 100,
                name: "TestGame.exe".to_string(),
                display_name: "TestGame".to_string(),
                exe_path: String::new(),
                group_pids: group,
                is_manual: false,
            }),
            bg_cpu_pct: 10.0,
            bg_ram_bytes: 2 * 1024 * 1024 * 1024,
            top_bg_offenders: vec![GroupedOffender {
                key: "chrome.exe".to_string(),
                name: "chrome.exe".to_string(),
                count: 1,
                pids: vec![200],
                cpu_pct: 8.0,
                ram_bytes: 1024 * 1024 * 1024,
                ..Default::default()
            }],
            ..Default::default()
        };

        let mut hw1 = HardwareSnapshot::default();
        hw1.cpu_ram.cpu_pct = 40.0;
        hw1.gpu.gpu_pct = 80.0;
        hw1.gpu.temp_c = Some(60.0);
        let _ = tracker.update(&hw1, &split);

        let mut hw2 = HardwareSnapshot::default();
        hw2.cpu_ram.cpu_pct = 60.0;
        hw2.gpu.gpu_pct = 90.0;
        hw2.gpu.temp_c = Some(70.0);
        let s = tracker.update(&hw2, &split).expect("summary should exist");

        assert!(s.is_active);
        assert_eq!(s.samples, 2);
        assert!((s.avg_cpu_pct - 50.0).abs() < 0.01);
        assert!((s.max_cpu_pct - 60.0).abs() < 0.01);
        assert_eq!(s.avg_gpu_temp_c, Some(65.0));
        assert_eq!(s.max_gpu_temp_c, Some(70.0));
        assert_eq!(s.top_offenders[0].name, "chrome.exe");

        // Closing the game freezes the summary
        let empty = ResourceSplit::default();
        let ended = tracker.update(&hw2, &empty).expect("ended summary should remain");
        assert!(!ended.is_active);
    }
}
