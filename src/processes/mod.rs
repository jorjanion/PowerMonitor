pub mod game_detect;
pub mod optimizer;
pub mod session;

use crate::telemetry::gpu_nvml::PidGpuUsage;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, FILETIME, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
};

#[derive(Debug, Clone, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub exe_path: String,
    pub cpu_pct: f32,
    pub gpu_pct: f32,
    pub ram_bytes: u64,
    pub vram_bytes: u64,
    pub has_fullscreen_window: bool,
    pub has_visible_window: bool,
    pub has_3d_gpu: bool,
}

impl ProcessInfo {
    pub fn impact_score(&self) -> f32 {
        let ram_gb = self.ram_bytes as f32 / (1024.0 * 1024.0 * 1024.0);
        self.cpu_pct * 2.5 + self.gpu_pct * 2.5 + ram_gb * 6.0
    }
}

struct CachedProc {
    creation_time: u64,
    prev_cpu_time: u64,
    exe_path: String,
}

pub struct ProcessSampler {
    logical_cores: u32,
    prev_wall: Instant,
    cache: HashMap<u32, CachedProc>,
    self_pid: u32,
}

impl ProcessSampler {
    pub fn new(logical_cores: u32) -> Self {
        Self {
            logical_cores: logical_cores.max(1),
            prev_wall: Instant::now(),
            cache: HashMap::new(),
            self_pid: std::process::id(),
        }
    }

    pub fn self_pid(&self) -> u32 {
        self.self_pid
    }

    pub fn sample(&mut self, gpu_per_pid: &HashMap<u32, PidGpuUsage>) -> Vec<ProcessInfo> {
        let now = Instant::now();
        let elapsed_100ns = now
            .duration_since(self.prev_wall)
            .as_secs_f64()
            .max(0.05)
            * 10_000_000.0;
        self.prev_wall = now;

        let (visible_pids, fullscreen_pids) = enumerate_window_pids();
        let mut results = Vec::with_capacity(256);
        let mut alive_pids = HashSet::with_capacity(256);

        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return results;
            };

            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };

            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    let pid = entry.th32ProcessID;
                    if pid > 0 {
                        alive_pids.insert(pid);
                        let name = utf16_array_to_string(&entry.szExeFile);
                        let mut cpu_pct = 0.0f32;
                        let mut ram_bytes = 0u64;
                        let mut exe_path = String::new();

                        if let Ok(handle) =
                            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
                        {
                            let mut creation = FILETIME::default();
                            let mut exit = FILETIME::default();
                            let mut kernel = FILETIME::default();
                            let mut user = FILETIME::default();
                            if GetProcessTimes(
                                handle,
                                &mut creation,
                                &mut exit,
                                &mut kernel,
                                &mut user,
                            )
                            .is_ok()
                            {
                                let ct = filetime_to_u64(creation);
                                let total_time = filetime_to_u64(kernel)
                                    .saturating_add(filetime_to_u64(user));

                                let prev_entry = self.cache.get(&pid).filter(|c| c.creation_time == ct);
                                if let Some(prev) = prev_entry {
                                    let delta = total_time.saturating_sub(prev.prev_cpu_time) as f64;
                                    let denom = elapsed_100ns * self.logical_cores as f64;
                                    cpu_pct = ((delta / denom) * 100.0).clamp(0.0, 100.0) as f32;
                                    exe_path = prev.exe_path.clone();
                                } else {
                                    exe_path = query_exe_path(handle);
                                }

                                self.cache.insert(
                                    pid,
                                    CachedProc {
                                        creation_time: ct,
                                        prev_cpu_time: total_time,
                                        exe_path: exe_path.clone(),
                                    },
                                );
                            }

                            let mut counters = PROCESS_MEMORY_COUNTERS_EX {
                                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                                ..Default::default()
                            };
                            if K32GetProcessMemoryInfo(
                                handle,
                                &mut counters as *mut _ as *mut _,
                                counters.cb,
                            )
                            .as_bool()
                            {
                                // WorkingSetSize matches resident physical RAM instead of inflated virtual commit.
                                ram_bytes = if counters.WorkingSetSize > 0 {
                                    counters.WorkingSetSize as u64
                                } else {
                                    counters.PrivateUsage as u64
                                };
                            }
                            let _ = CloseHandle(handle);
                        }

                        let (gpu_pct, vram_bytes, has_3d_gpu) = gpu_per_pid
                            .get(&pid)
                            .map(|g| (g.sm_util_pct, g.vram_bytes, g.is_graphics))
                            .unwrap_or((0.0, 0, false));

                        results.push(ProcessInfo {
                            pid,
                            parent_pid: entry.th32ParentProcessID,
                            name,
                            exe_path,
                            cpu_pct,
                            gpu_pct,
                            ram_bytes,
                            vram_bytes,
                            has_fullscreen_window: fullscreen_pids.contains(&pid),
                            has_visible_window: visible_pids.contains(&pid),
                            has_3d_gpu,
                        });
                    }

                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }

            let _ = CloseHandle(snapshot);
        }

        self.cache.retain(|pid, _| alive_pids.contains(pid));
        results
    }
}

pub fn is_protected_process(name: &str, pid: u32) -> bool {
    if pid <= 4 || pid == std::process::id() {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "system"
            | "system idle process"
            | "registry"
            | "memory compression"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "services.exe"
            | "lsass.exe"
            | "svchost.exe"
            | "dwm.exe"
            | "explorer.exe"
            | "winlogon.exe"
            | "fontdrvhost.exe"
            | "audiodg.exe"
            | "ctfmon.exe"
            | "runtimebroker.exe"
            | "searchhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "textinputhost.exe"
            | "conhost.exe"
            | "securityhealthservice.exe"
            | "securityhealthsystray.exe"
            | "msmpeng.exe"
            | "mpdefendercoreservice.exe"
            | "nvcontainer.exe"
            | "nvdisplay.container.exe"
            | "nvidia overlay.exe"
            | "nvidia share.exe"
            | "rtkauduservice64.exe"
            | "powermonitor.exe"
            | "miniglass.exe"
            | "batterydock.exe"
            | "vgc.exe"
            | "vgtray.exe"
            | "easyanticheat.exe"
            | "easyanticheat_eos.exe"
            | "beservice.exe"
            | "battleye.exe"
            | "sihost.exe"
            | "taskhostw.exe"
            | "dllhost.exe"
            | "spoolsv.exe"
            | "wudfhost.exe"
            | "dashost.exe"
    ) || lower.contains("easyanticheat")
        || lower.contains("battleye")
}

pub fn terminate_process_safe(pid: u32, name: &str) -> Result<(), String> {
    if is_protected_process(name, pid) {
        return Err(format!("Refusing to terminate protected process: {name}"));
    }
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, false, pid)
            .map_err(|e| format!("Cannot open {name} (PID {pid}): {e}"))?;
        let res = TerminateProcess(handle, 1);
        let _ = CloseHandle(handle);
        res.map_err(|e| format!("Failed to terminate {name} (PID {pid}): {e}"))
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn utf16_array_to_string(arr: &[u16]) -> String {
    let end = arr.iter().position(|&c| c == 0).unwrap_or(arr.len());
    String::from_utf16_lossy(&arr[..end])
}

unsafe fn query_exe_path(handle: windows::Win32::Foundation::HANDLE) -> String {
    let mut buf = [0u16; 512];
    let mut size = buf.len() as u32;
    if QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_WIN32,
        PWSTR(buf.as_mut_ptr()),
        &mut size,
    )
    .is_ok()
    {
        String::from_utf16_lossy(&buf[..size as usize])
    } else {
        String::new()
    }
}

struct WindowEnumCtx {
    visible: HashSet<u32>,
    fullscreen: HashSet<u32>,
}

unsafe extern "system" fn enum_window_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return BOOL(1);
    }
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    if w < 160 || h < 100 {
        return BOOL(1);
    }

    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return BOOL(1);
    }

    let ctx = &mut *(lparam.0 as *mut WindowEnumCtx);
    ctx.visible.insert(pid);

    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut mi).as_bool() {
        let mw = (mi.rcMonitor.right - mi.rcMonitor.left).max(1) as f64;
        let mh = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1) as f64;
        let win_area = (w as f64 * h as f64).max(0.0);
        if win_area / (mw * mh) >= 0.85 {
            ctx.fullscreen.insert(pid);
        }
    }

    BOOL(1)
}

fn enumerate_window_pids() -> (HashSet<u32>, HashSet<u32>) {
    let mut ctx = WindowEnumCtx {
        visible: HashSet::new(),
        fullscreen: HashSet::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_window_cb),
            LPARAM(&mut ctx as *mut WindowEnumCtx as isize),
        );
    }
    (ctx.visible, ctx.fullscreen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_critical_windows_and_self_processes() {
        assert!(is_protected_process("System", 4));
        assert!(is_protected_process("dwm.exe", 900));
        assert!(is_protected_process("explorer.exe", 1200));
        assert!(is_protected_process("svchost.exe", 1500));
        assert!(is_protected_process("PowerMonitor.exe", 9999));
        assert!(is_protected_process("MiniGlass.exe", 8888));
        assert!(is_protected_process("BatteryDock.exe", 7777));
        assert!(is_protected_process("anything.exe", std::process::id()));
        assert!(!is_protected_process("OneDrive.exe", 12345));
        assert!(!is_protected_process("chrome.exe", 12346));
    }

    #[test]
    fn refuses_to_terminate_protected_process() {
        let res = terminate_process_safe(4, "System");
        assert!(res.is_err());
        let res2 = terminate_process_safe(1234, "explorer.exe");
        assert!(res2.is_err());
    }
}
