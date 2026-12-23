use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterValue,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
};
use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
    REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::{
    GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows::Win32::System::Threading::GetSystemTimes;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPowerInformation {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    mhz_limit: u32,
    max_idle_state: u32,
    current_idle_state: u32,
}

#[derive(Debug, Clone, Default)]
pub struct CpuRamSample {
    pub cpu_model: String,
    #[allow(dead_code)]
    pub logical_cores: u32,
    pub cpu_pct: f32,
    pub cpu_clock_mhz: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    #[allow(dead_code)]
    pub ram_avail_bytes: u64,
    pub ram_pct: f32,
}

pub struct CpuRamSampler {
    cpu_model: String,
    logical_cores: u32,
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    base_mhz: f32,
    pdh_query: isize,
    pdh_perf_counter: isize,
}

impl CpuRamSampler {
    pub fn new() -> Self {
        let logical_cores = unsafe {
            let mut info = SYSTEM_INFO::default();
            GetSystemInfo(&mut info);
            info.dwNumberOfProcessors.max(1)
        };
        let cpu_model = read_cpu_model_name();
        let (prev_idle, prev_kernel, prev_user) = read_system_times();
        let base_mhz = read_max_mhz(logical_cores).unwrap_or(0) as f32;
        let (pdh_query, pdh_perf_counter) = init_pdh_perf_counter();

        Self {
            cpu_model,
            logical_cores,
            prev_idle,
            prev_kernel,
            prev_user,
            base_mhz,
            pdh_query,
            pdh_perf_counter,
        }
    }

    pub fn sample(&mut self) -> CpuRamSample {
        let (idle, kernel, user) = read_system_times();
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_kernel = kernel.saturating_sub(self.prev_kernel);
        let d_user = user.saturating_sub(self.prev_user);
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;

        let total = d_kernel.saturating_add(d_user);
        let cpu_pct = if total > 0 {
            let busy = total.saturating_sub(d_idle);
            ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
        } else {
            0.0
        };

        let cpu_clock_mhz = self.sample_clock_mhz();

        let (ram_total_bytes, ram_used_bytes, ram_avail_bytes, ram_pct) = read_memory_status();

        CpuRamSample {
            cpu_model: self.cpu_model.clone(),
            logical_cores: self.logical_cores,
            cpu_pct,
            cpu_clock_mhz,
            ram_used_bytes,
            ram_total_bytes,
            ram_avail_bytes,
            ram_pct,
        }
    }

    fn sample_clock_mhz(&mut self) -> f32 {
        if self.pdh_query != 0 && self.pdh_perf_counter != 0 && self.base_mhz > 0.0 {
            if let Some(perf_pct) = read_pdh_double(self.pdh_query, self.pdh_perf_counter) {
                let mhz = self.base_mhz * (perf_pct as f32 / 100.0);
                if (100.0..=10_000.0).contains(&mhz) {
                    return mhz;
                }
            }
        }
        read_current_mhz(self.logical_cores).unwrap_or(self.base_mhz as u32) as f32
    }

    pub fn logical_cores(&self) -> u32 {
        self.logical_cores
    }
}

impl Drop for CpuRamSampler {
    fn drop(&mut self) {
        if self.pdh_query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.pdh_query);
            }
            self.pdh_query = 0;
        }
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_system_times() -> (u64, u64, u64) {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            (
                filetime_to_u64(idle),
                filetime_to_u64(kernel),
                filetime_to_u64(user),
            )
        } else {
            (0, 0, 0)
        }
    }
}

fn read_memory_status() -> (u64, u64, u64, f32) {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        if GlobalMemoryStatusEx(&mut mem).is_ok() && mem.ullTotalPhys > 0 {
            let total = mem.ullTotalPhys;
            let avail = mem.ullAvailPhys;
            let used = total.saturating_sub(avail);
            let pct = ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
            (total, used, avail, pct)
        } else {
            (0, 0, 0, 0.0)
        }
    }
}

fn read_max_mhz(logical_cores: u32) -> Option<u32> {
    let infos = query_power_info(logical_cores)?;
    infos.iter().map(|i| i.max_mhz).max().filter(|&m| m > 0)
}

fn read_current_mhz(logical_cores: u32) -> Option<u32> {
    let infos = query_power_info(logical_cores)?;
    let sum: u64 = infos.iter().map(|i| i.current_mhz as u64).sum();
    if infos.is_empty() {
        None
    } else {
        Some((sum / infos.len() as u64) as u32)
    }
}

fn query_power_info(logical_cores: u32) -> Option<Vec<ProcessorPowerInformation>> {
    let count = logical_cores.max(1) as usize;
    let mut buf = vec![ProcessorPowerInformation::default(); count];
    let byte_len = (buf.len() * std::mem::size_of::<ProcessorPowerInformation>()) as u32;
    let status = unsafe {
        CallNtPowerInformation(
            ProcessorInformation,
            None,
            0,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            byte_len,
        )
    };
    if status.is_ok() {
        Some(buf)
    } else {
        None
    }
}

fn init_pdh_perf_counter() -> (isize, isize) {
    unsafe {
        let mut query: isize = 0;
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
            return (0, 0);
        }
        let mut counter: isize = 0;
        let path = w!(r"\Processor Information(_Total)\% Processor Performance");
        if PdhAddEnglishCounterW(query, path, 0, &mut counter) != 0 || counter == 0 {
            let _ = PdhCloseQuery(query);
            return (0, 0);
        }
        let _ = PdhCollectQueryData(query);
        (query, counter)
    }
}

fn read_pdh_double(query: isize, counter: isize) -> Option<f64> {
    unsafe {
        if PdhCollectQueryData(query) != 0 {
            return None;
        }
        let mut value = PDH_FMT_COUNTERVALUE::default();
        if PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut value) != 0 {
            return None;
        }
        let v = value.Anonymous.doubleValue;
        if v.is_finite() && v > 0.0 {
            Some(v)
        } else {
            None
        }
    }
}

fn read_cpu_model_name() -> String {
    unsafe {
        let mut hkey = HKEY::default();
        let subkey = w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return "CPU".to_string();
        }
        let value_name = w!("ProcessorNameString");
        let mut buf = [0u8; 512];
        let mut buf_len = buf.len() as u32;
        let mut reg_type = REG_VALUE_TYPE::default();
        let res = RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut buf_len),
        );
        let _ = RegCloseKey(hkey);
        if res.is_err() || reg_type != REG_SZ || buf_len < 2 {
            return "CPU".to_string();
        }
        let u16_len = (buf_len as usize) / 2;
        let mut wide = Vec::with_capacity(u16_len);
        for chunk in buf[..u16_len * 2].as_chunks::<2>().0 {
            let unit = u16::from_le_bytes(*chunk);
            if unit == 0 {
                break;
            }
            wide.push(unit);
        }
        let raw = String::from_utf16_lossy(&wide);
        let cleaned = raw
            .replace("6-Core Processor", "")
            .replace("8-Core Processor", "")
            .replace("12-Core Processor", "")
            .replace("16-Core Processor", "")
            .replace("Processor", "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if cleaned.is_empty() {
            "CPU".to_string()
        } else {
            cleaned
        }
    }
}
