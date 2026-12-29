//! Synchronous camera ABI for native/rp1.hpp and native/uvc.hpp.
#![allow(
    unsafe_code,
    reason = "C ABI, borrowed camera buffers and synchronous MMIO callbacks"
)]

use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};
use core::num::NonZeroUsize;
use core::slice;

use crate::capture::{self, Bus, Channel};
use crate::i2c::{Master, State as I2cState, Status, Timing};
use crate::image::{self, Controller, Plane, Raw10, Stats};
use crate::sensor::{self, Mode, Probe, Sensor};
use crate::uvc::{self, Descriptors, Effects, Framer, Request, State, Strings};

#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    delay: unsafe extern "C" fn(u32),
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
    assert!(size_of::<Timing>() == 16 && align_of::<Timing>() == 4);
    assert!(offset_of!(Timing, hcnt) == 0 && offset_of!(Timing, lcnt) == 4);
    assert!(offset_of!(Timing, spike) == 8 && offset_of!(Timing, hold) == 12);
    assert!(size_of::<CameraMaster>() == 72 && align_of::<CameraMaster>() == 8);
    assert!(offset_of!(CameraMaster, io) == 0 && offset_of!(CameraMaster, state) == 32);
    assert!(offset_of!(I2cState, standard) == 0 && offset_of!(I2cState, fast) == 16);
    assert!(offset_of!(I2cState, last_abort) == 32 && offset_of!(I2cState, address) == 36);
    assert!(offset_of!(I2cState, fast_mode) == 37);
    assert!(size_of::<Probe>() == 8 && align_of::<Probe>() == 4);
    assert!(offset_of!(Probe, id) == 0 && offset_of!(Probe, raw) == 4);
    assert!(offset_of!(Probe, mono) == 6 && offset_of!(Probe, vcm) == 7);
    assert!(size_of::<Mode>() == 20 && align_of::<Mode>() == 2);
    assert!(offset_of!(Mode, width) == 0 && offset_of!(Mode, height) == 2);
    assert!(offset_of!(Mode, left) == 4 && offset_of!(Mode, top) == 6);
    assert!(offset_of!(Mode, crop_width) == 8 && offset_of!(Mode, crop_height) == 10);
    assert!(offset_of!(Mode, line_length) == 12 && offset_of!(Mode, vts) == 14);
    assert!(offset_of!(Mode, bin_h) == 16 && offset_of!(Mode, bin_v) == 17);
    assert!(offset_of!(Mode, bpp) == 18);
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
    assert!(size_of::<Effects>() == 16 && align_of::<Effects>() == 4);
    assert!(offset_of!(Effects, commit_changed) == 0 && offset_of!(Effects, frame) == 1);
    assert!(offset_of!(Effects, exposure_changed) == 2 && offset_of!(Effects, exposure) == 4);
    assert!(offset_of!(Effects, ae_changed) == 8 && offset_of!(Effects, auto) == 9);
    assert!(offset_of!(Effects, gain_changed) == 10 && offset_of!(Effects, gain) == 12);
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
/// As for i2c_init. Supply disjoint initialized buffers of the given lengths,
/// with exclusive access to the receive buffer and no overlap with the master.
// SAFETY: rp1.hpp supplies separate address, payload and result buffers.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_i2c_transfer(
    master: &mut CameraMaster,
    address: u8,
    tx: *const u8,
    writes: usize,
    rx: *mut u8,
    reads: usize,
) -> Status {
    if writes > isize::MAX as usize
        || reads > isize::MAX as usize
        || (writes != 0 && tx.is_null())
        || (reads != 0 && rx.is_null())
    {
        return Status::InvalidArg;
    }
    let tx = if writes == 0 {
        &[]
    } else {
        // SAFETY: Nonempty input has a checked length and stays immutable until return.
        unsafe { slice::from_raw_parts(tx, writes) }
    };
    let rx = if reads == 0 {
        &mut []
    } else {
        // SAFETY: Nonempty output has a checked length and is exclusively borrowed.
        unsafe { slice::from_raw_parts_mut(rx, reads) }
    };
    master.borrow().transfer(address, tx, rx)
}

/// # Safety
/// Supply a master as for i2c_init and the five immutable native probe records.
// SAFETY: The sensor table is static. No pointers from it are retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_probe(
    master: &mut CameraMaster,
    table: &[Entry; 5],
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
    )
}

/// # Safety
/// Supply a live context and non-throwing synchronous sensor writer returning a valid I2cStatus.
// SAFETY: The host adapter borrows the mock writer only until this sequence returns.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_standby(
    context: *mut c_void,
    write: unsafe extern "C" fn(*mut c_void, u16, u8) -> Status,
) -> Status {
    sensor::standby(|reg, value| {
        // SAFETY: The writer is paired with the live sensor by the caller.
        unsafe { write(context, reg, value) }
    })
}

/// # Safety
/// Supply a master as for i2c_init and a separate initialized immutable mode.
// SAFETY: rp1.hpp lends the mode from the native caller's stack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_configure(
    master: &mut CameraMaster,
    mode: &Mode,
    bars: bool,
) -> Status {
    sensor::configure(&mut master.borrow(), mode, bars)
}

/// # Safety
/// Supply an exclusive master and live callbacks as for i2c_init.
// SAFETY: The caller keeps the port locked while changing stream state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_stream(
    master: &mut CameraMaster,
    id: u32,
    on: bool,
) -> Status {
    sensor::stream(&mut master.borrow(), id, on)
}

/// # Safety
/// Supply an exclusive master and live callbacks as for i2c_init.
// SAFETY: The caller keeps the port locked during the exposure writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_exposure(
    master: &mut CameraMaster,
    id: u32,
    lines: u32,
    vts: u16,
) -> Status {
    sensor::exposure(&mut master.borrow(), id, lines, vts)
}

/// # Safety
/// Supply an exclusive master and live callbacks as for i2c_init.
// SAFETY: The caller keeps the port locked during gain writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_gain(
    master: &mut CameraMaster,
    id: u32,
    gain: u32,
) -> Status {
    sensor::gain(&mut master.borrow(), id, gain)
}

// SAFETY: rp1.hpp passes only scalar exposure values.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_camera_clamp_exposure(lines: u32, vts: u16) -> u16 {
    sensor::clamp_exposure(lines, vts)
}

// SAFETY: Scalar gain and result follow rp1.hpp.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_camera_gain_register(gain: u32) -> u8 {
    sensor::gain_register(gain, 256, 232) as u8
}

// SAFETY: Scalar register and result follow rp1.hpp.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_camera_register_gain(reg: u8) -> u32 {
    sensor::register_gain(reg)
}

// SAFETY: The packed row geometry is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_camera_stride(width: u32, bpp: u8) -> u32 {
    capture::stride(width, bpp)
}

/// # Safety
/// Lend an initialized, exclusive result byte for this call.
// SAFETY: The caller owns the result byte.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_dphy_range(mbps: u32, code: &mut u8) -> bool {
    let Some(value) = capture::range(mbps) else {
        return false;
    };
    *code = value;
    true
}

/// # Safety
/// Lend non-throwing callbacks for a live D-PHY register mapping and delay,
/// with a separate initialized exclusive result byte.
// SAFETY: rp1.hpp owns the callback record throughout the synchronous sequence.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_dphy_start(
    io: &Callbacks,
    lanes: u32,
    mhz: u32,
    code: &mut u8,
) -> bool {
    let Some(value) = capture::start(io, lanes, mhz) else {
        return false;
    };
    *code = value;
    true
}

/// # Safety
/// Supply live callbacks for the D-PHY mapping as for dphy_start.
// SAFETY: The native port remains locked until the stop completes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_dphy_stop(io: &Callbacks) {
    capture::stop(io)
}

/// # Safety
/// Lend synchronous non-throwing callbacks covering the selected CSI channel.
/// The native driver owns the aligned, mapped DMA destination through completion.
// SAFETY: The ISR or poller supplies the next ping-pong buffer and issues the barrier.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_csi_buffer(
    bus: &Callbacks,
    channel: u32,
    address: u64,
    stride: u32,
    size: u32,
) {
    Channel { bus, channel }.buffer(address, stride, size)
}

/// # Safety
/// Lend live callbacks covering the selected CSI channel as for csi_buffer.
// SAFETY: The stop sequence completes synchronously under native ownership.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_csi_stop(bus: &Callbacks, channel: u32) {
    Channel { bus, channel }.stop()
}

/// # Safety
/// Supply a live CSI mapping and a DMA destination as for csi_buffer.
// SAFETY: The driver allocates the ring and orders the writes before starting the sensor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_csi_arm(
    bus: &Callbacks,
    channel: u32,
    packet_type: u8,
    width: u32,
    height: u32,
    address: u64,
    stride: u32,
    size: u32,
) -> u32 {
    Channel { bus, channel }.arm(packet_type, width, height, address, stride, size)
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

/// # Safety
/// Lend a NUL-terminated immutable string and a separate initialized,
/// exclusively writable buffer of cap bytes. Either may be null.
// SAFETY: uvc.hpp passes storage live throughout this conversion.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_string(input: *const u8, output: *mut u8, cap: u32) -> u32 {
    if input.is_null() || output.is_null() || cap < 2 {
        return 0;
    }
    // SAFETY: The string is live and terminated. The descriptor fits at most 120 characters.
    let input = unsafe { ascii(&input, 120) };
    // SAFETY: A u32 count fits isize on this 64-bit target and the output is exclusive.
    let output = unsafe { slice::from_raw_parts_mut(output, cap as usize) };
    uvc::string_descriptor(input, output) as u32
}

/// # Safety
/// Lend initialized, exclusive device state with its static descriptor template installed.
// SAFETY: The native caller initializes the slot before registering the device.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_uvc_init(device: &mut Device) {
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

/// # Safety
/// Lend disjoint initialized storage, with exclusive access to framer, done
/// and cap output bytes. The size input bytes must be immutable through return.
// SAFETY: The frame pump holds the slot lock and owns both allocated buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_bulk(
    framer: &mut Framer,
    frame: *const u8,
    size: u32,
    output: *mut u8,
    cap: u32,
    clock: u32,
    sof: u16,
    done: &mut bool,
) -> u32 {
    *done = false;
    if frame.is_null() || output.is_null() || size == 0 || cap <= 12 {
        return 0;
    }
    // SAFETY: The caller supplies a live, fully initialized YUY2 frame.
    let frame = unsafe { slice::from_raw_parts(frame, size as usize) };
    // SAFETY: Scratch storage is separate and exclusively lent through return.
    let output = unsafe { slice::from_raw_parts_mut(output, cap as usize) };
    let (written, eof) = framer.bulk(frame, output, clock, sof);
    *done = eof;
    written
}

/// # Safety
/// Lend exclusive initialized controller state until return.
// SAFETY: Called during initialization or under the slot lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_ae_reset(ctrl: &mut Controller, vts: u16) {
    ctrl.reset(vts)
}

/// # Safety
/// Supply initialized disjoint objects. Lend the statistics immutably
/// and the controller and two changed flags exclusively for this call.
// SAFETY: The frame pump owns the statistics and serializes controller updates.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_ae_update(
    ctrl: &mut Controller,
    stats: &Stats,
    vts: u16,
    exposure: &mut bool,
    gain: &mut bool,
) -> bool {
    (*exposure, *gain) = ctrl.update(stats, vts);
    *exposure || *gain
}

// SAFETY: Exposure and frame length are scalar UVC and IMX219 units.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_camera_exposure_lines(exposure: u32, vts: u16) -> u32 {
    uvc::exposure_lines(exposure, vts)
}

// SAFETY: uvc.hpp supplies the scalar gain in hundredths.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_camera_gain_x256(gain: u16) -> u32 {
    u32::from(gain) * 256 / 100
}

// SAFETY: rp1.hpp receives the three converted bytes in a scalar.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_camera_bt601(red: u8, green: u8, blue: u8) -> u32 {
    let [y, u, v] = image::bt601(red, green, blue);
    u32::from_le_bytes([y, u, v, 0])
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

/// # Safety
/// Keep the completed RAW10 frame mapped for stride * height bytes through
/// return, with all pixel groups readable after the frame-end barrier. Supply
/// a separate exclusive initialized output of pitch * (height / 2) bytes.
// SAFETY: The pump owns the zeroed YUY2 allocation until the conversion returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_half_yuy2(
    src: *const u8,
    stride: u32,
    width: u32,
    height: u32,
    mut dst: *mut u8,
    pitch: u32,
) -> bool {
    // SAFETY: The caller keeps the completed DMA mapping live through this call.
    let Some(raw) = (unsafe { RawFrame::new(&src, stride, width, height) }) else {
        return false;
    };
    // SAFETY: Half width at two bytes per pixel requires width output bytes per row.
    let Some(output) = (unsafe { plane(&mut dst, pitch, height / 2, width as usize) }) else {
        return false;
    };
    image::half_yuy2(&raw, width as usize, output).is_some()
}

/// # Safety
/// Supply the live RAW10 frame as for half_yuy2, plus disjoint initialized
/// exclusive Y and UV planes of y_pitch * height and uv_pitch * (height / 2) bytes.
// SAFETY: The host workload allocates three separate image buffers.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_nv12(
    src: *const u8,
    stride: u32,
    width: u32,
    height: u32,
    mut y: *mut u8,
    y_pitch: u32,
    mut uv: *mut u8,
    uv_pitch: u32,
) -> bool {
    // SAFETY: The input remains mapped through conversion.
    let Some(raw) = (unsafe { RawFrame::new(&src, stride, width, height) }) else {
        return false;
    };
    // SAFETY: The caller exclusively lends the full-height Y plane.
    let Some(luma) = (unsafe { plane(&mut y, y_pitch, height, width as usize) }) else {
        return false;
    };
    // SAFETY: The caller separately lends the half-height UV plane.
    let Some(chroma) = (unsafe { plane(&mut uv, uv_pitch, height / 2, width as usize) }) else {
        return false;
    };
    image::nv12(&raw, width as usize, luma, chroma).is_some()
}

/// # Safety
/// Supply the live RAW10 frame as for half_yuy2, a disjoint exclusive
/// initialized output of pitch * height bytes and separate exclusive statistics.
// SAFETY: The pump owns the YUY2 buffer and local statistics throughout conversion.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_yuy2(
    src: *const u8,
    stride: u32,
    width: u32,
    height: u32,
    mut dst: *mut u8,
    pitch: u32,
    red: u32,
    blue: u32,
    brightness: i32,
    stats: &mut Stats,
) -> bool {
    *stats = Stats::default();
    // SAFETY: The caller keeps the completed DMA mapping live through this call.
    let Some(raw) = (unsafe { RawFrame::new(&src, stride, width, height) }) else {
        return false;
    };
    // SAFETY: The full-resolution allocation has two bytes per pixel.
    let Some(output) = (unsafe { plane(&mut dst, pitch, height, width as usize * 2) }) else {
        return false;
    };
    let adjust = image::Adjustments {
        red,
        blue,
        brightness,
    };
    image::yuy2(&raw, width as usize, output, adjust, stats).is_some()
}

/// # Safety
/// Lend width * height * 2 initialized YUY2 bytes exclusively until return.
// SAFETY: The locked pump retains its full YUY2 allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_camera_colorbars(
    mut dst: *mut u8,
    width: u32,
    height: u32,
    frame: u32,
) {
    let Some(pitch) = width.checked_mul(2) else {
        return;
    };
    // SAFETY: The caller exclusively lends this many complete output rows.
    if let Some(output) = unsafe { plane(&mut dst, pitch, height, pitch as usize) } {
        image::colorbars(output.data, width, frame);
    }
}
