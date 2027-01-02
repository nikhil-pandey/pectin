//! Pass recording and submission from graphics/metal/renderer/pass.h at a9eb672e.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
use super::{Buffer, Commands, Pass, Renderer, client, packets};
use crate::fixed_pass::{Batch, Job, Submission, Target, Window};
use core::mem::offset_of;

const SUBMIT_CL: u32 = 5;
const SUBMIT_BATCH: u32 = 11;

const _: () = {
    assert!(size_of::<Target>() == 40 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, address) == 0 && offset_of!(Target, handle) == 4);
    assert!(offset_of!(Target, width) == 8 && offset_of!(Target, height) == 16);
    assert!(offset_of!(Target, pitch) == 24 && offset_of!(Target, clear) == 32);
    assert!(offset_of!(Target, load) == 36 && offset_of!(Target, depth) == 37);
    assert!(size_of::<Job>() == 28 && align_of::<Job>() == 4);
    assert!(offset_of!(Job, bcl_start) == 0 && offset_of!(Job, bcl_end) == 4);
    assert!(offset_of!(Job, rcl_start) == 8 && offset_of!(Job, rcl_end) == 12);
    assert!(offset_of!(Job, qma) == 16 && offset_of!(Job, qms) == 20 && offset_of!(Job, qts) == 24);
    assert!(size_of::<Batch>() == 180 && align_of::<Batch>() == 4);
    assert!(offset_of!(Batch, cl) == 0 && offset_of!(Batch, pre_sync_count) == 28);
    assert!(offset_of!(Batch, post_sync_count) == 32 && offset_of!(Batch, pre_sync_handles) == 36);
    assert!(offset_of!(Batch, post_sync_handles) == 164);
};

#[repr(C)]
#[derive(Default)]
pub(super) struct Clear {
    pub(super) commands: Buffer,
    pub(super) tiles: Buffer,
    pub(super) disabled: bool,
}

layout!(Clear, 56, 8, commands = 0, tiles = 24, disabled = 48);

impl Commands {
    fn new(buffer: Buffer, start: u32) -> Self {
        let base = buffer.cpu.wrapping_add(start as usize);
        Self {
            base,
            cursor: base,
            address: buffer.address.wrapping_add(start),
            capacity: (buffer.size as u32).wrapping_sub(start),
        }
    }

    fn used(self) -> u32 {
        self.cursor.addr().wrapping_sub(self.base.addr()) as u32
    }

    fn end(self) -> u32 {
        self.address.wrapping_add(self.used())
    }
}

/// # Safety
/// Supply a null or exclusive renderer with both command mappings
/// available after successful initialization.
pub(super) unsafe fn begin(ctx: *mut Renderer, target: Target) -> bool {
    // SAFETY: The device initializes the status byte before a pass can start.
    if ctx.is_null() || !unsafe { (*ctx).initialized } || !target.valid() {
        return false;
    }
    // SAFETY: The new pass owns both streams and resets all dependencies.
    let ctx = unsafe { &mut *ctx };
    ctx.pass = Pass {
        target,
        active: true,
        binning: Commands::new(ctx.binning, 0),
        rendering: Commands::new(ctx.rendering, 0),
        ..Pass::default()
    };
    // SAFETY: A successful initialization reserved the full binning buffer.
    unsafe { packets::begin(&mut ctx.pass.binning, target) };
    true
}

/// # Safety
/// An active pass must own the next clip packet in its binning mapping.
pub(super) unsafe fn clip(ctx: *mut Renderer, x: u32, y: u32, width: u32, height: u32) {
    // SAFETY: A non-null renderer has an initialized pass status.
    if ctx.is_null() || !unsafe { (*ctx).pass.active } {
        return;
    }
    // SAFETY: The active pass retains its validated target and cursor.
    let pass = unsafe { &mut (*ctx).pass };
    let window = pass.target.clip(Window {
        x,
        y,
        width,
        height,
    });
    // SAFETY: The caller reserved a single clip in the binning list.
    unsafe { packets::clip(&mut pass.binning, window) };
}

/// # Safety
/// Supply exclusive access to the retained rendering mapping, with a
/// validated target and live tile allocation for this pass.
unsafe fn render_list(ctx: &mut Renderer) {
    let mut tile = Commands::new(ctx.rendering, 0);
    let pass = &mut ctx.pass;
    // SAFETY: The generic tile list occupies the first 256 bytes. Both
    // the clear and the regular mapping have room for the complete RCL.
    unsafe {
        packets::tile(&mut tile, pass.target, pass.draws != 0);
        pass.rendering = Commands::new(ctx.rendering, 256);
        packets::render(
            &mut pass.rendering,
            pass.target,
            ctx.tiles.address,
            ctx.rendering.address,
            tile.end(),
        );
    }
}

/// # Safety
/// The renderer retains both mappings until submission, including space
/// for the final flush byte at the current binning cursor.
pub(super) unsafe fn batch(ctx: &mut Renderer) -> Batch {
    // SAFETY: Finish the two streams before measuring either of them.
    unsafe {
        packets::flush(&mut ctx.pass.binning);
        render_list(ctx);
    }
    let pass = &ctx.pass;
    Submission {
        binning: ctx.binning.handle,
        rendering: ctx.rendering.handle,
        indirect: ctx.indirect.handle,
        vertices: ctx.vertices.handle,
        bcl_start: pass.binning.address,
        bcl_bytes: pass.binning.used(),
        rcl_start: pass.rendering.address,
        rcl_bytes: pass.rendering.used(),
        tiles: ctx.tiles.address,
        tile_bytes: ctx.tiles.size as u32,
        tile_state: ctx.tile_state.address,
        draws: pass.draws,
        vertex_bytes: pass.vertex_bytes,
        dependency_count: pass.dependency_count,
    }
    .batch(&pass.target, &pass.dependencies)
}

/// # Safety
/// An active renderer owns its mappings through the synchronous call.
/// A supplied duration must be a writable word.
pub(super) unsafe fn end(ctx: *mut Renderer, duration: *mut u64) -> i32 {
    // SAFETY: A supplied renderer has an initialized pass status.
    if ctx.is_null() || !unsafe { (*ctx).pass.active } {
        return 0;
    }
    // SAFETY: Only an active, initialized renderer reaches this point.
    let ctx = unsafe { &mut *ctx };
    ctx.pass.active = false;
    let mut elapsed = 0;
    // SAFETY: All buffers in this completed batch are retained until
    // submission returns, even if the user client rejects it.
    unsafe {
        let job = batch(ctx);
        if !client::submit(ctx.connection, SUBMIT_BATCH, &job, &mut elapsed) {
            return 0;
        }
    }
    ctx.passes = ctx.passes.wrapping_add(1);
    ctx.microseconds = ctx.microseconds.wrapping_add(elapsed);
    ctx.draws = ctx.draws.wrapping_add(ctx.pass.draws.into());
    if !duration.is_null() {
        // SAFETY: Only a successful submission writes the optional time.
        unsafe { duration.write(elapsed) };
    }
    1
}

/// # Safety
/// Supply the exclusive clear state for this live client and retain all
/// mappings through submission. A non-null time accumulator must be writable.
pub(super) unsafe fn clear(
    state: *mut Clear,
    connection: u32,
    target: Target,
    seconds: *mut f64,
) -> bool {
    if connection == 0 {
        return false;
    }
    // SAFETY: The device retains one initialized state per client.
    let state = unsafe { &mut *state };
    if state.disabled || target.load || target.depth || !target.valid() {
        return false;
    }
    if state.commands.cpu.is_null() {
        // SAFETY: The clear uses the default mapping. Preserve the created
        // handle on a map failure and leave the clear path enabled.
        unsafe {
            let Some(commands) = client::buffer(connection, client::CREATE, 64 * 1024) else {
                return false;
            };
            state.commands = commands;
            let Some(cpu) = client::map(connection, commands.handle, client::ANYWHERE) else {
                return false;
            };
            state.commands.cpu = cpu;
        }
    }
    if state.tiles.handle == 0 {
        // SAFETY: The separate GPU-only tile pool never needs a CPU mapping.
        let Some(tiles) = (unsafe { client::buffer(connection, client::CREATE, 256 * 1024) })
        else {
            return false;
        };
        state.tiles = tiles;
    }
    let mut ctx = Renderer {
        rendering: state.commands,
        tiles: state.tiles,
        pass: Pass {
            target,
            ..Pass::default()
        },
        ..Renderer::default()
    };
    // SAFETY: The command mapping owns at least 64 KiB. A clear outside a
    // pass has no binning list, draws, load or depth attachment.
    unsafe { render_list(&mut ctx) };
    let job = Job {
        rcl_start: ctx.pass.rendering.address,
        rcl_end: ctx.pass.rendering.end(),
        ..Job::default()
    };
    let mut duration = 0;
    // SAFETY: Both allocations stay live across submission. Only a failed
    // submit disables future clears. Sync the target only on success.
    unsafe {
        client::action(connection, client::SYNC, state.commands.handle.into());
        if !client::submit(connection, SUBMIT_CL, &job, &mut duration) {
            state.disabled = true;
            return false;
        }
        if !seconds.is_null() {
            *seconds += duration as f64 / 1e6;
        }
        client::action(connection, client::SYNC, target.handle.into());
    }
    true
}

/// # Safety
/// Supply the renderer and mappings required by begin.
// SAFETY: Sole pass entry declared by native/fixed_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_begin_pass(ctx: *mut Renderer, target: Target) -> bool {
    // SAFETY: The device owns the renderer and its stream mappings.
    unsafe { begin(ctx, target) }
}

/// # Safety
/// Reserve a clip packet in an active renderer.
// SAFETY: Sole clip entry declared by native/fixed_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_clip(ctx: *mut Renderer, x: u32, y: u32, width: u32, height: u32) {
    // SAFETY: The device retains the renderer for this immediate write.
    unsafe { clip(ctx, x, y, width, height) }
}

/// # Safety
/// Retain the active renderer, mappings and optional timing destination.
// SAFETY: Sole batch submission entry declared by native/fixed_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_end_pass(ctx: *mut Renderer, duration: *mut u64) -> i32 {
    // SAFETY: The device lends its state through the synchronous submit.
    unsafe { end(ctx, duration) }
}

/// # Safety
/// Retain the clear state and optional time accumulator for the live client.
// SAFETY: Sole clear submission entry declared by native/fixed_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_clear(
    state: *mut Clear,
    connection: u32,
    target: Target,
    seconds: *mut f64,
) -> bool {
    // SAFETY: The device owns all mappings until submission returns.
    unsafe { clear(state, connection, target, seconds) }
}
