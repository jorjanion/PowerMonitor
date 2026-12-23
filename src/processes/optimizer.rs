use super::{is_protected_process, terminate_process_safe, ProcessInfo};
use std::collections::{HashMap, HashSet};
use windows::core::GUID;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::{
    GetPriorityClass, OpenProcess, SetPriorityClass, ABOVE_NORMAL_PRIORITY_CLASS,
    BELOW_NORMAL_PRIORITY_CLASS, PROCESS_CREATION_FLAGS, PROCESS_QUERY_INFORMATION,
    PROCESS_SET_INFORMATION, PROCESS_SET_QUOTA,
};

// Standard Windows "High performance" power scheme GUID
const HIGH_PERF_GUID: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptimizeCategory {
    SafeBloat,
    AppsAndBrowsers,
}

#[derive(Debug, Clone)]
pub struct OptimizeCandidate {
    pub group_name: String,
    pub pids: Vec<u32>,
    pub cpu_pct: f32,
    pub gpu_pct: f32,
    pub ram_bytes: u64,
    pub category: OptimizeCategory,
    pub selected: bool,
}

#[derive(Debug, Clone)]
pub struct OptimizeOptions {
    pub boost_priority: bool,
    pub trim_ram: bool,
    pub high_perf_power: bool,
}

impl Default for OptimizeOptions {
    fn default() -> Self {
        Self {
            boost_priority: true,
            trim_ram: true,
            high_perf_power: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct OptimizeResult {
    pub closed_processes: usize,
    pub estimated_ram_freed: u64,
    pub trimmed_processes: usize,
    pub power_plan_switched: bool,
    pub priority_adjusted: usize,
}

#[derive(Default)]
pub struct GameOptimizer {
    is_active: bool,
    saved_power_scheme: Option<GUID>,
    saved_priorities: HashMap<u32, u32>,
}

impl GameOptimizer {
    pub fn is_active(&self) -> bool {
        self.is_active
    }

    pub fn build_plan(
        processes: &[ProcessInfo],
        active_game_pids: &HashSet<u32>,
        active_game_path: &str,
    ) -> Vec<OptimizeCandidate> {
        let lower_game_path = active_game_path.to_ascii_lowercase();
        let keep_steam = lower_game_path.contains(r"\steamapps\");
        let keep_epic = lower_game_path.contains(r"\epic games\");
        let keep_ea = lower_game_path.contains(r"\ea games\");
        let keep_ubisoft = lower_game_path.contains(r"\ubisoft");
        let keep_bnet = lower_game_path.contains(r"\battle.net\");
        let keep_riot = lower_game_path.contains(r"\riot games\");

        let mut grouped: HashMap<String, OptimizeCandidate> = HashMap::new();

        for p in processes {
            if active_game_pids.contains(&p.pid) || is_protected_process(&p.name, p.pid) {
                continue;
            }
            let lower = p.name.to_ascii_lowercase();
            if (keep_steam && (lower == "steam.exe" || lower == "steamwebhelper.exe"))
                || (keep_epic && (lower == "epicgameslauncher.exe" || lower == "epicwebhelper.exe"))
                || (keep_ea && lower == "eadesktop.exe")
                || (keep_ubisoft && (lower == "upc.exe" || lower == "uplaywebcore.exe"))
                || (keep_bnet && lower == "battle.net.exe")
                || (keep_riot && lower == "riotclientservices.exe")
            {
                continue;
            }

            let category = if is_safe_bloat_process(&lower) {
                Some(OptimizeCategory::SafeBloat)
            } else if is_browser_or_comms(&lower) {
                Some(OptimizeCategory::AppsAndBrowsers)
            } else if p.cpu_pct >= 4.0 || p.gpu_pct >= 8.0 {
                Some(OptimizeCategory::SafeBloat)
            } else {
                None
            };

            let Some(cat) = category else {
                continue;
            };

            let display = group_display_name(&p.name);
            let entry = grouped.entry(display.clone()).or_insert_with(|| OptimizeCandidate {
                group_name: display,
                pids: Vec::new(),
                cpu_pct: 0.0,
                gpu_pct: 0.0,
                ram_bytes: 0,
                category: cat,
                selected: cat == OptimizeCategory::SafeBloat,
            });
            entry.pids.push(p.pid);
            entry.cpu_pct += p.cpu_pct;
            entry.gpu_pct += p.gpu_pct;
            entry.ram_bytes = entry.ram_bytes.saturating_add(p.ram_bytes);
        }

        let mut list: Vec<OptimizeCandidate> = grouped.into_values().collect();
        list.sort_by(|a, b| {
            let ca = matches!(a.category, OptimizeCategory::SafeBloat) as u8;
            let cb = matches!(b.category, OptimizeCategory::SafeBloat) as u8;
            cb.cmp(&ca).then_with(|| b.ram_bytes.cmp(&a.ram_bytes))
        });
        list
    }

    pub fn apply(
        &mut self,
        selected_candidates: &[OptimizeCandidate],
        all_processes: &[ProcessInfo],
        active_game_pid: Option<u32>,
        active_game_pids: &HashSet<u32>,
        options: &OptimizeOptions,
    ) -> OptimizeResult {
        let mut result = OptimizeResult::default();
        let mut killed_pids = HashSet::new();

        for cand in selected_candidates {
            if !cand.selected {
                continue;
            }
            for &pid in &cand.pids {
                if active_game_pids.contains(&pid) {
                    continue;
                }
                if let Some(proc_info) = all_processes.iter().find(|p| p.pid == pid) {
                    if terminate_process_safe(pid, &proc_info.name).is_ok() {
                        result.closed_processes += 1;
                        result.estimated_ram_freed =
                            result.estimated_ram_freed.saturating_add(proc_info.ram_bytes);
                        killed_pids.insert(pid);
                    }
                }
            }
        }

        if options.trim_ram {
            for p in all_processes {
                if killed_pids.contains(&p.pid)
                    || active_game_pids.contains(&p.pid)
                    || is_protected_process(&p.name, p.pid)
                {
                    continue;
                }
                if p.ram_bytes < 50 * 1024 * 1024 {
                    continue;
                }
                if trim_working_set(p.pid) {
                    result.trimmed_processes += 1;
                }
            }
        }

        if options.boost_priority {
            if let Some(game_pid) = active_game_pid {
                if self.adjust_priority(game_pid, ABOVE_NORMAL_PRIORITY_CLASS) {
                    result.priority_adjusted += 1;
                }
            }
            for p in all_processes {
                if killed_pids.contains(&p.pid)
                    || active_game_pids.contains(&p.pid)
                    || is_protected_process(&p.name, p.pid)
                {
                    continue;
                }
                if p.cpu_pct >= 1.5 && self.adjust_priority(p.pid, BELOW_NORMAL_PRIORITY_CLASS) {
                    result.priority_adjusted += 1;
                }
            }
        }

        if options.high_perf_power {
            if self.saved_power_scheme.is_none() {
                if let Some(prev) = get_active_power_scheme() {
                    if prev != HIGH_PERF_GUID && set_active_power_scheme(&HIGH_PERF_GUID) {
                        self.saved_power_scheme = Some(prev);
                        result.power_plan_switched = true;
                    }
                }
            } else {
                result.power_plan_switched = true;
            }
        }

        self.is_active = self.saved_power_scheme.is_some()
            || !self.saved_priorities.is_empty()
            || result.closed_processes > 0
            || result.trimmed_processes > 0;
        result
    }

    pub fn restore(&mut self) -> bool {
        let mut restored_any = false;
        if let Some(prev_guid) = self.saved_power_scheme.take() {
            if set_active_power_scheme(&prev_guid) {
                restored_any = true;
            }
        }
        for (pid, prio) in self.saved_priorities.drain() {
            if set_priority_raw(pid, prio) {
                restored_any = true;
            }
        }
        self.is_active = false;
        restored_any
    }

    fn adjust_priority(&mut self, pid: u32, target: PROCESS_CREATION_FLAGS) -> bool {
        unsafe {
            let Ok(handle) =
                OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_INFORMATION, false, pid)
            else {
                return false;
            };
            let current = GetPriorityClass(handle);
            let ok = if current != 0 {
                self.saved_priorities.entry(pid).or_insert(current);
                SetPriorityClass(handle, target).is_ok()
            } else {
                false
            };
            let _ = CloseHandle(handle);
            ok
        }
    }
}

fn trim_working_set(pid: u32) -> bool {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION, false, pid)
        else {
            return false;
        };
        let ok = K32EmptyWorkingSet(handle).as_bool();
        let _ = CloseHandle(handle);
        ok
    }
}

fn set_priority_raw(pid: u32, prio: u32) -> bool {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) else {
            return false;
        };
        let ok = SetPriorityClass(handle, PROCESS_CREATION_FLAGS(prio)).is_ok();
        let _ = CloseHandle(handle);
        ok
    }
}

fn get_active_power_scheme() -> Option<GUID> {
    unsafe {
        let mut guid_ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut guid_ptr).is_ok() && !guid_ptr.is_null() {
            let guid = *guid_ptr;
            windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(
                guid_ptr as *mut _,
            ));
            Some(guid)
        } else {
            None
        }
    }
}

fn set_active_power_scheme(guid: &GUID) -> bool {
    unsafe { PowerSetActiveScheme(None, Some(guid)).is_ok() }
}

fn is_safe_bloat_process(lower: &str) -> bool {
    matches!(
        lower,
        "onedrive.exe"
            | "teams.exe"
            | "ms-teams.exe"
            | "widgets.exe"
            | "widgetservice.exe"
            | "phoneexperiencehost.exe"
            | "yourphone.exe"
            | "cortana.exe"
            | "adobecollabsync.exe"
            | "creative cloud.exe"
            | "ccxprocess.exe"
            | "adobeupdateservice.exe"
            | "cclibrary.exe"
            | "dropbox.exe"
            | "googledrivefs.exe"
            | "icloudservices.exe"
            | "jucheck.exe"
            | "eadesktop.exe"
            | "uplaywebcore.exe"
            | "epicwebhelper.exe"
            | "battle.net.exe"
            | "xboxpcapp.exe"
            | "skype.exe"
            | "zoom.exe"
    )
}

fn is_browser_or_comms(lower: &str) -> bool {
    matches!(
        lower,
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "brave.exe"
            | "opera.exe"
            | "operagx.exe"
            | "vivaldi.exe"
            | "discord.exe"
            | "spotify.exe"
            | "slack.exe"
            | "telegram.exe"
            | "whatsapp.exe"
            | "notion.exe"
    )
}

fn group_display_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "chrome.exe" => "Google Chrome".to_string(),
        "msedge.exe" => "Microsoft Edge".to_string(),
        "firefox.exe" => "Firefox".to_string(),
        "brave.exe" => "Brave".to_string(),
        "opera.exe" | "operagx.exe" => "Opera".to_string(),
        "discord.exe" => "Discord".to_string(),
        "spotify.exe" => "Spotify".to_string(),
        "onedrive.exe" => "OneDrive".to_string(),
        "teams.exe" | "ms-teams.exe" => "Microsoft Teams".to_string(),
        "widgets.exe" | "widgetservice.exe" => "Windows Widgets".to_string(),
        "phoneexperiencehost.exe" | "yourphone.exe" => "Phone Link".to_string(),
        _ => name
            .strip_suffix(".exe")
            .or_else(|| name.strip_suffix(".EXE"))
            .unwrap_or(name)
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(pid: u32, name: &str, cpu: f32, ram_mb: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            name: name.to_string(),
            cpu_pct: cpu,
            ram_bytes: ram_mb * 1024 * 1024,
            ..Default::default()
        }
    }

    #[test]
    fn build_plan_separates_safe_bloat_and_browsers_and_keeps_active_launcher() {
        let procs = vec![
            mk(101, "explorer.exe", 1.0, 200),
            mk(102, "steam.exe", 1.0, 350),
            mk(103, "OneDrive.exe", 2.0, 250),
            mk(104, "chrome.exe", 5.0, 800),
            mk(105, "chrome.exe", 2.0, 600),
            mk(106, "Discord.exe", 1.0, 450),
            mk(107, "Game.exe", 40.0, 4096),
        ];
        let mut active = HashSet::new();
        active.insert(107);
        let plan = GameOptimizer::build_plan(
            &procs,
            &active,
            r"D:\SteamLibrary\steamapps\common\MyGame\Game.exe",
        );

        assert!(plan.iter().all(|c| c.group_name != "explorer"));
        assert!(plan.iter().all(|c| c.group_name != "Game"));
        assert!(plan.iter().all(|c| c.group_name != "steam"));

        let onedrive = plan.iter().find(|c| c.group_name == "OneDrive").unwrap();
        assert_eq!(onedrive.category, OptimizeCategory::SafeBloat);
        assert!(onedrive.selected);

        let chrome = plan.iter().find(|c| c.group_name == "Google Chrome").unwrap();
        assert_eq!(chrome.category, OptimizeCategory::AppsAndBrowsers);
        assert!(!chrome.selected);
        assert_eq!(chrome.pids.len(), 2);
        assert_eq!(chrome.ram_bytes, 1400 * 1024 * 1024);

        let discord = plan.iter().find(|c| c.group_name == "Discord").unwrap();
        assert!(!discord.selected);
    }
}
