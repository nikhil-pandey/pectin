//! Copy display tiles to BGRA, either in the open job or in a fresh pass.
#![forbid(unsafe_code)]

use crate::display::{Conversion, Displays, Output, Presentation, Scanout, Target};
use crate::draw_plan::{Bindings, Room};
use crate::geometry::Rect;
use crate::order::{self, Jobs};
use crate::runtime;
use crate::storage::Handle;
use crate::validation::Surface;
use crate::validation::presentation::{Color, MAX_RECTS, Quad, quad};

// Project client fields only at the point the operation requires them. A
// declined request may have no usable damage list or scanout storage.
pub trait Request {
    fn output(&self) -> Output;
    fn target(&self) -> Target;
    fn damage(&self, out: &mut [Rect]) -> bool;
    fn begin(&self) -> bool;
    fn copy(&self, display: &Scanout, damage: &[Rect], standalone: bool) -> bool;
    fn conversion(&self, room: Room) -> Conversion;
    fn pipeline(&self, key: u64) -> Handle;
    fn encode(&self, bindings: &Bindings, quad: &Quad) -> bool;
    fn store(&self, damage: &[Rect]);
    fn destroy(&self, reset_twin: bool);
}

pub fn detach(
    jobs: &mut impl Jobs,
    initialized: bool,
    handle: u32,
    output: impl FnOnce() -> Output,
) {
    if initialized {
        order::restore(jobs);
        let active = jobs.state().open.active;
        if active && output().uses(handle) {
            // The active job still names the memory about to be released.
            order::submit(jobs, order::DRAIN);
        }
    }
}

pub fn copy_tiles(
    jobs: &mut impl Jobs,
    request: &impl Request,
    initialized: bool,
    count: i32,
    fields: impl FnOnce() -> (Surface, Surface),
    scanout: impl FnOnce() -> Scanout,
) -> bool {
    if !initialized || runtime::dead() || !(1..=MAX_RECTS as i32).contains(&count) {
        return false;
    }
    let (source, display) = fields();
    if !source.can_copy_tiles(&display, count) || jobs.off(c"tilecopy") {
        return false;
    }
    // Standalone damage must survive any submission, replay and slot reuse.
    let mut rects = [Rect::default(); MAX_RECTS];
    let damage = &mut rects[..count as usize];
    if !request.damage(damage) {
        return false;
    }
    order::restore(jobs);
    order::replay(jobs);
    order::submit(jobs, order::QUEUE);
    let held = jobs.state().held.active;
    if runtime::dead() || held || !request.begin() {
        return false;
    }
    if !request.copy(&scanout(), damage, true) {
        jobs.state().open.active = false;
        request.destroy(true);
        return false;
    }
    Presentation::STANDALONE.record(&mut jobs.state().open.progress);
    true
}

pub fn present(
    jobs: &mut impl Jobs,
    request: &impl Request,
    displays: &Displays,
    initialized: bool,
    handle: u32,
    count: i32,
) -> bool {
    order::restore(jobs);
    if !initialized || runtime::dead() || !jobs.state().open.active {
        return false;
    }
    let output = request.output();
    let source = request.target();
    let mode = output.present(&jobs.state().open.target, &source, handle, count);
    if mode == Presentation::REJECT || jobs.off(c"onepass") {
        return false;
    }
    let mut rects = [Rect::default(); MAX_RECTS];
    let damage = &mut rects[..count as usize];
    if mode == Presentation::COPY {
        let Some(twin) = displays.find(&source).filter(|s| s.client.handle == handle) else {
            return false;
        };
        if !request.damage(damage) {
            return false;
        }
        // A failed extra store leaves the original job available.
        if !request.copy(twin, damage, false) {
            return false;
        }
    } else {
        let room = Room::snapshot(&jobs.state());
        let conversion = request.conversion(room);
        if conversion.key == 0 {
            return false;
        }
        let Some(pipeline) = request.pipeline(conversion.key) else {
            return false;
        };
        let (offset, _) = jobs.state().open.progress.stream_bytes();
        let bindings = Bindings::scanout(
            Some(pipeline),
            conversion.streams,
            offset,
            source.width,
            source.height,
        );
        // Each rendered tile sees a six-vertex full-surface conversion.
        // Additional coverage is read only after the draw encoded successfully.
        let vertices = quad(0, 0, Color([0.0; 4]), true);
        if !request.encode(&bindings, &vertices) {
            jobs.state().open.active = false;
            request.destroy(false);
            return false;
        }
        if !request.damage(damage) {
            return false;
        }
        request.store(damage);
    }
    mode.record(&mut jobs.state().open.progress);
    if mode == Presentation::CONVERT {
        runtime::drawn(6, false);
    }
    true
}
