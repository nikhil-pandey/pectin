//! RP1 receiver sequences from cam_rp1_regs.hpp at fa7c578.
//! Register offsets follow raspberrypi/linux rp1-cfe/{dphy,csi2}.c.
#![forbid(unsafe_code)]

pub trait Bus {
    fn read(&self, reg: u32) -> u32;
    fn write(&self, reg: u32, value: u32);
    fn delay(&self, us: u32);
}

// Synopsys D-PHY table 5-7. Each threshold is inclusive in Mbps per lane.
#[rustfmt::skip]
const HS_FREQUENCIES: &[(u16, u8)] = &[
    (  89, 0x00), (  99, 0x10), ( 109, 0x20), ( 119, 0x30),
    ( 129, 0x01), ( 139, 0x11), ( 149, 0x21), ( 159, 0x31),
    ( 169, 0x02), ( 179, 0x12), ( 189, 0x22), ( 204, 0x32),
    ( 219, 0x03), ( 234, 0x13), ( 249, 0x23), ( 274, 0x33),
    ( 299, 0x04), ( 324, 0x14), ( 349, 0x25), ( 399, 0x35),
    ( 449, 0x05), ( 499, 0x16), ( 549, 0x26), ( 599, 0x37),
    ( 649, 0x07), ( 699, 0x17), ( 749, 0x27), ( 799, 0x39),
    ( 849, 0x09), ( 899, 0x19), ( 949, 0x29), ( 999, 0x3a),
    (1049, 0x0a), (1099, 0x1a), (1149, 0x2a), (1199, 0x3b),
    (1249, 0x0b), (1299, 0x1b), (1349, 0x2b), (1399, 0x3c),
    (1449, 0x0c), (1499, 0x1c), (1500, 0x2c),
];

pub fn range(mbps: u32) -> Option<u8> {
    if mbps < 80 {
        return None;
    }
    HS_FREQUENCIES
        .iter()
        .find(|&&(limit, _)| mbps <= u32::from(limit))
        .map(|&(_, code)| code)
}

const RESET: u32 = 0x08;
const SHUTDOWN: u32 = 0x40;
const PHY_RESET: u32 = 0x44;
const TEST_CLOCK: u32 = 0x50;
const TEST_DATA: u32 = 0x54;

fn start_phy(bus: &impl Bus, lanes: u32, mhz: u32) -> Option<u8> {
    if !(1..=4).contains(&lanes) || mhz > 750 {
        return None;
    }
    let code = range(mhz * 2)?;
    let settle = |reg, value, us| {
        bus.write(reg, value);
        bus.delay(us);
    };
    bus.write(RESET, 0);
    bus.write(SHUTDOWN, 0);
    bus.write(PHY_RESET, 0);
    settle(TEST_CLOCK, 1, 5);
    settle(TEST_CLOCK, 0, 5);
    bus.write(0x04, lanes - 1);

    // Latch the lane-0 HS range address on the falling edge and data on the rising edge.
    bus.write(TEST_CLOCK, 2);
    bus.write(TEST_DATA, 0x44);
    settle(TEST_DATA, (1 << 16) | 0x44, 1);
    settle(TEST_CLOCK, 0, 1);
    settle(TEST_DATA, u32::from(code) << 1, 1);
    settle(TEST_CLOCK, 2, 1);
    bus.read(TEST_DATA);
    bus.write(TEST_CLOCK, 0);

    settle(SHUTDOWN, 1, 15);
    settle(PHY_RESET, 1, 15);
    settle(RESET, u32::MAX, 20);
    Some(code)
}

fn stop_phy(bus: &impl Bus) {
    bus.write(RESET, 0);
    bus.write(PHY_RESET, 0);
    bus.write(SHUTDOWN, 0);
}

pub fn stride(width: u32, bpp: u8) -> u32 {
    let bytes = match bpp {
        10 => width.wrapping_mul(5).wrapping_add(3) / 4,
        12 => width.wrapping_mul(3).wrapping_add(1) / 2,
        _ => width,
    };
    bytes.wrapping_add(63) & !63
}

#[repr(C)]
pub struct Layout {
    pub stride: u32,
    pub bytes: u32,
}

/// Keep the stride for diagnostics even when the frame cannot be allocated.
pub fn layout(width: u32, height: u32, bpp: u8) -> Layout {
    let stride = stride(width, bpp);
    // Both factors are 32-bit. Retain the original 16 MiB per-slot limit.
    let bytes = u64::from(stride) * u64::from(height);
    Layout {
        stride,
        bytes: if bytes <= 16 * 1024 * 1024 {
            bytes as u32
        } else {
            0
        },
    }
}

const fn capture_word(packet_type: u8) -> u32 {
    (1 << 29) | (7 << 13) | (((packet_type & 63) as u32) << 7) | 1
}

// Mirror the two C++ static_asserts in cam_rp1_host_test.cpp. Its constexpr
// calls cannot cross the ABI, even when the workload links the Rust driver.
const _: () = {
    assert!(capture_word(0x2b) == 0x2000_f581);
    assert!(capture_word(0x2c) == 0x2000_f601);
};

struct Channel<'a, B> {
    bus: &'a B,
    channel: u32,
}

impl<B: Bus> Channel<'_, B> {
    fn write(&self, reg: u32, value: u32) {
        self.bus
            .write(self.channel.wrapping_mul(0x40).wrapping_add(reg), value);
    }

    fn stop(&self) {
        self.write(0x28, 1 << 3);
        // Force idle, then commit two zero low addresses separately.
        self.write(0x2c, 0);
        self.write(0x2c, 0);
    }

    fn buffer(&self, address: u64, stride: u32, size: u32) {
        self.write(0x30, stride >> 4);
        self.write(0x34, size >> 4);
        self.write(0x3c, (address >> 36) as u32);
        self.write(0x2c, (address >> 4) as u32); // ADDR0 latches the preceding writes.
    }

    fn arm(
        &self,
        packet_type: u8,
        width: u32,
        height: u32,
        address: u64,
        stride: u32,
        size: u32,
    ) -> u32 {
        self.write(0x44, 0);
        self.write(0x40, (height << 16) | (width & 0xffff));
        let control = capture_word(packet_type);
        self.write(0x28, control);
        self.buffer(address, stride, size);
        control
    }
}

// Channel 0 completion in cam_rp1_csi.cpp at af67017. The IRQ handler and
// polling path share this operation. Neither lends the DMA allocation.
const STATUS: u32 = 0;
const FRAME_END: u32 = 1 << 4;
const FRAME_END_ACK: u32 = 1 << 8;
const CHANNEL_STATUS: u32 = 1 | FRAME_END | FRAME_END_ACK | (1 << 12) | (1 << 16);

#[repr(C)]
pub struct Target {
    pub physical: u64,
    pub stride: u32,
    pub bytes: u32,
}

// Receiver setup in cam_rp1_csi.cpp at 357648e. MIPICFG and CSI-2
// are distinct mappings even where their register offsets coincide.
const MIPI_CONFIG: u32 = 0x04;
const MIPI_INTERRUPTS: u32 = 0x2c;
const CSI_QOS: u32 = 0x04;
const CSI_IRQ_MASK: u32 = 0x20;
const CSI_CONTROL: u32 = 0x24;

#[repr(C)]
pub struct Receiver<B> {
    pub mipi: B,
    pub phy: B,
    pub csi: B,
}

#[repr(C)]
pub struct Setup {
    pub first: Target,
    pub lanes: u32,
    pub mhz: u32,
    pub width: u32,
    pub height: u32,
    pub packet_type: u8,
}

#[repr(C)]
#[derive(Default)]
pub struct Armed {
    pub dma: u64,
    pub control: u32,
    pub ready: bool,
}

impl<B: Bus> Receiver<B> {
    pub fn start(&self, setup: &Setup, code: &mut u8) -> Armed {
        self.mipi.write(MIPI_CONFIG, 1); // Select CSI.
        self.mipi.write(MIPI_INTERRUPTS, 1 | (1 << 2)); // DMA and host.
        let Some(range) = start_phy(&self.phy, setup.lanes, setup.mhz) else {
            // Preserve the MIPICFG writes and leave the CSI channel alone.
            return Armed::default();
        };
        *code = range;

        let channel = Channel {
            bus: &self.csi,
            channel: 0,
        };
        channel.stop();
        self.csi.write(CSI_IRQ_MASK, 0x1f);
        self.csi.write(CSI_CONTROL, 1); // EOP is EOL.
        self.csi.write(CSI_QOS, 0);
        self.csi.write(STATUS, u32::MAX);
        let dma = pectin_platform_pcie::dma(setup.first.physical);
        let control = channel.arm(
            setup.packet_type,
            setup.width,
            setup.height,
            dma,
            setup.first.stride,
            setup.first.bytes,
        );
        Armed {
            dma,
            control,
            ready: true,
        }
    }

    pub fn stop(&self, channel: u32, streaming: bool) {
        Channel {
            bus: &self.csi,
            channel,
        }
        .stop();
        // A failed stream-on retires the channel and PHY only.
        if streaming {
            self.csi.write(CSI_IRQ_MASK, 0);
            self.csi.write(STATUS, u32::MAX);
            self.mipi.write(MIPI_INTERRUPTS, 0);
        }
        stop_phy(&self.phy);
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Advance {
    pub completed: u32,
    pub next: u32,
    pub advanced: bool,
}

pub fn advance(
    bus: &impl Bus,
    completed_after_barrier: impl FnOnce() -> u32,
    target: impl FnOnce(u32) -> Target,
) -> Advance {
    let status = bus.read(STATUS);
    if status & (FRAME_END | FRAME_END_ACK) == 0 {
        return Advance::default();
    }
    bus.write(STATUS, status & CHANNEL_STATUS);
    let completed = completed_after_barrier();
    let next = completed.wrapping_add(1) % 2;
    let target = target(next);
    let channel = Channel { bus, channel: 0 };
    channel.buffer(
        pectin_platform_pcie::dma(target.physical),
        target.stride,
        target.bytes,
    );
    // The caller executes dsb sy before publishing either index or the sequence.
    Advance {
        completed,
        next,
        advanced: true,
    }
}
