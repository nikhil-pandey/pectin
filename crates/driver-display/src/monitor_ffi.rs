//! The display driver owns monitor state and the IOMobileFramebuffer timing table.
#![allow(
    unsafe_code,
    reason = "C linkage, fixed native arrays and the kernel panic trap"
)]

use crate::hotplug::watch::{Connector, Observation, Schedule};
use crate::hotplug::{self, Event, Identity, Monitor, State, notify};
use crate::modes::edid::{self, EdidMode, Preference, Timings};
use crate::modes::reconnect::{Plan, Publication, Record, Scanout, Search, Stage};
use crate::modes::selection::{Admission, Boot, Hdr, Request, Selection, Status};
use crate::modes::{self, Entry, Limits, Mode, Plane, Settings, Table, Timing};
use crate::scanout::Overscan;
use crate::scanout::direct::Framebuffer;
use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

type Handle = *mut c_void;
type NotifyClient = notify::Client<Handle>;
type NotifyTable = notify::Table<Handle>;
type MakeRef = unsafe extern "C" fn(*mut u64, Handle, u64, u64, Handle);

const _: () = {
    assert!(size_of::<NotifyClient>() == 256 && align_of::<NotifyClient>() == 8);
    assert!(offset_of!(NotifyClient, user) == 0 && offset_of!(NotifyClient, ports) == 8);
    assert!(offset_of!(NotifyClient, callback) == 104 && offset_of!(NotifyClient, refcon) == 112);
    assert!(
        offset_of!(NotifyClient, hotplug_ref) == 120 && offset_of!(NotifyClient, vsync_ref) == 184
    );
    assert!(
        offset_of!(NotifyClient, hotplug_armed) == 248
            && offset_of!(NotifyClient, vsync_armed) == 249
    );
    assert!(size_of::<NotifyTable>() == 4096 && align_of::<NotifyTable>() == 8);
    assert!(size_of::<Identity>() == 12 && align_of::<Identity>() == 1);
    assert!(offset_of!(Identity, valid) == 10 && offset_of!(Identity, port) == 11);
    assert!(size_of::<Schedule>() == 8 && align_of::<Schedule>() == 4);
    assert!(
        offset_of!(Schedule, ports) == 4
            && offset_of!(Schedule, count) == 6
            && offset_of!(Schedule, stand_in) == 7
    );
    assert!(size_of::<Connector>() == 24 && align_of::<Connector>() == 4);
    assert!(offset_of!(Connector, port) == 8 && offset_of!(Connector, elapsed_ms) == 12);
    assert!(offset_of!(Connector, edid_len) == 16 && offset_of!(Connector, secondary) == 20);
    assert!(offset_of!(Connector, from_ddc) == 21 && offset_of!(Connector, has_edid) == 22);
    assert!(size_of::<Observation>() == 16 && align_of::<Observation>() == 1);
    assert!(offset_of!(Observation, event) == 12 && offset_of!(Observation, id_port) == 13);
    assert!(offset_of!(Observation, stand_in) == 14 && offset_of!(Observation, confirm_base) == 15);
    assert!(Stage::Primary as u8 == 0 && Stage::Dual as u8 == 1 && Stage::Fallback as u8 == 2);
    assert!(Stage::DualTimings as u8 == 3 && Stage::Done as u8 == 4);
    assert!(size_of::<Search>() == 12 && align_of::<Search>() == 4);
    assert!(
        offset_of!(Search, changed) == 1
            && offset_of!(Search, next) == 2
            && offset_of!(Search, boot) == 4
    );
    assert!(size_of::<Boot>() == 20 && align_of::<Boot>() == 4);
    assert!(offset_of!(Boot, requested) == 8 && offset_of!(Boot, specified) == 16);
    assert!(
        offset_of!(Boot, dual) == 17
            && offset_of!(Boot, secondary) == 18
            && offset_of!(Boot, captured) == 19
    );
    assert!(size_of::<Scanout>() == 32 && align_of::<Scanout>() == 4);
    assert!(offset_of!(Scanout, current) == 8 && offset_of!(Scanout, previous_port) == 16);
    assert!(offset_of!(Scanout, port) == 20 && offset_of!(Scanout, active_clock) == 24);
    assert!(offset_of!(Scanout, first_edid) == 28 && offset_of!(Scanout, firmware) == 29);
    assert!(offset_of!(Scanout, dram) == 30 && offset_of!(Scanout, kms_active) == 31);
    assert!(size_of::<Plan>() == 4 && align_of::<Plan>() == 1);
    assert!(
        offset_of!(Plan, replace) == 1
            && offset_of!(Plan, reject) == 2
            && offset_of!(Plan, check_hvs) == 3
    );
    assert!(
        size_of::<Record>() == 16
            && align_of::<Record>() == 8
            && offset_of!(Record, extension) == 8
    );
    assert!(size_of::<Publication>() == 20 && align_of::<Publication>() == 4);
    assert!(offset_of!(Publication, reset) == 1 && offset_of!(Publication, secondary) == 2);
    assert!(offset_of!(Publication, before) == 4 && offset_of!(Publication, after) == 12);
    assert!(size_of::<Monitor>() == 40 && align_of::<Monitor>() == 4);
    assert!(offset_of!(Monitor, ddc_seen) == 1 && offset_of!(Monitor, id) == 2);
    assert!(offset_of!(Monitor, pending) == 14 && offset_of!(Monitor, ok_streak) == 28);
    assert!(offset_of!(Monitor, fail_streak) == 32 && offset_of!(Monitor, since_retry_ms) == 36);
    assert!(size_of::<Mode>() == 8 && offset_of!(Mode, height) == 4);
    assert!(size_of::<Settings>() == 24 && offset_of!(Settings, virtual_size) == 16);
    assert!(
        size_of::<Plane>() == 24 && offset_of!(Plane, mode) == 8 && offset_of!(Plane, pitch) == 16
    );
    assert!(size_of::<Overscan>() == 3 && align_of::<Overscan>() == 1);
    assert!(size_of::<[u32; 20]>() == 80 && align_of::<[u32; 20]>() == 4);
    assert!(size_of::<Hdr>() == 2 && align_of::<Hdr>() == 1 && offset_of!(Hdr, peak) == 1);
    assert!(size_of::<Admission>() == 12 && align_of::<Admission>() == 4);
    assert!(offset_of!(Admission, frame_bytes) == 4 && offset_of!(Admission, is_hdmi) == 8);
    assert!(offset_of!(Admission, scdc) == 9);
    assert!(size_of::<Request>() == 28 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, refresh) == 8 && offset_of!(Request, arg0) == 12);
    assert!(offset_of!(Request, arg1) == 16 && offset_of!(Request, count) == 20);
    assert!(offset_of!(Request, fixed) == 24);
    assert!(size_of::<Selection>() == 8 && align_of::<Selection>() == 4);
    assert!(offset_of!(Selection, slot) == 4 && offset_of!(Selection, peak) == 5);
    assert!(offset_of!(Selection, status) == 6);
    assert!(
        Status::Missing as u8 == 0 && Status::Unsupported as u8 == 1 && Status::Fixed as u8 == 2
    );
    assert!(
        Status::Publish as u8 == 3 && Status::CheckHdr as u8 == 4 && Status::Program as u8 == 5
    );
    assert!(size_of::<Entry>() == 36 && align_of::<Entry>() == 4);
    assert!(offset_of!(Entry, mode) == 4 && offset_of!(Entry, refresh) == 12);
    assert!(offset_of!(Entry, detail) == 16 && offset_of!(modes::Detail, pclk_hz) == 12);
    assert!(offset_of!(Entry, flags) == 32 && offset_of!(Entry, preferred) == 34);
    assert!(
        size_of::<Limits>() == 8
            && offset_of!(Limits, max_tmds) == 4
            && offset_of!(Limits, scdc) == 7
    );
    assert!(size_of::<Timing>() == 28 && align_of::<Timing>() == 4);
    assert!(offset_of!(Timing, refresh) == 4 && offset_of!(Timing, detail) == 8);
    assert!(offset_of!(Timing, flags) == 24 && offset_of!(Timing, hdr_peak) == 27);
    assert!(offset_of!(Timing, vic) == 25 && offset_of!(Timing, preferred) == 26);
    assert!(size_of::<Preference>() == 28 && align_of::<Preference>() == 4);
    assert!(offset_of!(Preference, refresh) == 8 && offset_of!(Preference, width_mm) == 12);
    assert!(offset_of!(Preference, width_cm) == 20 && offset_of!(Preference, height_cm) == 24);
    assert!(size_of::<EdidMode>() == 1028 && align_of::<EdidMode>() == 4);
    assert!(offset_of!(EdidMode, manufacturer) == 1 && offset_of!(EdidMode, monitor_name) == 5);
    assert!(offset_of!(EdidMode, serial_text) == 19 && offset_of!(EdidMode, blocks) == 33);
    assert!(offset_of!(EdidMode, features) == 34 && offset_of!(EdidMode, native_w) == 36);
    assert!(offset_of!(EdidMode, product_id) == 40 && offset_of!(EdidMode, serial_number) == 44);
    assert!(
        offset_of!(EdidMode, week_of_manufacture) == 48
            && offset_of!(EdidMode, year_of_manufacture) == 50
    );
    assert!(offset_of!(EdidMode, width) == 52 && offset_of!(EdidMode, refresh_mhz) == 60);
    assert!(offset_of!(EdidMode, width_cm) == 64 && offset_of!(EdidMode, interlaced) == 72);
    assert!(offset_of!(EdidMode, min_vrefresh) == 73 && offset_of!(EdidMode, max_hfreq_khz) == 76);
    assert!(offset_of!(EdidMode, max_pclk_mhz) == 78 && offset_of!(EdidMode, max_tmds_mhz) == 80);
    assert!(offset_of!(EdidMode, is_hdmi) == 82 && offset_of!(EdidMode, scdc_supported) == 83);
    assert!(offset_of!(EdidMode, scan) == 84 && offset_of!(EdidMode, hdr) == 87);
    assert!(offset_of!(EdidMode, red_x) == 96 && offset_of!(EdidMode, white_y) == 124);
    assert!(offset_of!(EdidMode, timings) == 128);
    assert!(offset_of!(Timings, count) == 0 && offset_of!(Timings, entries) == 4);
};

// SAFETY: Only the firmware's output ID crosses the interface.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_port(id: u32) -> i32 {
    hotplug::port_for_display_id(id)
}

// SAFETY: The caller copies the scanout and boot flags.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_connected_at_boot(scanout: bool, mode: u32) -> bool {
    hotplug::connected_at_boot(scanout, mode)
}

// SAFETY: The native caller lends at least the first 18 EDID bytes or null.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_identity(head: Option<&[u8; 18]>, port: u32) -> Identity {
    Identity::read(head, port)
}

// SAFETY: The monitor thread lends exclusive state for this synchronous operation.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_boot(
    monitor: &mut Monitor,
    scanout: bool,
    read: bool,
    id: Identity,
    require_probe: bool,
) {
    monitor.boot(scanout, read, id, require_probe)
}

// SAFETY: The thread supplies one of the three State values and a copied identity.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_report(monitor: &mut Monitor, state: State, id: Identity) {
    monitor.report(state, id)
}

// SAFETY: Only the owning thread accesses this monitor while clearing the ID.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_first_edid_failed(monitor: &mut Monitor) {
    monitor.first_edid_failed()
}

// SAFETY: The thread lends its monitor exclusively and copies the probe result.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_probe(
    monitor: &mut Monitor,
    answered: bool,
    id: Identity,
    elapsed: u32,
) -> Event {
    monitor.probe(answered, id, elapsed)
}

// SAFETY: The monitor thread alone updates its initialized monitor records.
// Only the returned values survive the subsequent sleep or bus operations.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_schedule(
    monitor: &Monitor,
    peer: Option<&Monitor>,
    irq: bool,
    last: u32,
    known: bool,
) -> Schedule {
    monitor.schedule(peer, irq, last, known)
}

// SAFETY: poll_dual_connector lends its exclusive monitor, a separate stack
// record and optional initialized EDID bytes. DisplayWatchGuard protects the
// add-on block. The display change admission remains held throughout the call.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_connector(
    monitor: &mut Monitor,
    input: &Connector,
    head: Option<&[u8; 18]>,
    addon: Option<&[u8; 128]>,
) -> Observation {
    monitor.connector(input, head, addon)
}

// SAFETY: Serialized display startup lends the parsed EDID and immutable
// request with a separate initialized stack timing until this call returns.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_boot_timing(
    input: &Boot,
    mode: &EdidMode,
    out: &mut Timing,
) -> bool {
    input.select(mode, out)
}

// SAFETY: During DisplayChange the hot-plug thread lends its parsed EDID
// and optional active timing. The initialized cursor and output are disjoint
// stack locals. No borrow survives the return to native modesetting.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hotplug_timing(
    search: &mut Search,
    mode: &EdidMode,
    active: Option<&Timing>,
    out: &mut Timing,
) -> bool {
    search.next(mode, active, out)
}

// SAFETY: The caller supplies four writable mode slots. Initialize only the used prefix.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_candidates(
    boot: Mode,
    preferred: Mode,
    out: &mut [MaybeUninit<Mode>; 4],
) -> u32 {
    let mut modes = [Mode::default(); 4];
    let count = hotplug::candidates(boot, preferred, &mut modes);
    for (slot, mode) in out.iter_mut().zip(modes).take(count as usize) {
        slot.write(mode);
    }
    count
}

// SAFETY: The thread lends an initialized stack snapshot and the parsed
// EDID only until it can proceed to the native HVS check.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_scanout_plan(scanout: &Scanout, sink: &EdidMode) -> Plan {
    scanout.plan(sink)
}

// SAFETY: The display change admission protects both records. Each non-null
// block contains 128 initialized bytes, and the borrow ends before publication.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_changed(previous: Record<'_>, incoming: Record<'_>) -> bool {
    previous != incoming
}

// SAFETY: The sole hot-plug thread owns this generation and lends a separate
// initialized snapshot. The native table's ID base is nonzero.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_rebuild(
    input: &Publication,
    base: u32,
    generation: &mut u32,
) -> u32 {
    input.rebuild(base, generation)
}

// SAFETY: All three frequencies are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_frame_ticks(hz: u64, running: u32, preferred: u32) -> u64 {
    hotplug::frame_ticks(hz, running, preferred)
}

/// # Safety
/// Lend the initialized table exclusively under g_notify_lock and a distinct,
/// null-initialized output. Keep accepted rights live until their return.
// SAFETY: The driver releases a replaced right after unlocking.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_register_port(
    table: &mut NotifyTable,
    user: Handle,
    kind: u32,
    port: Handle,
    old: &mut Handle,
) -> i32 {
    table.register(user, kind, port, old)
}

/// # Safety
/// Hold g_notify_lock throughout. Lend the initialized table exclusively
/// and a separate initialized array for the returned rights.
// SAFETY: The driver releases every returned right after unlocking.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_remove_client(
    table: &mut NotifyTable,
    user: Handle,
    drop: &mut [Handle; 12],
) -> u32 {
    table.remove(user, drop)
}

/// # Safety
/// Lend the table exclusively under g_notify_lock. Supply the calling task,
/// live registered rights and XNU's synchronous setAsyncReference64. It must
/// only access the eight words lent to it and cannot retain the pointer.
// SAFETY: The native caller keeps the table locked through reference creation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_set_notify(
    table: &mut NotifyTable,
    user: Handle,
    task: Handle,
    callback: u64,
    refcon: u64,
    kind: u32,
    make_ref: MakeRef,
) -> i32 {
    table.set_notify(user, callback, refcon, kind, |reference, port, cb, rf| {
        // SAFETY: The slot owns this right and lends its eight initialized words
        // exclusively for one XNU call in the client's task.
        unsafe { make_ref(reference.as_mut_ptr(), port, cb, rf, task) }
    })
}

/// # Safety
/// Lend the initialized table under g_notify_lock and keep the lock while
/// consuming the mask and sending the selected notifications.
// SAFETY: Only handles and armed flags are inspected. No references escape.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_armed(table: &NotifyTable, kind: u32) -> u16 {
    table.armed(kind)
}

/// # Safety
/// Lend both initialized firmware records and independent writable storage
/// for one FramebufferDesc. Pass a nonzero power-of-two page size.
// SAFETY: The native caller passes local records and a distinct scanout slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_firmware_scanout(
    settings: &Settings,
    plane: &Plane,
    page_size: u32,
    output: &mut MaybeUninit<Framebuffer>,
) -> bool {
    let Some(framebuffer) = modes::firmware_scanout(settings, plane, page_size) else {
        return false;
    };
    output.write(framebuffer);
    true
}

// SAFETY: Physical addresses are only numbers here and never dereferenced.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_disjoint(
    a: u64,
    a_size: u32,
    b: u64,
    b_size: u32,
    page: u32,
) -> bool {
    modes::disjoint(a, a_size, b, b_size, page)
}

// SAFETY: Both dimensions are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_dpi(width: u32, centimeters: u32) -> u32 {
    modes::dpi(width, centimeters)
}

// SAFETY: Integer-only interface for GetDotPitchFloat.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_float_bits(value: u32) -> u32 {
    modes::float_bits(value)
}

// SAFETY: parse_boot_res_arg initializes the entire local buffer before the call.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_boot_mode(bytes: &[u8; 32]) -> Mode {
    modes::boot_mode(bytes)
}

// SAFETY: DisplayState owns the initialized table, separate from the borrowed timing.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_add_mode(
    entries: &mut [Entry; 32],
    count: u32,
    limits: Limits,
    mode: Mode,
    refresh: u32,
    preferred: bool,
    timing: Option<&Timing>,
) -> u32 {
    let mut table = Table {
        entries,
        count: count as usize,
        limits,
    };
    table.add(mode, refresh, preferred, timing);
    table.count as u32
}

// SAFETY: DisplayState owns both initialized arrays. The EDID and KMS timing
// records are disjoint from the exclusively borrowed mode array.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_modes(
    entries: &mut [Entry; 32],
    limits: Limits,
    output: Mode,
    fixed: bool,
    active: Option<&Timing>,
    preferred: Mode,
    refresh: u32,
    timings: &[Timing; 32],
    count: u32,
) -> u32 {
    let mut table = Table {
        entries,
        count: 0,
        limits,
    };
    table.build(
        output,
        fixed,
        active,
        preferred,
        refresh,
        timings.get(..count as usize).unwrap_or(timings),
    );
    table.count as u32
}

// SAFETY: The mode and optional scan codes belong to the published display.
// IOAVVideoTimingData is a separate initialized local of 20 aligned u32 words.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_ioav_timing(
    entry: &Entry,
    scan: Option<&Overscan>,
    words: &mut [u32; 20],
) {
    entry.ioav_timing(scan, words);
}

// SAFETY: Display publication lends its initialized EDID for this call.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr(sink: &EdidMode, pixels: u32) -> Hdr {
    sink.hdr(pixels)
}

// SAFETY: kms_apply_mode supplies a private timing copy, separate from the
// incoming or published EDID, before acquiring scanout storage.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_admit(timing: &mut Timing, sink: Option<&EdidMode>) -> Admission {
    timing.admit(sink)
}

// SAFETY: DisplayChange protects the initialized mode array and EDID. The
// caller owns the request and receives a slot index, so no borrow survives
// the native display manager query.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_select(
    request: &Request,
    entries: &[Entry; 32],
    sink: Option<&EdidMode>,
) -> Selection {
    request.select(entries, sink)
}

// SAFETY: The same DisplayChange spans both calls. The selected entry and
// EDID remain live and disjoint from the caller's initialized local timing.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_runtime_timing(
    selection: &Selection,
    entry: &Entry,
    sink: Option<&EdidMode>,
    hdr: bool,
    out: &mut Timing,
) -> Status {
    selection.timing(entry, sink, hdr, out)
}

// SAFETY: parse_edid_full lends separate, cleared mode and preference records
// and keeps all 128 base bytes live throughout the call.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_edid_base(
    block: &[u8; 128],
    mode: &mut EdidMode,
    preference: &mut Preference,
) -> bool {
    if !edid::valid(block, true) {
        return false;
    }
    mode.base(block, preference);
    true
}

// SAFETY: Each complete extension is borrowed separately from the initialized
// mode. The borrow ends before the mailbox reads another block.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_edid_extension(
    block: &[u8; 128],
    mode: &mut EdidMode,
    first: bool,
) {
    mode.extension(block, first)
}

// SAFETY: The original base block remains live and disjoint from both exclusive
// output records until the caller finishes parsing.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_edid_finish(
    base: &[u8; 128],
    mode: &mut EdidMode,
    preference: &mut Preference,
) -> bool {
    mode.finish(base, preference)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: XNU cannot unwind. The kernel build rejects reachable panic paths.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
