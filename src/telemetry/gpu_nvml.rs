use std::collections::HashMap;
use std::ffi::{c_char, c_void, CStr};
use std::os::windows::ffi::OsStrExt;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const NVML_SUCCESS: u32 = 0;
const NVML_ERROR_INSUFFICIENT_SIZE: u32 = 7;
const NVML_TEMPERATURE_GPU: u32 = 0;
const NVML_CLOCK_GRAPHICS: u32 = 0;
const NVML_CLOCK_MEM: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlFanSpeedInfoV1 {
    version: u32,
    fan: u32,
    speed: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV2 {
    pid: u32,
    used_gpu_memory: u64,
    gpu_instance_id: u32,
    compute_instance_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV1 {
    pid: u32,
    used_gpu_memory: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessUtilizationSample {
    pid: u32,
    time_stamp: u64,
    sm_util: u32,
    mem_util: u32,
    enc_util: u32,
    dec_util: u32,
}

#[derive(Debug, Clone, Default)]
pub struct PidGpuUsage {
    pub vram_bytes: u64,
    pub sm_util_pct: f32,
    pub is_graphics: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GpuSample {
    #[allow(dead_code)]
    pub available: bool,
    pub name: String,
    pub gpu_pct: f32,
    pub mem_util_pct: f32,
    pub temp_c: Option<f32>,
    pub fan_pct: Option<u32>,
    pub fan_rpm: Option<u32>,
    pub graphics_clock_mhz: Option<u32>,
    pub memory_clock_mhz: Option<u32>,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub power_watts: Option<f32>,
    pub per_pid: HashMap<u32, PidGpuUsage>,
}

type FnInit = unsafe extern "C" fn() -> u32;
type FnShutdown = unsafe extern "C" fn() -> u32;
type FnDeviceGetHandleByIndex = unsafe extern "C" fn(u32, *mut *mut c_void) -> u32;
type FnDeviceGetName = unsafe extern "C" fn(*mut c_void, *mut c_char, u32) -> u32;
type FnDeviceGetUtilizationRates = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> u32;
type FnDeviceGetTemperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> u32;
type FnDeviceGetFanSpeed = unsafe extern "C" fn(*mut c_void, *mut u32) -> u32;
type FnDeviceGetFanSpeedRpm = unsafe extern "C" fn(*mut c_void, *mut NvmlFanSpeedInfoV1) -> u32;
type FnDeviceGetClockInfo = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> u32;
type FnDeviceGetMemoryInfo = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> u32;
type FnDeviceGetPowerUsage = unsafe extern "C" fn(*mut c_void, *mut u32) -> u32;
type FnDeviceGetGraphicsProcsV2 =
    unsafe extern "C" fn(*mut c_void, *mut u32, *mut NvmlProcessInfoV2) -> u32;
type FnDeviceGetGraphicsProcsV1 =
    unsafe extern "C" fn(*mut c_void, *mut u32, *mut NvmlProcessInfoV1) -> u32;
type FnDeviceGetProcessUtil =
    unsafe extern "C" fn(*mut c_void, *mut NvmlProcessUtilizationSample, *mut u32, u64) -> u32;

pub struct NvmlSampler {
    lib: HMODULE,
    device: *mut c_void,
    name: String,
    fn_shutdown: Option<FnShutdown>,
    fn_util: Option<FnDeviceGetUtilizationRates>,
    fn_temp: Option<FnDeviceGetTemperature>,
    fn_fan_pct: Option<FnDeviceGetFanSpeed>,
    fn_fan_rpm: Option<FnDeviceGetFanSpeedRpm>,
    fn_clock: Option<FnDeviceGetClockInfo>,
    fn_mem: Option<FnDeviceGetMemoryInfo>,
    fn_power: Option<FnDeviceGetPowerUsage>,
    fn_gfx_procs_v3: Option<FnDeviceGetGraphicsProcsV2>,
    fn_gfx_procs_v2: Option<FnDeviceGetGraphicsProcsV2>,
    fn_gfx_procs_v1: Option<FnDeviceGetGraphicsProcsV1>,
    fn_proc_util: Option<FnDeviceGetProcessUtil>,
    last_util_ts: u64,
}

// NVML handles are thread-safe to move across threads when owned exclusively by the telemetry thread.
unsafe impl Send for NvmlSampler {}

unsafe fn load_sym<T: Copy>(lib: HMODULE, name: PCSTR) -> Option<T> {
    let addr = GetProcAddress(lib, name)?;
    Some(std::mem::transmute_copy(&addr))
}

fn load_nvml_library() -> Option<HMODULE> {
    let mut candidates = vec![
        "nvml.dll".to_string(),
        r"C:\Windows\System32\nvml.dll".to_string(),
    ];
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(format!(r"{pf}\NVIDIA Corporation\NVSMI\nvml.dll"));
    }

    for path in candidates {
        let wide: Vec<u16> = std::ffi::OsStr::new(&path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        if let Ok(module) = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
            if !module.is_invalid() {
                return Some(module);
            }
        }
    }
    None
}

impl NvmlSampler {
    pub fn try_new() -> Option<Self> {
        let lib = load_nvml_library()?;
        unsafe {
            let fn_init: FnInit = load_sym(lib, PCSTR(c"nvmlInit_v2".as_ptr().cast()))
                .or_else(|| load_sym(lib, PCSTR(c"nvmlInit".as_ptr().cast())))?;
            if fn_init() != NVML_SUCCESS {
                let _ = FreeLibrary(lib);
                return None;
            }
            let fn_shutdown: Option<FnShutdown> =
                load_sym(lib, PCSTR(c"nvmlShutdown".as_ptr().cast()));
            let fn_handle: Option<FnDeviceGetHandleByIndex> =
                load_sym(lib, PCSTR(c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast()))
                    .or_else(|| {
                        load_sym(lib, PCSTR(c"nvmlDeviceGetHandleByIndex".as_ptr().cast()))
                    });
            let Some(fn_handle) = fn_handle else {
                if let Some(s) = fn_shutdown {
                    let _ = s();
                }
                let _ = FreeLibrary(lib);
                return None;
            };

            let mut device: *mut c_void = std::ptr::null_mut();
            if fn_handle(0, &mut device) != NVML_SUCCESS || device.is_null() {
                if let Some(s) = fn_shutdown {
                    let _ = s();
                }
                let _ = FreeLibrary(lib);
                return None;
            }

            let fn_name: Option<FnDeviceGetName> =
                load_sym(lib, PCSTR(c"nvmlDeviceGetName".as_ptr().cast()));
            let mut name_buf = [0i8; 96];
            let name = if let Some(f) = fn_name {
                if f(device, name_buf.as_mut_ptr(), name_buf.len() as u32) == NVML_SUCCESS {
                    CStr::from_ptr(name_buf.as_ptr())
                        .to_string_lossy()
                        .trim()
                        .to_string()
                } else {
                    "NVIDIA GPU".to_string()
                }
            } else {
                "NVIDIA GPU".to_string()
            };

            Some(Self {
                lib,
                device,
                name,
                fn_shutdown,
                fn_util: load_sym(lib, PCSTR(c"nvmlDeviceGetUtilizationRates".as_ptr().cast())),
                fn_temp: load_sym(lib, PCSTR(c"nvmlDeviceGetTemperature".as_ptr().cast())),
                fn_fan_pct: load_sym(lib, PCSTR(c"nvmlDeviceGetFanSpeed".as_ptr().cast())),
                fn_fan_rpm: load_sym(lib, PCSTR(c"nvmlDeviceGetFanSpeedRPM".as_ptr().cast())),
                fn_clock: load_sym(lib, PCSTR(c"nvmlDeviceGetClockInfo".as_ptr().cast())),
                fn_mem: load_sym(lib, PCSTR(c"nvmlDeviceGetMemoryInfo".as_ptr().cast())),
                fn_power: load_sym(lib, PCSTR(c"nvmlDeviceGetPowerUsage".as_ptr().cast())),
                fn_gfx_procs_v3: load_sym(
                    lib,
                    PCSTR(c"nvmlDeviceGetGraphicsRunningProcesses_v3".as_ptr().cast()),
                ),
                fn_gfx_procs_v2: load_sym(
                    lib,
                    PCSTR(c"nvmlDeviceGetGraphicsRunningProcesses_v2".as_ptr().cast()),
                ),
                fn_gfx_procs_v1: load_sym(
                    lib,
                    PCSTR(c"nvmlDeviceGetGraphicsRunningProcesses".as_ptr().cast()),
                ),
                fn_proc_util: load_sym(
                    lib,
                    PCSTR(c"nvmlDeviceGetProcessUtilization".as_ptr().cast()),
                ),
                last_util_ts: 0,
            })
        }
    }

    pub fn sample(&mut self) -> GpuSample {
        let mut sample = GpuSample {
            available: true,
            name: self.name.clone(),
            ..Default::default()
        };

        unsafe {
            if let Some(f) = self.fn_util {
                let mut u = NvmlUtilization::default();
                if f(self.device, &mut u) == NVML_SUCCESS {
                    sample.gpu_pct = u.gpu.min(100) as f32;
                    sample.mem_util_pct = u.memory.min(100) as f32;
                }
            }
            if let Some(f) = self.fn_temp {
                let mut t = 0u32;
                if f(self.device, NVML_TEMPERATURE_GPU, &mut t) == NVML_SUCCESS && t < 150 {
                    sample.temp_c = Some(t as f32);
                }
            }
            if let Some(f) = self.fn_fan_pct {
                let mut p = 0u32;
                if f(self.device, &mut p) == NVML_SUCCESS && p <= 100 {
                    sample.fan_pct = Some(p);
                }
            }
            if let Some(f) = self.fn_fan_rpm {
                let mut info = NvmlFanSpeedInfoV1 {
                    version: (std::mem::size_of::<NvmlFanSpeedInfoV1>() as u32) | (1 << 24),
                    fan: 0,
                    speed: 0,
                };
                if f(self.device, &mut info) == NVML_SUCCESS && info.speed <= 10_000 {
                    sample.fan_rpm = Some(info.speed);
                }
            }
            if let Some(f) = self.fn_clock {
                let mut g = 0u32;
                if f(self.device, NVML_CLOCK_GRAPHICS, &mut g) == NVML_SUCCESS && g > 0 {
                    sample.graphics_clock_mhz = Some(g);
                }
                let mut m = 0u32;
                if f(self.device, NVML_CLOCK_MEM, &mut m) == NVML_SUCCESS && m > 0 {
                    sample.memory_clock_mhz = Some(m);
                }
            }
            if let Some(f) = self.fn_mem {
                let mut mem = NvmlMemory::default();
                if f(self.device, &mut mem) == NVML_SUCCESS {
                    sample.vram_total_bytes = mem.total;
                    sample.vram_used_bytes = mem.used;
                }
            }
            if let Some(f) = self.fn_power {
                let mut mw = 0u32;
                if f(self.device, &mut mw) == NVML_SUCCESS {
                    sample.power_watts = Some(mw as f32 / 1000.0);
                }
            }

            self.sample_per_pid(&mut sample.per_pid);
        }

        sample
    }

    unsafe fn sample_per_pid(&mut self, out: &mut HashMap<u32, PidGpuUsage>) {
        // Active graphics processes + VRAM
        let v2_fn = self.fn_gfx_procs_v3.or(self.fn_gfx_procs_v2);
        if let Some(f) = v2_fn {
            let mut count = 64u32;
            let mut buf = vec![NvmlProcessInfoV2::default(); count as usize];
            let mut status = f(self.device, &mut count, buf.as_mut_ptr());
            if status == NVML_ERROR_INSUFFICIENT_SIZE && count > 0 && count <= 512 {
                buf.resize(count as usize, NvmlProcessInfoV2::default());
                status = f(self.device, &mut count, buf.as_mut_ptr());
            }
            if status == NVML_SUCCESS {
                for entry in buf.iter().take(count as usize) {
                    if entry.pid > 0 {
                        let vram = if entry.used_gpu_memory == u64::MAX {
                            0
                        } else {
                            entry.used_gpu_memory
                        };
                        let slot = out.entry(entry.pid).or_default();
                        slot.vram_bytes = slot.vram_bytes.max(vram);
                        slot.is_graphics = true;
                    }
                }
            }
        } else if let Some(f) = self.fn_gfx_procs_v1 {
            let mut count = 64u32;
            let mut buf = vec![NvmlProcessInfoV1::default(); count as usize];
            let mut status = f(self.device, &mut count, buf.as_mut_ptr());
            if status == NVML_ERROR_INSUFFICIENT_SIZE && count > 0 && count <= 512 {
                buf.resize(count as usize, NvmlProcessInfoV1::default());
                status = f(self.device, &mut count, buf.as_mut_ptr());
            }
            if status == NVML_SUCCESS {
                for entry in buf.iter().take(count as usize) {
                    if entry.pid > 0 {
                        let vram = if entry.used_gpu_memory == u64::MAX {
                            0
                        } else {
                            entry.used_gpu_memory
                        };
                        let slot = out.entry(entry.pid).or_default();
                        slot.vram_bytes = slot.vram_bytes.max(vram);
                        slot.is_graphics = true;
                    }
                }
            }
        }

        // Per-PID SM utilization
        if let Some(f) = self.fn_proc_util {
            let mut count = 64u32;
            let mut samples = vec![NvmlProcessUtilizationSample::default(); count as usize];
            let status = f(
                self.device,
                samples.as_mut_ptr(),
                &mut count,
                self.last_util_ts,
            );
            if status == NVML_SUCCESS && count > 0 {
                let mut newest_ts = self.last_util_ts;
                for s in samples.iter().take(count as usize) {
                    if s.time_stamp > newest_ts {
                        newest_ts = s.time_stamp;
                    }
                    if s.pid > 0 {
                        let slot = out.entry(s.pid).or_default();
                        let util = (s.sm_util as f32).clamp(0.0, 100.0);
                        if util > slot.sm_util_pct {
                            slot.sm_util_pct = util;
                        }
                    }
                }
                self.last_util_ts = newest_ts;
            }
        }
    }
}

impl Drop for NvmlSampler {
    fn drop(&mut self) {
        unsafe {
            if let Some(s) = self.fn_shutdown {
                let _ = s();
            }
            let _ = FreeLibrary(self.lib);
        }
    }
}
