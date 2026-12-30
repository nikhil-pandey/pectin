//! Synchronous camera ABI for native/rp1.hpp and native/uvc.hpp.
#![allow(
    unsafe_code,
    reason = "C ABI, borrowed camera buffers and synchronous MMIO callbacks"
)]

mod pump;

use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};
use core::num::NonZeroUsize;
use core::slice;

use crate::capture::{self, Advance, Armed, Bus, Layout, Receiver, Setup, Target};
use crate::i2c::{Master, State as I2cState, Status};
use crate::image::{Controller, Plane, Raw10, Stats};
use crate::sensor::{self, Configured, Control, Mode, Probe, Sensor};
use crate::uvc::{self, Descriptors, Effects, Framer, Request, State, Strings};

#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    delay: unsafe extern "C" fn(u32),
}

type ReceiverIo = Receiver<Callbacks>;

#[repr(C)]
struct Ring {
    context: *const c_void,
    completed_after_barrier: unsafe extern "C" fn(*const c_void) -> u32,
    target: unsafe extern "C" fn(*const c_void, u32) -> Target,
}

#[repr(C)]
pub struct CameraMaster {
    io: Callbacks,
    state: I2cState,
}

#[repr(C)]
pub struct Entry {
    id: u32,
    name: *const u8,
    label: *const u8,
    address: u8,
    register: u16,
    order: u8,
    mask: u16,
    shift: u16,
    expected: u16,
    vcm: u8,
    lanes: u8,
    mhz: u32,
    data_type: u8,
    ready: bool,
}

#[repr(C)]
pub struct Device {
    port: u32,
    desc: Descriptors,
    product: *const u8,
    serial: *const u8,
    controls: State,
}

const _: () = {
    assert!(size_of::<Callbacks>() == 32 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, context) == 0 && offset_of!(Callbacks, read) == 8);
    assert!(offset_of!(Callbacks, write) == 16 && offset_of!(Callbacks, delay) == 24);
    assert!(size_of::<Ring>() == 24 && align_of::<Ring>() == 8);
    assert!(offset_of!(Ring, context) == 0 && offset_of!(Ring, completed_after_barrier) == 8);
    assert!(offset_of!(Ring, target) == 16);
    assert!(size_of::<Layout>() == 8 && align_of::<Layout>() == 4);
    assert!(offset_of!(Layout, stride) == 0 && offset_of!(Layout, bytes) == 4);
    assert!(size_of::<Target>() == 16 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, physical) == 0 && offset_of!(Target, stride) == 8);
    assert!(offset_of!(Target, bytes) == 12);
    assert!(size_of::<ReceiverIo>() == 96 && align_of::<ReceiverIo>() == 8);
    assert!(offset_of!(ReceiverIo, mipi) == 0 && offset_of!(ReceiverIo, phy) == 32);
    assert!(offset_of!(ReceiverIo, csi) == 64);
    assert!(size_of::<Setup>() == 40 && align_of::<Setup>() == 8);
    assert!(offset_of!(Setup, first) == 0 && offset_of!(Setup, lanes) == 16);
    assert!(offset_of!(Setup, mhz) == 20 && offset_of!(Setup, width) == 24);
    assert!(offset_of!(Setup, height) == 28 && offset_of!(Setup, packet_type) == 32);
    assert!(size_of::<Armed>() == 16 && align_of::<Armed>() == 8);
    assert!(offset_of!(Armed, dma) == 0 && offset_of!(Armed, control) == 8);
    assert!(offset_of!(Armed, ready) == 12);
    assert!(size_of::<Advance>() == 12 && align_of::<Advance>() == 4);
    assert!(offset_of!(Advance, completed) == 0 && offset_of!(Advance, next) == 4);
    assert!(offset_of!(Advance, advanced) == 8);
    assert!(size_of::<CameraMaster>() == 48 && align_of::<CameraMaster>() == 8);
    assert!(offset_of!(CameraMaster, io) == 0 && offset_of!(CameraMaster, state) == 32);
    assert!(offset_of!(I2cState, clock) == 0 && offset_of!(I2cState, last_abort) == 4);
    assert!(offset_of!(I2cState, address) == 8 && offset_of!(I2cState, fast_mode) == 9);
    assert!(size_of::<Probe>() == 12 && align_of::<Probe>() == 4);
    assert!(offset_of!(Probe, id) == 0 && offset_of!(Probe, raw) == 4);
    assert!(offset_of!(Probe, mono) == 6 && offset_of!(Probe, vcm) == 7);
    assert!(offset_of!(Probe, index) == 8);
    assert!(size_of::<Mode>() == 32 && align_of::<Mode>() == 8);
    assert!(offset_of!(Mode, name) == 0 && offset_of!(Mode, width) == 8);
    assert!(offset_of!(Mode, height) == 10 && offset_of!(Mode, fps) == 12);
    assert!(offset_of!(Mode, left) == 14 && offset_of!(Mode, top) == 16);
    assert!(offset_of!(Mode, crop_width) == 18 && offset_of!(Mode, crop_height) == 20);
    assert!(offset_of!(Mode, bin_h) == 22 && offset_of!(Mode, bin_v) == 23);
    assert!(offset_of!(Mode, line_length) == 24 && offset_of!(Mode, vts) == 26);
    assert!(offset_of!(Mode, mipi_dt) == 28 && offset_of!(Mode, bpp) == 29);
    assert!(size_of::<Configured>() == 16 && align_of::<Configured>() == 4);
    assert!(offset_of!(Configured, index) == 0 && offset_of!(Configured, status) == 4);
    assert!(offset_of!(Configured, layout) == 8);
    assert!(size_of::<Entry>() == 48 && align_of::<Entry>() == 8);
    assert!(offset_of!(Entry, id) == 0 && offset_of!(Entry, name) == 8);
    assert!(offset_of!(Entry, label) == 16 && offset_of!(Entry, address) == 24);
    assert!(offset_of!(Entry, register) == 26 && offset_of!(Entry, order) == 28);
    assert!(offset_of!(Entry, mask) == 30 && offset_of!(Entry, shift) == 32);
    assert!(offset_of!(Entry, expected) == 34 && offset_of!(Entry, vcm) == 36);
    assert!(offset_of!(Entry, lanes) == 37 && offset_of!(Entry, mhz) == 40);
    assert!(offset_of!(Entry, data_type) == 44 && offset_of!(Entry, ready) == 45);

    assert!(size_of::<Descriptors>() == 229 && align_of::<Descriptors>() == 1);
    assert!(offset_of!(Descriptors, device) == 0 && offset_of!(Descriptors, qualifier) == 18);
    assert!(offset_of!(Descriptors, config) == 28);
    assert!(size_of::<Device>() == 328 && align_of::<Device>() == 8);
    assert!(offset_of!(Device, port) == 0 && offset_of!(Device, desc) == 4);
    assert!(offset_of!(Device, product) == 240 && offset_of!(Device, serial) == 248);
    assert!(offset_of!(Device, controls) == 256);
    assert!(offset_of!(State, configuration) == 0 && offset_of!(State, alternate) == 1);
    assert!(offset_of!(State, error) == 2 && offset_of!(State, probe) == 3);
    assert!(offset_of!(State, commit) == 29 && offset_of!(State, committed) == 55);
    assert!(offset_of!(State, ae_mode) == 56 && offset_of!(State, exposure) == 60);
    assert!(offset_of!(State, brightness) == 64 && offset_of!(State, gain) == 66);
    assert!(size_of::<Effects>() == 24 && align_of::<Effects>() == 4);
    assert!(offset_of!(Effects, commit_changed) == 0 && offset_of!(Effects, frame) == 1);
    assert!(offset_of!(Effects, exposure_changed) == 2 && offset_of!(Effects, exposure) == 4);
    assert!(offset_of!(Effects, ae_changed) == 8 && offset_of!(Effects, auto) == 9);
    assert!(offset_of!(Effects, gain_changed) == 10 && offset_of!(Effects, gain) == 12);
    assert!(offset_of!(Effects, exposure_lines) == 16 && offset_of!(Effects, gain_x256) == 20);
    assert!(size_of::<Framer>() == 24 && align_of::<Framer>() == 8);
    assert!(offset_of!(Framer, fid) == 0 && offset_of!(Framer, offset) == 4);
    assert!(offset_of!(Framer, pts) == 8 && offset_of!(Framer, sof_counter) == 12);
    assert!(offset_of!(Framer, frames) == 16);
    assert!(size_of::<Stats>() == 20 && align_of::<Stats>() == 4);
    assert!(offset_of!(Stats, red) == 0 && offset_of!(Stats, green) == 4);
    assert!(offset_of!(Stats, blue) == 8 && offset_of!(Stats, luma) == 12);
    assert!(offset_of!(Stats, samples) == 16);
    assert!(size_of::<Controller>() == 24 && align_of::<Controller>() == 4);
    assert!(offset_of!(Controller, exposure) == 0 && offset_of!(Controller, gain) == 4);
    assert!(offset_of!(Controller, red_gain) == 8 && offset_of!(Controller, blue_gain) == 12);
    assert!(offset_of!(Controller, frames) == 16 && offset_of!(Controller, auto) == 20);
};

impl Bus for Callbacks {
    fn read(&self, reg: u32) -> u32 {
        // SAFETY: Each entry point requires a native context paired with a
        // synchronous reader covering the selected controller's register map.
        unsafe { (self.read)(self.context, reg) }
    }
    fn write(&self, reg: u32, value: u32) {
        // SAFETY: The native adapter owns the register mapping for this sequence.
        unsafe { (self.write)(self.context, reg, value) }
    }
    fn delay(&self, us: u32) {
        // SAFETY: The matched non-throwing delay callback lives through this call.
        unsafe { (self.delay)(us) }
    }
}

impl CameraMaster {
    fn borrow(&mut self) -> Master<'_, Callbacks> {
        Master {
            bus: &self.io,
            state: &mut self.state,
        }
    }
}

/// # Safety
/// Lend initialized, exclusive master state paired with live non-throwing
/// DesignWare MMIO and delay callbacks for the duration of this call.
// SAFETY: The camera driver holds its lock over this synchronous operation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_i2c_init(master: &mut CameraMaster, fast: bool) -> bool {
    master.borrow().init(fast)
}

/// # Safety
/// Supply a master as for i2c_init and the five immutable native probe records.
// SAFETY: The sensor table is static. No pointers from it are retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_probe(
    master: &mut CameraMaster,
    table: &[Entry; 5],
    enter_standby: bool,
) -> Probe {
    sensor::probe(
        &mut master.borrow(),
        table.iter().map(|e| Sensor {
            id: e.id,
            address: e.address,
            register: e.register,
            little_endian: e.order == 1,
            mask: e.mask,
            shift: e.shift,
            expected: e.expected,
            vcm_address: e.vcm,
        }),
        enter_standby,
    )
}

/// # Safety
/// Supply a master as for i2c_init and a separate, aligned array of count
/// initialized immutable modes in one allocation. The extent must fit isize.
// SAFETY: The native caller lends the complete table or a single fixture mode.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_configure(
    master: &mut CameraMaster,
    id: u32,
    modes: *const Mode,
    count: usize,
    index: u32,
    bars: bool,
) -> Configured {
    // SAFETY: The caller provides a non-null immutable array for this call.
    let modes = unsafe { slice::from_raw_parts(modes, count) };
    sensor::configure(&mut master.borrow(), id, modes, index, bars)
}

/// # Safety
/// Supply an exclusive master and live callbacks as for i2c_init.
// SAFETY: The caller keeps the port locked while changing stream state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_stream_on(master: &mut CameraMaster, id: u32) -> Status {
    sensor::stream(&mut master.borrow(), id, true)
}

/// # Safety
/// Supply a master as for i2c_init and exclusive access to the independent
/// port readiness flag.
// SAFETY: The caller keeps the port locked during initialization and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_control(
    master: &mut CameraMaster,
    id: u32,
    ready: &mut bool,
    control: u32,
    value: u32,
    vts: u16,
) -> bool {
    let control = match control {
        0 => Control::Exposure,
        1 => Control::Gain,
        _ => return false,
    };
    sensor::control(&mut master.borrow(), id, ready, control, value, vts)
}

// Native comparison callers still request geometry without programming a sensor.
// SAFETY: The packed row geometry is passed by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_camera_layout(width: u32, height: u32, bpp: u8) -> Layout {
    capture::layout(width, height, bpp)
}

/// # Safety
/// Lend live synchronous non-throwing receiver callbacks and an initialized
/// result byte exclusive to this call. Keep the first aligned DMA allocation
/// mapped through completion and order the writes before enabling the sensor.
// SAFETY: The driver lock protects setup. Callbacks access only MMIO and delay.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_receiver_start(
    receiver: &ReceiverIo,
    setup: &Setup,
    code: &mut u8,
) -> Armed {
    receiver.start(setup, code)
}

/// # Safety
/// Lend live synchronous non-throwing callbacks covering the selected
/// CSI channel, MIPICFG and D-PHY while holding the native driver lock.
/// For a live sensor lend a separate exclusive master as for i2c_init.
// SAFETY: The hardware mappings and callback records outlive the sequence.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_receiver_stop(
    receiver: &ReceiverIo,
    channel: u32,
    streaming: bool,
    master: Option<&mut CameraMaster>,
    id: u32,
) {
    if streaming && let Some(master) = master {
        sensor::stop(&mut master.borrow(), id);
    }
    receiver.stop(channel, streaming);
}

/// # Safety
/// Lend synchronous non-throwing callbacks for channel 0 and both live DMA
/// slots. Retain the port and each destination under the native capture
/// protocol. The completed-index callback must issue the load barrier first.
// SAFETY: IRQ and polling share irq_lock when present. Without it only the
// poller can advance the ring, under the camera driver's IOLock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_camera_advance(bus: &Callbacks, ring: &Ring) -> Advance {
    capture::advance(
        bus,
        // SAFETY: The live port supplies a copied index after acknowledging status.
        || unsafe { (ring.completed_after_barrier)(ring.context) },
        |next| {
            assert!(next < 2);
            // SAFETY: Both slots are mapped. Only scalar metadata crosses the ABI.
            unsafe { (ring.target)(ring.context, next) }
        },
    )
}

/// # Safety
/// While the pointer is borrowed, a non-null string must remain immutable
/// and readable in one allocation through its terminating NUL or the limit.
unsafe fn ascii(ptr: &*const u8, limit: usize) -> &[u8] {
    if ptr.is_null() {
        return &[];
    }
    let mut length = 0;
    while length < limit {
        // SAFETY: No preceding byte was NUL and this offset is below the native limit.
        if unsafe { ptr.add(length).read() } == 0 {
            break;
        }
        length += 1;
    }
    // SAFETY: Every byte was just read within the immutable native string.
    unsafe { slice::from_raw_parts(*ptr, length) }
}

// Preserve the bridge's volatile byte stores. A freestanding memcpy can use
// XNU's reserved x18 register (P087).
fn install<const N: usize>(destination: &mut [u8; N], template: &[u8; N]) {
    for (slot, &byte) in destination.iter_mut().zip(template) {
        // SAFETY: Each byte is uniquely borrowed and belongs to the live slot.
        unsafe { core::ptr::write_volatile(slot, byte) };
    }
}

/// # Safety
/// Lend exclusive, initialized device state. A non-null product or serial
/// string must remain readable and NUL-terminated for the device lifetime.
// SAFETY: The bridge uses zeroed storage and static names before registration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_uvc_init(
    device: &mut Device,
    port: u32,
    product: *const u8,
    serial: *const u8,
) {
    device.port = port;
    install(&mut device.desc.device, &uvc::TEMPLATE.device);
    install(&mut device.desc.qualifier, &uvc::TEMPLATE.qualifier);
    install(&mut device.desc.config, &uvc::TEMPLATE.config);
    device.product = if product.is_null() {
        c"Raspberry Pi Camera".as_ptr().cast()
    } else {
        product
    };
    device.serial = if serial.is_null() {
        c"PI5-CAM0".as_ptr().cast()
    } else {
        serial
    };
    device.controls.init(device.port, &mut device.desc);
}

/// # Safety
/// Supply disjoint initialized objects. Lend the packed setup packet and NUL-terminated
/// product/serial strings immutably, and device state, scratch space (cap bytes if
/// non-null), length and effects exclusively for the call.
// SAFETY: The caller holds the slot lock and owns the transfer scratch and effect records.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_ep0(
    device: &mut Device,
    setup: &[u8; 8],
    data: *mut u8,
    cap: u32,
    length: &mut u32,
    effects: &mut Effects,
) -> u32 {
    let missing = data.is_null() && cap != 0;
    let bytes = if data.is_null() {
        &mut []
    } else {
        // SAFETY: The native scratch is initialized and exclusive, and cap fits isize.
        unsafe { slice::from_raw_parts_mut(data, cap as usize) }
    };
    let mut request = Request {
        setup: *setup,
        data: bytes,
        missing,
    };
    let strings = Strings {
        // SAFETY: The caller's immutable strings outlive this call. EP0 uses 128-byte descriptors.
        product: unsafe { ascii(&device.product, 63) },
        // SAFETY: The same lifetime and length bound apply to the serial string.
        serial: unsafe { ascii(&device.serial, 63) },
    };
    let reply = device
        .controls
        .handle(&mut request, &device.desc, strings, effects);
    *length = reply.unwrap_or(0);
    u32::from(reply.is_none())
}

// Keep the address by value while tying the reader to the call's pointer
// variable. The native DMA ring can be rearmed and is never borrowed as a slice.
struct RawFrame<'a> {
    base: *const u8,
    stride: usize,
    rows: usize,
    groups: usize,
    borrow: PhantomData<&'a *const u8>,
}

impl<'a> RawFrame<'a> {
    /// # Safety
    /// Keep stride * height bytes mapped in a single region for the borrow of
    /// base. Each RAW10 group must be initialized and readable throughout.
    unsafe fn new(base: &'a *const u8, stride: u32, width: u32, height: u32) -> Option<Self> {
        if base.is_null() || width < 4 || width & 3 != 0 || height < 2 || height & 1 != 0 {
            return None;
        }
        let groups = width as usize / 4;
        let stride = stride as usize;
        let rows = height as usize;
        if stride < groups * 5 || stride.checked_mul(rows)? > isize::MAX as usize {
            return None;
        }
        Some(Self {
            base: *base,
            stride,
            rows,
            groups,
            borrow: PhantomData,
        })
    }
}

impl Raw10 for RawFrame<'_> {
    fn group(&self, row: usize, group: usize) -> Option<[u8; 4]> {
        if row >= self.rows || group >= self.groups {
            return None;
        }
        let offset = row * self.stride + group * 5;
        // SAFETY: new checks the full extent and each group fits within its row.
        // wait_completed_frame observes frame-end and issues dsb_ld before
        // lending the uncached mapping. The ISR can rearm the slot during
        // conversion. Volatile byte reads do not guarantee a frame snapshot.
        Some(unsafe {
            let ptr = self.base.add(offset);
            [
                ptr.read_volatile(),
                ptr.add(1).read_volatile(),
                ptr.add(2).read_volatile(),
                ptr.add(3).read_volatile(),
            ]
        })
    }
}

/// # Safety
/// While output is borrowed, exclusively lend pitch * rows initialized bytes
/// in one allocation disjoint from the input and any other output planes.
unsafe fn plane(
    output: &mut *mut u8,
    pitch: u32,
    rows: u32,
    row_bytes: usize,
) -> Option<Plane<'_>> {
    let stride = NonZeroUsize::new(pitch as usize)?;
    let length = stride.get().checked_mul(rows as usize)?;
    if output.is_null() || stride.get() < row_bytes || length > isize::MAX as usize {
        return None;
    }
    // SAFETY: The caller supplies exclusive storage for the checked extent.
    let data = unsafe { slice::from_raw_parts_mut(*output, length) };
    Some(Plane { data, stride })
}

// Exercise the same packed RAW10 reader and geometry checks as both YUY2 paths.
#[cfg(test)]
pub(super) fn nv12(
    src: &[u8],
    stride: u32,
    width: u32,
    height: u32,
    luma: Plane<'_>,
    chroma: Plane<'_>,
) -> Option<()> {
    let bytes = (stride as usize).checked_mul(height as usize)?;
    let base = src.get(..bytes)?.as_ptr();
    // SAFETY: The checked frame is initialized and immutably borrowed through conversion.
    let raw = unsafe { RawFrame::new(&base, stride, width, height) }?;
    crate::image::nv12(&raw, width as usize, luma, chroma)
}
