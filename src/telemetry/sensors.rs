use super::pawnio::PawnIoStatus;
use std::time::{Duration, Instant};
use windows::core::{w, BSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
};
use windows::Win32::System::Wmi::{
    IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

const RPC_C_AUTHN_WINNT: u32 = 10;

const HWINFO_SIGNATURE: u32 = 0x5369_5748; // "HWiS"
const HWINFO_READING_TEMP: u32 = 1;
const HWINFO_READING_FAN: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SensorSource {
    PawnIo,
    HwInfo,
    LibreHardwareMonitor,
    OpenHardwareMonitor,
    Acpi,
    #[default]
    None,
}

impl SensorSource {
    pub fn label(self) -> &'static str {
        match self {
            SensorSource::PawnIo => "PawnIO",
            SensorSource::HwInfo => "HWiNFO64",
            SensorSource::LibreHardwareMonitor => "LHM",
            SensorSource::OpenHardwareMonitor => "OHM",
            SensorSource::Acpi => "ACPI",
            SensorSource::None => "",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FanReading {
    pub name: String,
    pub rpm: u32,
}

#[derive(Debug, Clone, Default)]
pub struct SensorSample {
    pub source: SensorSource,
    pub cpu_temp_c: Option<f32>,
    pub mobo_fans: Vec<FanReading>,
    pub needs_admin_for_pawnio: bool,
}

pub struct OptionalSensors {
    com_ready: bool,
    pawnio: PawnIoStatus,
    active_source: SensorSource,
    last_probe: Instant,
}

impl OptionalSensors {
    pub fn new() -> Self {
        let com_ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        let pawnio = PawnIoStatus::probe();
        Self {
            com_ready,
            pawnio,
            active_source: SensorSource::None,
            last_probe: Instant::now() - Duration::from_secs(60),
        }
    }

    pub fn sample(&mut self) -> SensorSample {
        let mut pawnio_temp = None;
        if let PawnIoStatus::Ready(ref reader) = self.pawnio {
            pawnio_temp = reader.read_cpu_temp_c();
        }
        let needs_admin_for_pawnio = matches!(self.pawnio, PawnIoStatus::NeedsAdmin);

        // If PawnIO gives us CPU temp directly, still return it immediately.
        if let Some(temp) = pawnio_temp {
            return SensorSample {
                source: SensorSource::PawnIo,
                cpu_temp_c: Some(temp),
                mobo_fans: Vec::new(),
                needs_admin_for_pawnio: false,
            };
        }

        // Fast path: check HWiNFO shared memory if active or due for probe
        let should_probe = self.active_source == SensorSource::None
            && self.last_probe.elapsed() >= Duration::from_secs(10);

        if self.active_source == SensorSource::HwInfo || should_probe {
            if let Some(sample) = read_hwinfo_shared_mem() {
                self.active_source = SensorSource::HwInfo;
                self.last_probe = Instant::now();
                return sample;
            } else if self.active_source == SensorSource::HwInfo {
                self.active_source = SensorSource::None;
            }
        }

        if self.com_ready {
            if self.active_source == SensorSource::LibreHardwareMonitor || should_probe {
                if let Some(sample) =
                    read_ohm_wmi(w!(r"root\LibreHardwareMonitor"), SensorSource::LibreHardwareMonitor)
                {
                    self.active_source = SensorSource::LibreHardwareMonitor;
                    self.last_probe = Instant::now();
                    return sample;
                } else if self.active_source == SensorSource::LibreHardwareMonitor {
                    self.active_source = SensorSource::None;
                }
            }

            if self.active_source == SensorSource::OpenHardwareMonitor || should_probe {
                if let Some(sample) =
                    read_ohm_wmi(w!(r"root\OpenHardwareMonitor"), SensorSource::OpenHardwareMonitor)
                {
                    self.active_source = SensorSource::OpenHardwareMonitor;
                    self.last_probe = Instant::now();
                    return sample;
                } else if self.active_source == SensorSource::OpenHardwareMonitor {
                    self.active_source = SensorSource::None;
                }
            }

            if self.active_source == SensorSource::Acpi || should_probe {
                if let Some(sample) = read_acpi_thermal() {
                    self.active_source = SensorSource::Acpi;
                    self.last_probe = Instant::now();
                    return sample;
                } else if self.active_source == SensorSource::Acpi {
                    self.active_source = SensorSource::None;
                }
            }
        }

        if should_probe {
            self.last_probe = Instant::now();
        }
        SensorSample {
            needs_admin_for_pawnio,
            ..Default::default()
        }
    }
}

fn read_hwinfo_shared_mem() -> Option<SensorSample> {
    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_READ.0, false, w!(r"Global\HWiNFO_SENS_SM2")).ok()?;
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
            let _ = CloseHandle(handle);
            return None;
        }
        // Inspect header first to determine total mapped size safely
        let header_slice = std::slice::from_raw_parts(view.Value as *const u8, 44);
        let parsed = parse_hwinfo_header_size(header_slice).and_then(|total_size| {
            let full = std::slice::from_raw_parts(view.Value as *const u8, total_size);
            parse_hwinfo_buffer(full)
        });
        let _ = UnmapViewOfFile(view);
        let _ = CloseHandle(handle);
        parsed
    }
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let bytes = buf.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_f64_le(buf: &[u8], offset: usize) -> Option<f64> {
    let bytes = buf.get(offset..offset + 8)?;
    Some(f64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

fn cstr_from_slice(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

pub fn parse_hwinfo_header_size(buf: &[u8]) -> Option<usize> {
    if buf.len() < 44 {
        return None;
    }
    let signature = read_u32_le(buf, 0)?;
    if signature != HWINFO_SIGNATURE {
        return None;
    }
    let reading_offset = read_u32_le(buf, 32)? as usize;
    let reading_size = read_u32_le(buf, 36)? as usize;
    let reading_count = read_u32_le(buf, 40)? as usize;
    if reading_size < 316 || reading_count > 10_000 {
        return None;
    }
    let end = reading_offset.checked_add(reading_size.checked_mul(reading_count)?)?;
    if end > 16 * 1024 * 1024 {
        return None;
    }
    Some(end)
}

pub fn parse_hwinfo_buffer(buf: &[u8]) -> Option<SensorSample> {
    let expected = parse_hwinfo_header_size(buf)?;
    if buf.len() < expected {
        return None;
    }
    let reading_offset = read_u32_le(buf, 32)? as usize;
    let reading_size = read_u32_le(buf, 36)? as usize;
    let reading_count = read_u32_le(buf, 40)? as usize;

    let mut cpu_temp_c: Option<f32> = None;
    let mut cpu_temp_prio = 0u8;
    let mut mobo_fans = Vec::new();

    for i in 0..reading_count {
        let base = reading_offset + i * reading_size;
        let Some(entry) = buf.get(base..base + reading_size) else {
            break;
        };
        let reading_type = read_u32_le(entry, 0)?;
        let label_orig = cstr_from_slice(&entry[12..140]);
        let label_user = cstr_from_slice(&entry[140..268]);
        let label = if !label_user.is_empty() {
            label_user
        } else {
            label_orig
        };
        let value = read_f64_le(entry, 284)?;
        if !value.is_finite() {
            continue;
        }
        let lower = label.to_ascii_lowercase();

        if reading_type == HWINFO_READING_TEMP && (10.0..=115.0).contains(&value) {
            let prio = if lower.contains("tctl/tdie") || lower.contains("cpu package") {
                4
            } else if lower.contains("cpu (tdie)") || lower.contains("cpu die") {
                3
            } else if lower.contains("core max") || lower == "cpu" {
                2
            } else if lower.contains("cpu") && !lower.contains("gpu") {
                1
            } else {
                0
            };
            if prio > cpu_temp_prio {
                cpu_temp_prio = prio;
                cpu_temp_c = Some(value as f32);
            }
        } else if reading_type == HWINFO_READING_FAN
            && (100.0..=10_000.0).contains(&value)
            && !lower.contains("gpu")
        {
            mobo_fans.push(FanReading {
                name: label,
                rpm: value.round() as u32,
            });
        }
    }

    if cpu_temp_c.is_none() && mobo_fans.is_empty() {
        return None;
    }

    mobo_fans.truncate(4);
    Some(SensorSample {
        source: SensorSource::HwInfo,
        cpu_temp_c,
        mobo_fans,
        needs_admin_for_pawnio: false,
    })
}

fn connect_wmi(namespace: PCWSTR) -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let ns = BSTR::from(namespace.to_string().ok()?);
        let services = locator
            .ConnectServer(&ns, &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None)
            .ok()?;
        let _ = CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            0,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        Some(services)
    }
}

fn variant_to_string(v: &VARIANT) -> String {
    v.to_string()
}

fn variant_to_f32(v: &VARIANT) -> Option<f32> {
    let s = v.to_string();
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed
        .parse::<f32>()
        .or_else(|_| trimmed.replace(',', ".").parse::<f32>())
        .ok()
        .filter(|x| x.is_finite())
}

fn read_ohm_wmi(namespace: PCWSTR, source: SensorSource) -> Option<SensorSample> {
    let services = connect_wmi(namespace)?;
    let query = BSTR::from("SELECT Name, SensorType, Value, Identifier FROM Sensor");
    let wql = BSTR::from("WQL");
    unsafe {
        let enumerator = services
            .ExecQuery(
                &wql,
                &query,
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;

        let mut cpu_temp_c: Option<f32> = None;
        let mut cpu_temp_prio = 0u8;
        let mut mobo_fans = Vec::new();

        let mut objs = [None];
        let mut returned = 0u32;
        while enumerator
            .Next(WBEM_INFINITE, &mut objs, &mut returned)
            .is_ok()
            && returned > 0
        {
            if let Some(obj) = objs[0].take() {
                let mut v_type = VARIANT::default();
                let mut v_name = VARIANT::default();
                let mut v_id = VARIANT::default();
                let mut v_val = VARIANT::default();

                let _ = obj.Get(w!("SensorType"), 0, &mut v_type, None, None);
                let _ = obj.Get(w!("Name"), 0, &mut v_name, None, None);
                let _ = obj.Get(w!("Identifier"), 0, &mut v_id, None, None);
                let _ = obj.Get(w!("Value"), 0, &mut v_val, None, None);

                let sensor_type = variant_to_string(&v_type);
                let name = variant_to_string(&v_name);
                let id = variant_to_string(&v_id).to_ascii_lowercase();
                let lower = name.to_ascii_lowercase();

                if let Some(val) = variant_to_f32(&v_val) {
                    if sensor_type == "Temperature"
                        && (id.contains("cpu") || id.contains("amdcpu") || id.contains("intelcpu"))
                        && (10.0..=115.0).contains(&val)
                    {
                        let prio = if lower.contains("tctl/tdie") || lower.contains("package") {
                            4
                        } else if lower.contains("tdie") || lower.contains("core (tctl") {
                            3
                        } else if lower.contains("core max") || lower == "core" {
                            2
                        } else {
                            1
                        };
                        if prio > cpu_temp_prio {
                            cpu_temp_prio = prio;
                            cpu_temp_c = Some(val);
                        }
                    } else if sensor_type == "Fan"
                        && (100.0..=10_000.0).contains(&val)
                        && !id.contains("gpu")
                        && !lower.contains("gpu")
                    {
                        mobo_fans.push(FanReading {
                            name,
                            rpm: val.round() as u32,
                        });
                    }
                }
            }
        }

        if cpu_temp_c.is_none() && mobo_fans.is_empty() {
            return None;
        }
        mobo_fans.truncate(4);
        Some(SensorSample {
            source,
            cpu_temp_c,
            mobo_fans,
            needs_admin_for_pawnio: false,
        })
    }
}

fn read_acpi_thermal() -> Option<SensorSample> {
    let services = connect_wmi(w!(r"root\wmi"))?;
    let query = BSTR::from("SELECT CurrentTemperature FROM MSAcpi_ThermalZoneTemperature");
    let wql = BSTR::from("WQL");
    unsafe {
        let enumerator = services
            .ExecQuery(
                &wql,
                &query,
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;

        let mut objs = [None];
        let mut returned = 0u32;
        if enumerator
            .Next(WBEM_INFINITE, &mut objs, &mut returned)
            .is_ok()
            && returned > 0
        {
            if let Some(obj) = objs[0].take() {
                let mut v_val = VARIANT::default();
                let _ = obj.Get(w!("CurrentTemperature"), 0, &mut v_val, None, None);
                if let Ok(kelvin_tenths) = v_val.to_string().trim().parse::<u32>() {
                    let c = (kelvin_tenths as f32 / 10.0) - 273.15;
                    if (10.0..=115.0).contains(&c) {
                        return Some(SensorSample {
                            source: SensorSource::Acpi,
                            cpu_temp_c: Some(c),
                            mobo_fans: Vec::new(),
                            needs_admin_for_pawnio: false,
                        });
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fake_hwinfo(readings: &[(u32, &str, f64)]) -> Vec<u8> {
        let header_size = 44usize;
        let reading_size = 316usize;
        let total = header_size + reading_size * readings.len();
        let mut buf = vec![0u8; total];
        buf[0..4].copy_from_slice(&HWINFO_SIGNATURE.to_le_bytes());
        buf[32..36].copy_from_slice(&(header_size as u32).to_le_bytes());
        buf[36..40].copy_from_slice(&(reading_size as u32).to_le_bytes());
        buf[40..44].copy_from_slice(&(readings.len() as u32).to_le_bytes());

        for (i, (rtype, label, val)) in readings.iter().enumerate() {
            let base = header_size + i * reading_size;
            buf[base..base + 4].copy_from_slice(&rtype.to_le_bytes());
            let lb = label.as_bytes();
            let n = lb.len().min(127);
            buf[base + 12..base + 12 + n].copy_from_slice(&lb[..n]);
            buf[base + 284..base + 292].copy_from_slice(&val.to_le_bytes());
        }
        buf
    }

    #[test]
    fn parses_valid_hwinfo_buffer() {
        let buf = build_fake_hwinfo(&[
            (HWINFO_READING_TEMP, "CPU (Tctl/Tdie)", 64.5),
            (HWINFO_READING_FAN, "CPU Fan", 1320.0),
            (HWINFO_READING_FAN, "GPU Fan", 1600.0),
        ]);
        let sample = parse_hwinfo_buffer(&buf).expect("should parse valid hwinfo");
        assert_eq!(sample.source, SensorSource::HwInfo);
        assert_eq!(sample.cpu_temp_c, Some(64.5));
        assert_eq!(sample.mobo_fans.len(), 1);
        assert_eq!(sample.mobo_fans[0].rpm, 1320);
    }

    #[test]
    fn rejects_invalid_or_truncated_hwinfo() {
        assert!(parse_hwinfo_buffer(&[]).is_none());
        let mut bad = build_fake_hwinfo(&[(HWINFO_READING_TEMP, "CPU Package", 55.0)]);
        bad.truncate(bad.len() - 10);
        assert!(parse_hwinfo_buffer(&bad).is_none());
        let mut wrong_sig = build_fake_hwinfo(&[(HWINFO_READING_TEMP, "CPU Package", 55.0)]);
        wrong_sig[0] = 0;
        assert!(parse_hwinfo_buffer(&wrong_sig).is_none());
    }
}
