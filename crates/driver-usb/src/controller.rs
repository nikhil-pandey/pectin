//! RP1 controller publication from drivers/usb/apple_usb.cpp at a5fffc73.
//! Adapted from Cam396/ProjectMalum (MIT), copyright (c) 2026 cam396.
//! See docs/apple-usb.md and third_party/licenses/cam396.txt.
#![allow(
    unsafe_code,
    reason = "XNU PCI entry points, RP1 registers and interrupt publication"
)]

use crate::{
    bridge::Bridge,
    handoff::{self, Register, Registers},
};
use core::ffi::{c_char, c_void};
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use pectin_kernel_iokit::{Mapping, log_words};
use pectin_platform_firmware::usb::Tuning;
use pectin_platform_rp1 as rp1;

type Object = *mut c_void;

// SAFETY: Signatures and borrowed object lifetimes match the 26B131
// declarations in kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_IODelay(us: u32);
    fn kpi_IOSleep(ms: u32);
    fn kpi_ml_io_map(address: u64, length: u64) -> usize;
    fn kpi_AppleVirtualPlatformPCIEInterruptResolver_setDeviceInterrupts(
        resolver: Object,
        nub: Object,
        vectors: *mut u32,
        count: u32,
    ) -> u32;
    fn kpi_OSData_withBytes(data: *const c_void, length: u32) -> Object;
    fn kpi_OSArray_withCapacity(capacity: u32) -> Object;
    fn kpi_OSArray_setObject(array: Object, data: Object) -> bool;
    fn kpi_IORegistryEntry_setPropObj(provider: Object, key: *const c_char, value: Object) -> bool;
    fn kpi_OSObject_release(object: Object);
}

static BRIDGE: Bridge = Bridge::new();
const LINES: [u32; 2] = [31, 36];
const GIC_BASE: u32 = 160;
const _: () = assert!(GIC_BASE + LINES[0] == 191 && GIC_BASE + LINES[1] == 196);
const IDLE: u32 = 0;
const STARTING: u32 = 1;
const READY: u32 = 2;
const FAILED: u32 = 3;

#[repr(C, align(4096))]
struct Frame([u32; 1024]);

// SAFETY: The linker reserves this page at the beginning of the driver's
// read-only data. Both GIC and PCI entries refer to this one frame.
#[unsafe(no_mangle)]
#[unsafe(link_section = ".rodata.apple_usb_msi_frame")]
#[used]
static pectin_apple_usb_msi_frame: Frame = {
    let mut words = [0; 1024];
    words[2] = 0x8000_0000 | (1000 << 16) | 8;
    Frame(words)
};

struct Host {
    mapping: Mapping,
    operational: u32,
    interrupters: u32,
    online: bool,
}

impl Host {
    const EMPTY: Self = Self {
        mapping: Mapping::EMPTY,
        operational: 0,
        interrupters: 0,
        online: false,
    };

    fn start(&mut self, index: usize, base: u64, line: u32, tuning: Tuning) {
        let address = base.wrapping_add(0x20_0000 + (index as u64) * 0x10_0000);
        if !self.mapping.map(address, 0x1_0000, |page, length| {
            // SAFETY: The firmware-enumerated BAR covers this 64 KiB xHCI window.
            unsafe { kpi_ml_io_map(page, length) }
        }) {
            return;
        }
        let caps = handoff::probe(self, tuning);
        if !handoff::valid(caps.operational, caps.version)
            || !handoff::dwc3(caps.synopsys)
            || caps.runtime > 0xffdc
        {
            return;
        }
        // SAFETY: HCCPARAMS1 is the aligned capability word at 0x10.
        let parameters = unsafe { self.mapping.read32(0x10) };
        if parameters & 1 == 0 || !(1..=4).contains(&caps.interrupters) || caps.operational & 3 != 0
        {
            return;
        }
        self.operational = caps.operational;
        self.interrupters = caps.interrupters;
        self.online = handoff::prepare_handoff(self, |us| {
            // SAFETY: The handoff requests bounded synchronous delays.
            unsafe { kpi_IODelay(us) }
        }) && rp1::route(line, line, true, caps.interrupters);
        // SAFETY: Each format argument is a zero-extended unsigned integer.
        unsafe {
            log_words(
                c"[pectin:apple-usb] xHCI%u DWC3 %#x MSI-X %u level(%u) ready %u\n",
                &[
                    index as u64,
                    caps.synopsys.into(),
                    line.into(),
                    caps.interrupters.into(),
                    self.online.into(),
                ],
            )
        }
    }
}

impl Registers for Host {
    fn read(&self, register: Register) -> u32 {
        // SAFETY: Only mapped hosts issue these bounded, aligned reads.
        // Command and status access follows operational offset validation.
        unsafe {
            self.mapping
                .read32(register.offset(self.operational) as usize)
        }
    }
    fn write(&self, register: Register, value: u32) {
        // SAFETY: Only the startup owner writes the mapped DWC3 and xHCI
        // control registers, all of which are aligned 32-bit words.
        unsafe {
            self.mapping
                .write32(register.offset(self.operational) as usize, value)
        }
    }
}
static STATE: AtomicU32 = AtomicU32::new(IDLE);
static OWNERS: [AtomicPtr<c_void>; 2] = [const { AtomicPtr::new(ptr::null_mut()) }; 2];
static mut HOSTS: [Host; 2] = [Host::EMPTY, Host::EMPTY];

fn bring_up(hosts: &mut [Host; 2]) -> bool {
    let mut tuning = [Tuning::default(), Tuning::default()];
    let mask = pectin_driver_storage::startup::usb_interrupts(&mut tuning);
    if mask == 0 {
        return false;
    }
    let base = rp1::acquire_base();
    // SAFETY: Discovery returned the firmware-enumerated BAR1 and
    // programmed the inbound DMA window before releasing the lock.
    if base == 0 || !unsafe { rp1::prepare(base) } {
        return false;
    }
    for (index, ((host, tuning), line)) in hosts.iter_mut().zip(tuning).zip(LINES).enumerate() {
        if mask & (1 << index) != 0 {
            host.start(index, base, line, tuning)
        }
    }
    hosts[0].online || hosts[1].online
}

fn ready() -> bool {
    if STATE
        .compare_exchange(IDLE, STARTING, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let hosts = &raw mut HOSTS;
        // SAFETY: The sole winner has exclusive access before publication.
        // No owner pointer is installed until after the release below.
        let online = unsafe { bring_up(&mut *hosts) };
        STATE.store(if online { READY } else { FAILED }, Ordering::Release);
        online
    } else {
        while STATE.load(Ordering::Acquire) == STARTING {
            // SAFETY: PCI startup occurs in a sleepable context.
            unsafe { kpi_IOSleep(1) }
        }
        STATE.load(Ordering::Acquire) == READY
    }
}

unsafe fn publish(provider: Object, mut vector: u32) -> bool {
    // SAFETY: The release-specific resolver uses only the live provider and
    // synchronous vector input. Keep the GIC reference and give this nub an
    // edge specifier. The array and registry retain their inserted objects.
    unsafe {
        if kpi_AppleVirtualPlatformPCIEInterruptResolver_setDeviceInterrupts(
            ptr::null_mut(),
            provider,
            &mut vector,
            1,
        ) != 0
        {
            return false;
        }
        let spec = [vector, 0];
        let data = kpi_OSData_withBytes(spec.as_ptr().cast(), size_of_val(&spec) as u32);
        if data.is_null() {
            return false;
        }
        let array = kpi_OSArray_withCapacity(1);
        let ok = !array.is_null()
            && kpi_OSArray_setObject(array, data)
            && kpi_IORegistryEntry_setPropObj(provider, c"IOInterruptSpecifiers".as_ptr(), array);
        if !array.is_null() {
            kpi_OSObject_release(array)
        }
        kpi_OSObject_release(data);
        ok
    }
}

// SAFETY: The AppleUSBXHCIPCI entry supplies its live object and provider.
// The release check verifies the PCI space field at byte 168.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_apple_usb_prestart(owner: Object, provider: Object) -> bool {
    if owner.is_null() || provider.is_null() {
        return false;
    }
    // SAFETY: The provider remains alive for the duration of start.
    let space = unsafe { provider.byte_add(168).cast::<u32>().read_volatile() };
    let index = BRIDGE.controller_for_space(space) as usize;
    let Some(&line) = LINES.get(index) else {
        return false;
    };
    if !ready() {
        return false;
    }
    // SAFETY: ready acquired the initialization result. LINES and HOSTS
    // have one entry per controller. No writes to HOSTS follow publication.
    let host = unsafe { &*(&raw const HOSTS).cast::<Host>().add(index) };
    // SAFETY: The checked provider still belongs to this start operation.
    if !host.online || !unsafe { publish(provider, GIC_BASE + line) } {
        return false;
    }
    OWNERS[index].store(owner, Ordering::Release);
    true
}

// SAFETY: AppleUSBXHCI has drained all rings and cleared EHB. Compare the
// opaque object identity without dereferencing it.
#[unsafe(no_mangle)]
extern "C" fn pectin_apple_usb_ack_irq(owner: Object) {
    if owner.is_null() {
        return;
    }
    for (index, (published, line)) in OWNERS.iter().zip(LINES).enumerate() {
        if published.load(Ordering::Acquire) != owner {
            continue;
        }
        // SAFETY: Acquiring a non-null owner also acquires the permanent
        // register mapping and its validated count of routed sources.
        let host = unsafe { &*(&raw const HOSTS).cast::<Host>().add(index) };
        if !host.online {
            return;
        }
        // Flush posted PCIe writes before rearming the level latches.
        host.read(Register::Status);
        for k in 0..host.interrupters {
            // SAFETY: bring_up successfully routed this complete range.
            unsafe { rp1::acknowledge(line + k) }
        }
        return;
    }
}

// SAFETY: All six PCI configuration entries take scalars and ignore the
// opaque receiver. Narrow reads are zero extended.
#[unsafe(no_mangle)]
extern "C" fn pectin_apple_usb_cfg_read32(_: Object, space: u32, offset: u32) -> u32 {
    BRIDGE.read(space, offset & 0xfc, 4)
}
#[unsafe(no_mangle)]
extern "C" fn pectin_apple_usb_cfg_read16(_: Object, space: u32, offset: u32) -> u32 {
    BRIDGE.read(space, offset & 0xfe, 2)
}
#[unsafe(no_mangle)]
extern "C" fn pectin_apple_usb_cfg_read8(_: Object, space: u32, offset: u32) -> u32 {
    BRIDGE.read(space, offset & 0xff, 1)
}
#[unsafe(no_mangle)]
extern "C" fn pectin_apple_usb_cfg_write32(_: Object, space: u32, offset: u32, value: u32) {
    BRIDGE.write(space, offset & 0xfc, 4, value)
}
#[unsafe(no_mangle)]
extern "C" fn pectin_apple_usb_cfg_write16(_: Object, space: u32, offset: u32, value: u32) {
    BRIDGE.write(space, offset & 0xfe, 2, value & 0xffff)
}
#[unsafe(no_mangle)]
extern "C" fn pectin_apple_usb_cfg_write8(_: Object, space: u32, offset: u32, value: u32) {
    BRIDGE.write(space, offset & 0xff, 1, value & 0xff)
}

// SAFETY: The resolver supplies null or an exclusive writable IRQ word.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_apple_usb_resolve_irq(
    _: Object,
    _: Object,
    device: u32,
    pin: u32,
    irq: Option<&mut u32>,
) -> u32 {
    let Some(irq) = irq else { return 0xe00002c2 };
    if pin == 0
        && let Some(&line) = LINES.get(BRIDGE.controller(device) as usize)
    {
        *irq = GIC_BASE + line;
        return 0;
    }
    0xe00002c7
}
