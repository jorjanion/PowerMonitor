use std::os::windows::ffi::OsStrExt;
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FreeLibrary, HANDLE, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{
    OpenMutexW, ReleaseMutex, WaitForSingleObject, SYNCHRONIZATION_SYNCHRONIZE,
};

const AMD_FAMILY17_MODULE: &[u8] = include_bytes!("../../assets/pawnio/AMDFamily17.bin");
const INTEL_MSR_MODULE: &[u8] = include_bytes!("../../assets/pawnio/IntelMSR.bin");

const E_ACCESSDENIED: i32 = 0x8007_0005u32 as i32;
const F17H_M01H_THM_TCON_CUR_TMP: u64 = 0x0005_9800;
const MSR_IA32_TEMPERATURE_TARGET: u64 = 0x0000_01A2;
const MSR_IA32_PACKAGE_THERM_STATUS: u64 = 0x0000_01B1;
const MSR_IA32_THERM_STATUS: u64 = 0x0000_019C;

type FnPawnIoOpen = unsafe extern "system" fn(*mut HANDLE) -> i32;
type FnPawnIoLoad = unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32;
type FnPawnIoExecute =
    unsafe extern "system" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> i32;
type FnPawnIoClose = unsafe extern "system" fn(HANDLE) -> i32;

#[derive(Debug, Clone, Copy)]
enum PawnIoMode {
    AmdSmn,
    IntelMsr { tj_max: f32 },
}

pub enum PawnIoStatus {
    Ready(PawnIoReader),
    NeedsAdmin,
    Unavailable,
}

pub struct PawnIoReader {
    lib: HMODULE,
    handle: HANDLE,
    mode: PawnIoMode,
    fn_execute: FnPawnIoExecute,
    fn_close: FnPawnIoClose,
}

// Exclusively owned by the single telemetry thread.
unsafe impl Send for PawnIoReader {}

unsafe fn load_sym<T: Copy>(lib: HMODULE, name: PCSTR) -> Option<T> {
    let addr = GetProcAddress(lib, name)?;
    Some(std::mem::transmute_copy(&addr))
}

fn load_pawnio_library() -> Option<HMODULE> {
    let mut candidates = vec![
        r"C:\Program Files\PawnIO\PawnIOLib.dll".to_string(),
        "PawnIOLib.dll".to_string(),
    ];
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(format!(r"{pf}\PawnIO\PawnIOLib.dll"));
    }
    if let Ok(pf86) = std::env::var("ProgramFiles(x86)") {
        candidates.push(format!(r"{pf86}\PawnIO\PawnIOLib.dll"));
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

impl PawnIoStatus {
    pub fn probe() -> Self {
        let Some(lib) = load_pawnio_library() else {
            return PawnIoStatus::Unavailable;
        };

        unsafe {
            let (Some(fn_open), Some(fn_load), Some(fn_execute), Some(fn_close)) = (
                load_sym::<FnPawnIoOpen>(lib, PCSTR(c"pawnio_open".as_ptr().cast())),
                load_sym::<FnPawnIoLoad>(lib, PCSTR(c"pawnio_load".as_ptr().cast())),
                load_sym::<FnPawnIoExecute>(lib, PCSTR(c"pawnio_execute".as_ptr().cast())),
                load_sym::<FnPawnIoClose>(lib, PCSTR(c"pawnio_close".as_ptr().cast())),
            ) else {
                let _ = FreeLibrary(lib);
                return PawnIoStatus::Unavailable;
            };

            let mut handle = HANDLE::default();
            let hr = fn_open(&mut handle);
            if hr == E_ACCESSDENIED {
                let _ = FreeLibrary(lib);
                return PawnIoStatus::NeedsAdmin;
            }
            if hr < 0 || handle.is_invalid() {
                let _ = FreeLibrary(lib);
                return PawnIoStatus::Unavailable;
            }

            // Try AMD Family 17h-1Ah (Zen 1 through Zen 5, including Ryzen 5 9600X)
            if fn_load(handle, AMD_FAMILY17_MODULE.as_ptr(), AMD_FAMILY17_MODULE.len()) >= 0 {
                return PawnIoStatus::Ready(PawnIoReader {
                    lib,
                    handle,
                    mode: PawnIoMode::AmdSmn,
                    fn_execute,
                    fn_close,
                });
            }

            // Fallback: Intel MSR module
            if fn_load(handle, INTEL_MSR_MODULE.as_ptr(), INTEL_MSR_MODULE.len()) >= 0 {
                let tj_max = read_msr(fn_execute, handle, MSR_IA32_TEMPERATURE_TARGET)
                    .map(|raw| {
                        let t = ((raw >> 16) & 0xFF) as f32;
                        if (70.0..=115.0).contains(&t) {
                            t
                        } else {
                            100.0
                        }
                    })
                    .unwrap_or(100.0);

                return PawnIoStatus::Ready(PawnIoReader {
                    lib,
                    handle,
                    mode: PawnIoMode::IntelMsr { tj_max },
                    fn_execute,
                    fn_close,
                });
            }

            let _ = fn_close(handle);
            let _ = FreeLibrary(lib);
            PawnIoStatus::Unavailable
        }
    }
}

impl PawnIoReader {
    pub fn read_cpu_temp_c(&self) -> Option<f32> {
        unsafe {
            match self.mode {
                PawnIoMode::AmdSmn => {
                    let pci_mutex = OpenMutexW(
                        SYNCHRONIZATION_SYNCHRONIZE,
                        false,
                        w!(r"Global\Access_PCI"),
                    )
                    .ok();
                    if let Some(m) = pci_mutex {
                        let _ = WaitForSingleObject(m, 50);
                    }
                    let input = [F17H_M01H_THM_TCON_CUR_TMP];
                    let mut out = [0u64; 1];
                    let mut ret_size = 0usize;
                    let hr = (self.fn_execute)(
                        self.handle,
                        PCSTR(c"ioctl_read_smn".as_ptr().cast()),
                        input.as_ptr(),
                        1,
                        out.as_mut_ptr(),
                        1,
                        &mut ret_size,
                    );
                    if let Some(m) = pci_mutex {
                        let _ = ReleaseMutex(m);
                        let _ = CloseHandle(m);
                    }
                    if hr >= 0 && ret_size >= 1 {
                        decode_amd_tctl(out[0])
                    } else {
                        None
                    }
                }
                PawnIoMode::IntelMsr { tj_max } => {
                    read_msr(self.fn_execute, self.handle, MSR_IA32_PACKAGE_THERM_STATUS)
                        .and_then(|v| decode_intel_therm(v, tj_max))
                        .or_else(|| {
                            read_msr(self.fn_execute, self.handle, MSR_IA32_THERM_STATUS)
                                .and_then(|v| decode_intel_therm(v, tj_max))
                        })
                }
            }
        }
    }
}

impl Drop for PawnIoReader {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.fn_close)(self.handle);
            let _ = FreeLibrary(self.lib);
        }
    }
}

unsafe fn read_msr(fn_execute: FnPawnIoExecute, handle: HANDLE, msr: u64) -> Option<u64> {
    let input = [msr];
    let mut out = [0u64; 1];
    let mut ret_size = 0usize;
    let hr = fn_execute(
        handle,
        PCSTR(c"ioctl_read_msr".as_ptr().cast()),
        input.as_ptr(),
        1,
        out.as_mut_ptr(),
        1,
        &mut ret_size,
    );
    if hr >= 0 && ret_size >= 1 {
        Some(out[0])
    } else {
        None
    }
}

pub fn decode_amd_tctl(raw_u64: u64) -> Option<f32> {
    let raw = (raw_u64 & 0xFFFF_FFFF) as u32;
    let cur_tmp_tj_sel = (raw >> 19) & 0x3;
    let mut temp_c = ((raw >> 21) & 0x7FF) as f32 * 0.125;
    if cur_tmp_tj_sel == 0x3 {
        temp_c -= 49.0;
    }
    if (5.0..=115.0).contains(&temp_c) {
        Some(temp_c)
    } else {
        None
    }
}

pub fn decode_intel_therm(raw: u64, tj_max: f32) -> Option<f32> {
    if (raw & (1 << 31)) == 0 {
        return None;
    }
    let readout = ((raw >> 16) & 0x7F) as f32;
    let temp_c = tj_max - readout;
    if (5.0..=115.0).contains(&temp_c) {
        Some(temp_c)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_amd_tctl_normal_and_offset() {
        // 50.0 C = 400 * 0.125
        let raw_normal = 400u64 << 21;
        assert_eq!(decode_amd_tctl(raw_normal), Some(50.0));

        // tj_sel == 3 subtracts 49 C: 800 * 0.125 = 100.0 - 49.0 = 51.0 C
        let raw_offset = (800u64 << 21) | (0x3u64 << 19);
        assert_eq!(decode_amd_tctl(raw_offset), Some(51.0));

        // Out-of-range reading rejected
        assert_eq!(decode_amd_tctl(0), None);
    }

    #[test]
    fn decodes_intel_therm_msr() {
        // Valid bit set (bit 31), delta = 38 -> 100 - 38 = 62 C
        let raw = (1u64 << 31) | (38u64 << 16);
        assert_eq!(decode_intel_therm(raw, 100.0), Some(62.0));

        // Valid bit clear -> None
        assert_eq!(decode_intel_therm(38u64 << 16, 100.0), None);
    }
}
