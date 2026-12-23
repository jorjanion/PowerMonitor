use super::gpu_nvml::{GpuSample, PidGpuUsage};
use std::collections::HashMap;
use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};

const PDH_MORE_DATA: u32 = 0x8000_07D2;

pub struct FallbackGpuSampler {
    name: String,
    vram_total_bytes: u64,
    pdh_query: isize,
    pdh_engine_counter: isize,
    pdh_mem_counter: isize,
}

impl FallbackGpuSampler {
    pub fn new() -> Self {
        let (name, vram_total_bytes) = query_dxgi_primary_adapter();
        let (pdh_query, pdh_engine_counter, pdh_mem_counter) = init_gpu_pdh();
        Self {
            name,
            vram_total_bytes,
            pdh_query,
            pdh_engine_counter,
            pdh_mem_counter,
        }
    }

    pub fn sample_per_pid(&self) -> (f32, u64, HashMap<u32, PidGpuUsage>) {
        let mut per_pid: HashMap<u32, PidGpuUsage> = HashMap::new();
        let mut total_3d = 0.0f32;
        let mut dedicated_used = 0u64;

        if self.pdh_query == 0 {
            return (0.0, 0, per_pid);
        }

        unsafe {
            if PdhCollectQueryData(self.pdh_query) != 0 {
                return (0.0, 0, per_pid);
            }

            if self.pdh_engine_counter != 0 {
                for (instance, val) in read_pdh_array(self.pdh_engine_counter) {
                    if !instance.contains("engtype_3D") && !instance.contains("engtype_3d") {
                        continue;
                    }
                    let clamped = (val as f32).clamp(0.0, 100.0);
                    total_3d += clamped;
                    if let Some(pid) = parse_pid_from_instance(&instance) {
                        let entry = per_pid.entry(pid).or_default();
                        entry.sm_util_pct = (entry.sm_util_pct + clamped).min(100.0);
                        entry.is_graphics = true;
                    }
                }
            }

            if self.pdh_mem_counter != 0 {
                for (_instance, val) in read_pdh_array(self.pdh_mem_counter) {
                    if val > 0.0 {
                        dedicated_used = dedicated_used.saturating_add(val as u64);
                    }
                }
            }
        }

        (total_3d.clamp(0.0, 100.0), dedicated_used, per_pid)
    }

    pub fn sample(&self) -> GpuSample {
        let (gpu_pct, vram_used_bytes, per_pid) = self.sample_per_pid();
        GpuSample {
            available: !self.name.is_empty(),
            name: self.name.clone(),
            gpu_pct,
            mem_util_pct: if self.vram_total_bytes > 0 {
                ((vram_used_bytes as f64 / self.vram_total_bytes as f64) * 100.0).clamp(0.0, 100.0)
                    as f32
            } else {
                0.0
            },
            temp_c: None,
            fan_pct: None,
            fan_rpm: None,
            graphics_clock_mhz: None,
            memory_clock_mhz: None,
            vram_used_bytes,
            vram_total_bytes: self.vram_total_bytes,
            power_watts: None,
            per_pid,
        }
    }
}

impl Drop for FallbackGpuSampler {
    fn drop(&mut self) {
        if self.pdh_query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.pdh_query);
            }
            self.pdh_query = 0;
        }
    }
}

fn query_dxgi_primary_adapter() -> (String, u64) {
    unsafe {
        let Ok(factory): windows::core::Result<IDXGIFactory1> = CreateDXGIFactory1() else {
            return ("GPU".to_string(), 0);
        };
        let mut best_name = String::new();
        let mut best_vram = 0u64;
        let mut idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(idx) {
            idx += 1;
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let vram = desc.DedicatedVideoMemory as u64;
            if best_name.is_empty() || vram > best_vram {
                let nul = desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len());
                best_name = String::from_utf16_lossy(&desc.Description[..nul])
                    .trim()
                    .to_string();
                best_vram = vram;
            }
        }
        if best_name.is_empty() {
            ("GPU".to_string(), 0)
        } else {
            (best_name, best_vram)
        }
    }
}

fn init_gpu_pdh() -> (isize, isize, isize) {
    unsafe {
        let mut query: isize = 0;
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
            return (0, 0, 0);
        }
        let mut engine_counter: isize = 0;
        let _ = PdhAddEnglishCounterW(
            query,
            w!(r"\GPU Engine(*)\Utilization Percentage"),
            0,
            &mut engine_counter,
        );
        let mut mem_counter: isize = 0;
        let _ = PdhAddEnglishCounterW(
            query,
            w!(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            0,
            &mut mem_counter,
        );
        let _ = PdhCollectQueryData(query);
        (query, engine_counter, mem_counter)
    }
}

unsafe fn read_pdh_array(counter: isize) -> Vec<(String, f64)> {
    let mut buf_size = 0u32;
    let mut item_count = 0u32;
    let status = PdhGetFormattedCounterArrayW(
        counter,
        PDH_FMT_DOUBLE,
        &mut buf_size,
        &mut item_count,
        None,
    );
    if status != PDH_MORE_DATA || buf_size == 0 || buf_size > 8 * 1024 * 1024 {
        return Vec::new();
    }
    let word_count = (buf_size as usize).div_ceil(8);
    let mut raw = vec![0u64; word_count];
    let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    let status = PdhGetFormattedCounterArrayW(
        counter,
        PDH_FMT_DOUBLE,
        &mut buf_size,
        &mut item_count,
        Some(items_ptr),
    );
    if status != 0 {
        return Vec::new();
    }
    let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if item.szName.is_null() {
            continue;
        }
        let v = item.FmtValue.Anonymous.doubleValue;
        if !v.is_finite() || v <= 0.0 {
            continue;
        }
        let name = item.szName.to_string().unwrap_or_default();
        out.push((name, v));
    }
    out
}

pub fn parse_pid_from_instance(instance: &str) -> Option<u32> {
    let start = instance.find("pid_")? + 4;
    let rest = &instance[start..];
    let end = rest.find('_').unwrap_or(rest.len());
    rest[..end].parse::<u32>().ok().filter(|&p| p > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_pid_from_pdh_gpu_instance() {
        assert_eq!(
            parse_pid_from_instance("pid_12345_luid_0x00000000_0x0001_phys_0_eng_0_engtype_3D"),
            Some(12345)
        );
        assert_eq!(parse_pid_from_instance("luid_0x0001"), None);
    }
}
