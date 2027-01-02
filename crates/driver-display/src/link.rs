// SPDX-License-Identifier: MIT
//! BCM2712 modesetting for both HDMI ports. Stage all images before
//! changing any registers or shared clocks.

pub mod apertures;
pub mod clocks;
pub mod completion;
pub mod drive;
pub mod phy;
pub mod pipeline;
pub mod prepare;
pub mod selection;
pub mod sink;

use pectin_driver_audio::hdmi::clock::{self, MAX_PIXEL_HZ, MIN_PIXEL_HZ};

const ORDINARY_MAX_HZ: u32 = 340_000_000;

#[repr(u32)]
#[derive(PartialEq, Eq)]
pub enum Rate {
    Invalid,
    Ordinary,
    High,
}

pub fn classify(hz: u64) -> Rate {
    if hz == 0 || hz > u64::from(MAX_PIXEL_HZ) {
        Rate::Invalid
    } else if hz <= u64::from(ORDINARY_MAX_HZ) {
        Rate::Ordinary
    } else {
        Rate::High
    }
}

pub fn permits(hz: u32, limit_millions: u32, scdc: bool) -> bool {
    match classify(hz.into()) {
        Rate::Invalid => return false,
        Rate::High if !scdc => return false,
        _ => {}
    }
    limit_millions == 0 || hz.div_ceil(1_000_000) <= limit_millions
}

// The BCM2712 rate manager uses a Q9.22 multiplier, a
// 54 MHz reference and five oscillator cycles per divisor step.
#[repr(C)]
#[derive(Default)]
pub struct Plan {
    pub first: u32,
    pub last: u32,
    pub divider: u32,
    pub nominal: u64,
    pub count: u32,
    pub divider_word: u32,
    pub count_word: u32,
    pub word_mode: u32,
    pub profile: u32,
}

// Keep the fixed-size builders in the caller's code generation unit. Copying
// a returned image via the compiler's memcpy can clobber XNU's reserved x18.
#[inline(always)]
pub fn make_plan(hz: u32) -> Option<Plan> {
    use clock::{COUNT_TAG, DIVIDER_TAG, LOWER_HZ, REFERENCE_HZ, SCALE, UPPER_HZ};
    const MIN_DIVIDER: u64 = 2;
    const MAX_DIVIDER: u64 = 47;
    const MID_PROFILE: u32 = 222_000_000;
    const HIGH_PROFILE: u32 = 297_000_000;
    // For this board the count bounds never narrow the oscillator window.
    const _: () = {
        assert!(
            LOWER_HZ * SCALE >= REFERENCE_HZ
                && UPPER_HZ * SCALE <= (clock::COUNT_MASK as u64) * REFERENCE_HZ
        );
        assert!(LOWER_HZ < UPPER_HZ && UPPER_HZ <= u64::MAX / 2);
        assert!(MIN_DIVIDER > 0 && MIN_DIVIDER <= MAX_DIVIDER && MAX_DIVIDER < DIVIDER_TAG as u64);
        assert!(MIN_PIXEL_HZ > 0 && MIN_PIXEL_HZ < MID_PROFILE && MID_PROFILE < HIGH_PROFILE);
        assert!(HIGH_PROFILE <= ORDINARY_MAX_HZ && ORDINARY_MAX_HZ <= MAX_PIXEL_HZ);
    };

    if !(MIN_PIXEL_HZ..=MAX_PIXEL_HZ).contains(&hz) {
        return None;
    }
    let step = u64::from(hz) * clock::STRIDE;
    // Only the maximum pixel rate includes the upper PLL endpoint.
    let ceiling = if hz == MAX_PIXEL_HZ {
        UPPER_HZ
    } else {
        UPPER_HZ - 1
    };
    let first = LOWER_HZ.div_ceil(step).max(MIN_DIVIDER);
    let last = (ceiling / step).min(MAX_DIVIDER);
    if first > last {
        return None;
    }
    let divider = first + (last - first) / 2;
    let internal = step * divider;
    let count = (internal * SCALE / REFERENCE_HZ) as u32;
    Some(Plan {
        first: first as u32,
        last: last as u32,
        divider: divider as u32,
        nominal: internal * 2,
        count,
        divider_word: DIVIDER_TAG | divider as u32,
        count_word: COUNT_TAG | count,
        // The PHY switches at 340 MHz. SCDC is required only above it.
        word_mode: if hz < ORDINARY_MAX_HZ { 0 } else { 3 },
        profile: match hz {
            ..MID_PROFILE => 0,
            MID_PROFILE..HIGH_PROFILE => 1,
            _ => 2,
        },
    })
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Axis {
    pub active: u16,
    pub blanking: u16,
    pub front: u16,
    pub sync: u16,
}

impl Axis {
    fn back(self) -> i32 {
        i32::from(self.blanking) - i32::from(self.front) - i32::from(self.sync)
    }

    // The valve keeps all sixteen bits of each porch and sync count.
    fn counts(self) -> [u32; 2] {
        [
            (self.back() as u32) << 16 | u32::from(self.sync),
            u32::from(self.front) << 16 | u32::from(self.active),
        ]
    }
}

pub fn fits_vertical(height: u16, blank: u16, fp: u16, sw: u16) -> bool {
    let axis = Axis {
        active: height,
        blanking: blank,
        front: fp,
        sync: sw,
    };
    (1..=31).contains(&sw) && (1..=511).contains(&axis.back())
}

#[repr(C)]
pub struct Request {
    pub h: Axis,
    pub v: Axis,
    pub hpositive: bool,
    pub vpositive: bool,
    pub hz: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Raster {
    pub x1: u32,
    pub x2: u32,
    pub y1: u32,
    pub y2: u32,
    pub y2alt: u32,
    pub counts: [u32; 4],
}

#[inline(always)]
pub fn raster(request: &Request, address: u64, stride: u32) -> Option<Raster> {
    let h = request.h;
    let v = request.v;
    if address == 0
        || !(640..=4096).contains(&h.active)
        || !(480..=2160).contains(&v.active)
        || !(MIN_PIXEL_HZ..=MAX_PIXEL_HZ).contains(&request.hz)
        || h.sync == 0
        || h.back() <= 0
        || !fits_vertical(v.active, v.blanking, v.front, v.sync)
        || stride < u32::from(h.active) * 4
    {
        return None;
    }
    let [h1, h2] = h.counts();
    let [v1, v2] = v.counts();
    // Only the low bits of each count reach the HDMI encoder.
    // The two progressive fields share the same second word.
    const X1: u32 = 0x1fff_3fff;
    const X2: u32 = 0x07ff_07ff;
    const H_SHIFT: u32 = 14;
    const V_SHIFT: u32 = 15;
    const _: () = {
        assert!(X1 == ((0x1fff << 16) | 0x3fff) && X2 == ((0x7ff << 16) | 0x7ff));
        let flags = (1 << H_SHIFT) | (1 << V_SHIFT);
        assert!(flags == 0xc000 && flags & X1 == 0);
    };
    let polarities =
        u32::from(request.hpositive) << H_SHIFT | u32::from(request.vpositive) << V_SHIFT;
    Some(Raster {
        x1: (h2 & X1) | polarities,
        x2: h1 & X2,
        y1: u32::from(v.sync) << 24 | u32::from(v.active),
        y2: v.back() as u32,
        y2alt: v.back() as u32,
        counts: [h1, h2, v1, v2],
    })
}

pub fn startup(old: u32, hpositive: bool, vpositive: bool) -> u32 {
    const H_POLARITY: u32 = 1 << 27;
    const V_POLARITY: u32 = 1 << 28;
    const REQUIRED: u32 = (1 << 31) | (1 << 30) | (1 << 29) | (1 << 23) | (1 << 16);
    // The control register encodes negative sync pulses with set bits.
    let retained = old & !(H_POLARITY | V_POLARITY);
    retained | REQUIRED | u32::from(!hpositive) << 27 | u32::from(!vpositive) << 28
}

pub type AviImage = pectin_driver_audio::hdmi::packet::Image;

fn checksum(bytes: &[u8; 17]) -> u8 {
    bytes.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte))
}

// Keep both builders in the caller. Copying a temporary 36-byte image
// otherwise pulls in the freestanding memcpy, which clobbers XNU's x18.
#[inline(always)]
fn encode(bytes: &[u8; 17]) -> Option<AviImage> {
    if bytes[..3] != [0x82, 2, 13]
        || bytes[8..].iter().any(|&byte| byte != 0)
        || checksum(bytes) != 0
    {
        return None;
    }
    let mut image = [0; 9];
    image[0] = 0x000d_0282;
    image[1] = u32::from_le_bytes([bytes[3], bytes[4], bytes[5], bytes[6]]);
    image[2] = u32::from(bytes[7]);
    Some(image)
}

// The board uses square pixels, A0 clear and R = 8. VIC is seven bits in AVI v2.
#[inline(always)]
pub fn metadata(width: u16, height: u16, vic: u8, hdr: bool) -> Option<AviImage> {
    let w = u32::from(width);
    let h = u32::from(height);
    let picture = if w == 0 || h == 0 {
        0
    } else if w * 3 == h * 4 {
        1
    } else if w * 9 == h * 16 {
        2
    } else {
        0
    };
    let mut bytes = [0u8; 17];
    bytes[..3].copy_from_slice(&[0x82, 2, 13]);
    bytes[5] = picture << 4 | 8;
    bytes[6] = 8;
    bytes[7] = if vic <= 127 { vic } else { 0 };
    if hdr {
        bytes[5] |= 0xc0;
        bytes[6] |= 0x60;
    }
    bytes[3] = checksum(&bytes).wrapping_neg();
    encode(&bytes)
}

#[repr(C)]
pub struct Channel {
    pub control0: u32,
    pub control1: u32,
    pub head: u32,
    pub buffer: u32,
    pub status: u32,
    pub active: u32,
}

// HVS register byte offsets. C0 and D0 have different channel strides.
pub const fn channel(later: bool, index: u32) -> Channel {
    let (first, stride, head) = if later {
        (0x100u32, 0x40, 0x110u32)
    } else {
        (0x30, 0x20, 0x3c)
    };
    let offset = index.wrapping_mul(stride);
    let control0 = first.wrapping_add(offset);
    let head = head.wrapping_add(offset);
    Channel {
        control0,
        control1: control0.wrapping_add(4),
        head,
        buffer: head.wrapping_add(4),
        status: head.wrapping_add(8),
        active: head.wrapping_add(12),
    }
}

// The mode setter initializes all three composite buffers before publishing
// a list. Keep the channel offsets inside the HVS aperture and disjoint from
// the two global priority registers on both revisions.
const _: () = {
    let mut model = 0;
    while model < 2 {
        let later = model == 1;
        let priority = selection::priority_offset(later);
        let first = channel(later, 0);
        let stride = channel(later, 1).control0 - first.control0;
        assert!(stride == if later { 0x40 } else { 0x20 });
        assert!(first.control0 == if later { 0x100 } else { 0x30 });
        assert!(first.head == if later { 0x110 } else { 0x3c });
        assert!(first.active + 4 <= first.control0 + stride);
        let mut index = 0;
        while index < 3 {
            let c = channel(later, index);
            assert!(c.control0 == first.control0 + index * stride);
            assert!(c.control1 == c.control0 + 4 && c.head == first.head + index * stride);
            assert!(c.buffer == c.head + 4 && c.status == c.head + 8 && c.active == c.head + 12);
            assert!(c.buffer == [[0x40, 0x60, 0x80], [0x114, 0x154, 0x194]][model][index as usize]);
            assert!(c.active <= 0x1a000 - 4);
            assert!(c.active < priority || c.control0 >= priority + 8);
            index += 1;
        }
        model += 1;
    }
};

pub const fn prefetch(cursor: bool, port: u32) -> u32 {
    let slot = if cursor { port.wrapping_add(2) } else { port };
    let id = if cursor {
        15u32.wrapping_sub(port)
    } else {
        port.wrapping_add(1)
    };
    // Four equal shares of the 1024 units, two primaries and two cursors.
    (slot << 24) | (id << 10)
}

pub(crate) const PLANE_WORDS: usize = 10;
pub(crate) const LIST_BASE: u32 = 0x4000;
pub(crate) const LIST_CAPACITY: u32 = 4096;
const PITCH_MASK: u32 = 0x1ffff;
const HIGH_MASK: u32 = 0xff;
const _: () = assert!((prefetch(false, 0) | prefetch(false, 1)) & HIGH_MASK == 0);

#[repr(C)]
#[derive(Default)]
pub struct Plane {
    pub words: [u32; PLANE_WORDS],
    pub control: u32,
}

#[repr(C)]
pub struct PlaneRequest {
    pub address: u64,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub context: u32,
    pub port: u32,
    pub later: bool,
    pub ten_bits: bool,
}

#[inline(always)]
pub fn plane(input: &PlaneRequest) -> Option<Plane> {
    if input.port > 1 || !(1..=32768).contains(&input.width) || !(1..=65536).contains(&input.height)
    {
        return None;
    }
    let w = input.width - 1;
    let h = input.height - 1;
    // D0 moves blending into the command. Each list spans eight plane words
    // and the terminal. The high address and pitch fields are projections.
    let (command, alpha) = if input.later {
        (0x490c_c000, 0x0000_fff0)
    } else {
        (0x4900_c000, 0x4000_fff0)
    };
    let format = if input.ten_bits { 16 } else { 7 };
    const MARKER: u32 = 1 << 31;
    Some(Plane {
        words: [
            command | format,
            0,
            alpha,
            h << 16 | w,
            input.context,
            prefetch(false, input.port) | ((input.address >> 32) as u32 & HIGH_MASK),
            input.address as u32,
            input.stride & PITCH_MASK,
            MARKER,
            MARKER,
        ],
        control: MARKER | w << 16 | h,
    })
}

#[repr(C)]
pub struct Storage {
    pub address: u64,
    pub stride: u32,
    pub slot: u32,
    pub height: u16,
}

impl Storage {
    fn bytes(&self) -> u64 {
        u64::from(self.stride) * u64::from(self.height)
    }

    // Validate the complete allocation before projecting the plane.
    pub fn fits(&self) -> bool {
        const LIMIT: u64 = (HIGH_MASK as u64 + 1) << 32;
        self.stride <= PITCH_MASK
            && self.address < LIMIT
            && self.bytes() <= LIMIT - self.address
            && self.slot <= LIST_CAPACITY - PLANE_WORDS as u32
    }
}

pub fn separate(a: Storage, b: Storage) -> bool {
    let first = u64::from(a.slot);
    let second = u64::from(b.slot);
    let words = PLANE_WORDS as u64;
    (first + words <= second || second + words <= first)
        && (a.address.wrapping_add(a.bytes()) <= b.address
            || b.address.wrapping_add(b.bytes()) <= a.address)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rates {
    pub first: u32,
    pub second: u32,
    pub third: u32,
}

// The shared M2MC and pixel BVB clocks use peak demand across the two
// outputs. Only M2MC is capped by the firmware maximum.
fn demand(a: u32, b: u32) -> Rates {
    let peak = a.max(b);
    let tier = match peak {
        1..=148_500_000 => 75_000_000,
        148_500_001..=297_000_000 => 150_000_000,
        297_000_001..=MAX_PIXEL_HZ => 300_000_000,
        _ => return Rates::default(),
    };
    Rates {
        first: ((u64::from(peak) * 101 / 100) as u32).max(120_000_000),
        second: tier,
        third: 0,
    }
}

pub fn clock_floor(target: u32, peer: u32, paired: bool) -> Rates {
    demand(peer, if paired { target } else { 0 })
}

pub fn clock_request(
    target: u32,
    peer: u32,
    m2mc: u32,
    disp: u32,
    firmware: bool,
    floor: Rates,
) -> Rates {
    let mut rates = demand(target, peer);
    if m2mc != 0 {
        rates.first = rates.first.min(m2mc);
    }
    rates.third = if disp >= 500_000_000 { disp } else { 0 };
    if firmware {
        rates.first = rates.first.max(floor.first);
        rates.second = rates.second.max(floor.second);
        rates.third = rates.third.max(floor.third);
    }
    rates
}

#[repr(u8)]
pub enum ClockStatus {
    Ready = 0,
    ZeroRequest = 3,
    AboveMaximum = 4,
    BelowMinimum = 5,
}

pub fn clock_status(
    index: u8,
    hz: u32,
    minimum: u32,
    first_max: u32,
    third_max: u32,
) -> ClockStatus {
    if index != 2 && hz == 0 {
        ClockStatus::ZeroRequest
    } else if (index == 0 && hz > first_max) || (index == 2 && hz > third_max) {
        ClockStatus::AboveMaximum
    } else if hz < minimum {
        ClockStatus::BelowMinimum
    } else {
        ClockStatus::Ready
    }
}
