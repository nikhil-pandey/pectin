//! IOAccelerator utilization derived from the three V3D busy counters.
#![forbid(unsafe_code)]

#[repr(C)]
pub struct BusyTime {
    pub cl_us: u64,
    pub csd_us: u64,
    pub tfu_us: u64,
}

#[repr(C)]
pub struct Utilization {
    pub device: u8,
    pub renderer: u8,
    pub tiler: u8,
}

impl BusyTime {
    pub fn utilization(self, previous: Self, elapsed_us: u64) -> Utilization {
        // A counter that moved backwards contributes nothing to this interval.
        let cl = self.cl_us.saturating_sub(previous.cl_us);
        let csd = self.csd_us.saturating_sub(previous.csd_us);
        let tfu = self.tfu_us.saturating_sub(previous.tfu_us);
        let percent = |busy: u64| {
            if elapsed_us == 0 {
                return 0; // Registration establishes the baseline.
            }
            (busy.wrapping_mul(100) / elapsed_us).min(100) as u8
        };

        // Control lists combine binning and rendering. Both estimates include
        // this time, but it contributes only once to the device total.
        Utilization {
            device: percent(cl.wrapping_add(csd).wrapping_add(tfu)),
            renderer: percent(cl.wrapping_add(csd)),
            tiler: percent(cl.wrapping_add(tfu)),
        }
    }
}
