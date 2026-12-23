pub mod cpu_ram;
pub mod gpu_fallback;
pub mod gpu_nvml;
pub mod pawnio;
pub mod sensors;

use self::cpu_ram::CpuRamSample;
use self::gpu_nvml::GpuSample;
use self::sensors::SensorSample;

#[derive(Debug, Clone)]
pub struct RingBuffer<const N: usize> {
    data: [f32; N],
    head: usize,
    len: usize,
}

impl<const N: usize> Default for RingBuffer<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> RingBuffer<N> {
    pub const fn new() -> Self {
        Self {
            data: [0.0; N],
            head: 0,
            len: 0,
        }
    }

    pub fn push(&mut self, value: f32) {
        if N == 0 {
            return;
        }
        self.data[self.head] = value;
        self.head = (self.head + 1) % N;
        if self.len < N {
            self.len += 1;
        }
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.len
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn ordered_vec(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.len);
        if self.len == 0 {
            return out;
        }
        let start = if self.len < N { 0 } else { self.head };
        for i in 0..self.len {
            out.push(self.data[(start + i) % N]);
        }
        out
    }

    #[allow(dead_code)]
    pub fn latest(&self) -> Option<f32> {
        if self.len == 0 {
            None
        } else {
            let idx = (self.head + N - 1) % N;
            Some(self.data[idx])
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct HardwareSnapshot {
    pub cpu_ram: CpuRamSample,
    pub gpu: GpuSample,
    pub sensors: SensorSample,
}

#[derive(Debug, Clone, Default)]
pub struct TelemetryHistory {
    pub cpu_pct: RingBuffer<60>,
    pub gpu_pct: RingBuffer<60>,
    pub ram_pct: RingBuffer<60>,
    pub bg_cpu_pct: RingBuffer<60>,
    pub gpu_temp_c: RingBuffer<60>,
}

impl TelemetryHistory {
    pub fn record(&mut self, hw: &HardwareSnapshot, bg_cpu_pct: f32) {
        self.cpu_pct.push(hw.cpu_ram.cpu_pct);
        self.gpu_pct.push(hw.gpu.gpu_pct);
        self.ram_pct.push(hw.cpu_ram.ram_pct);
        self.bg_cpu_pct.push(bg_cpu_pct);
        if let Some(t) = hw.gpu.temp_c {
            self.gpu_temp_c.push(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_preserves_order_and_capacity() {
        let mut rb = RingBuffer::<3>::new();
        assert!(rb.is_empty());
        rb.push(1.0);
        rb.push(2.0);
        assert_eq!(rb.ordered_vec(), vec![1.0, 2.0]);
        assert_eq!(rb.latest(), Some(2.0));
        rb.push(3.0);
        rb.push(4.0);
        assert_eq!(rb.len(), 3);
        assert_eq!(rb.ordered_vec(), vec![2.0, 3.0, 4.0]);
        assert_eq!(rb.latest(), Some(4.0));
    }
}
