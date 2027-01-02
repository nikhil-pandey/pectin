//! The shared-job comparison's WindowServer client. All GPU images are
//! created on the same process-lifetime connection as the compiler.
use super::{ClientDraw, Source, submit, submit_clear};
use crate::batch::SurfaceRef;
use crate::entry_ffi;
use crate::geometry::Rect;
use crate::stage::COPY_CLAMP;
use core::ffi::c_void;
use core::ptr::{from_ref, null, null_mut};
use pectin_graphics_v3d::compiler::shared;

pub struct Renderer(*mut c_void);

impl Renderer {
    /// # Safety
    /// Install once on a fresh process-global compositor before drawing.
    /// Bind the paired compiler device before submitting any work.
    pub unsafe fn install() -> Self {
        let (ops, client) = shared::backend();
        // SAFETY: The simulated client and ops live for the entire process.
        let result = unsafe { entry_ffi::install(ops, client, null(), null()) };
        assert_ne!(result, 0);
        Self(client)
    }

    pub fn flush(&self) {
        entry_ffi::flush_shared();
    }

    pub fn wait(&self, sequence: u64) {
        // SAFETY: The queue retains the client and all submitted BOs.
        assert!(unsafe { shared::wait(self.0, sequence) });
    }
}

pub struct Image(Source);

impl Image {
    /// # Safety
    /// Retain the supplied GPU allocation on the shared connection for
    /// process life. It must cover width * height 32-bit pixels.
    pub unsafe fn new(handle: u32, va: u32, width: u32, height: u32) -> Self {
        Self(Source {
            reference: SurfaceRef {
                handle,
                surface_id: 0,
            },
            va,
            width,
            height,
            pitch: width * 4,
            len: width * height * 4,
            bpp: 4,
            clean: 1,
            no_post_sync: 1,
            ..Source::default()
        })
    }

    pub fn reference(&self) -> SurfaceRef {
        self.0.reference
    }

    pub fn handle(&self) -> u32 {
        self.0.reference.handle
    }

    pub fn va(&self) -> u32 {
        self.0.va
    }

    pub fn size(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }

    pub fn set_surface_id(&mut self, id: u32) {
        self.0.reference.surface_id = id;
    }

    pub fn set_generation(&mut self, generation: u64) {
        self.0.generation = generation;
    }

    pub fn surface(&self) -> *const c_void {
        from_ref(&self.0).cast()
    }

    pub fn wrote(&self, generation: u64) {
        // SAFETY: This process owns the handle and enters without the lock.
        unsafe { entry_ffi::wrote(self.handle(), generation) };
    }

    pub fn clear(&self) {
        // SAFETY: Both arguments live through the call and the BO through completion.
        assert!(unsafe { submit_clear(entry_ffi::draw_ops(), 1, &self.0, &[0., 0., 0., 1.]) });
    }

    fn draw(&self, texture: Option<&Source>, uv: [f32; 2]) {
        let vertices = vertices([8., 8.], [40., 40.], uv);
        let draw = ClientDraw {
            dst: self.0.clone(),
            fs: if texture.is_some() { 2 } else { 1 }, // MFWS_FS_TEX or MFWS_FS_COLOR
            textures: [texture.cloned().unwrap_or_default(), Source::default()],
            clip_x1: self.0.width as i32,
            clip_y1: self.0.height as i32,
            verts: vertices.as_ptr().cast(),
            count: 4,
            strip: 1,
            ..ClientDraw::default()
        };
        // SAFETY: The client descriptors, strip and any CPU texels stay
        // live through staging. The two GPU clients retain their allocations.
        let status =
            unsafe { submit(entry_ffi::draw_ops(), 1, from_ref(&draw).cast(), null_mut()) };
        assert_ne!(status, 0);
    }

    pub fn rect(&self) {
        self.draw(None, [0.; 2]);
    }

    pub fn picture(&self, texture: &Self, uv: [f32; 2]) {
        self.draw(Some(&texture.0), uv);
    }

    pub fn text(&self, texels: &[u32; 256], u: f32) {
        let source = Source {
            width: 16,
            height: 16,
            pitch: 64,
            len: size_of_val(texels) as u32,
            bpp: 4,
            cpu: texels.as_ptr().cast(),
            ..Source::default()
        };
        self.draw(Some(&source), [u, 0.]);
    }

    pub fn pair(&self, scanout: &Self) {
        // SAFETY: Both BOs stay live beyond detachment.
        unsafe { entry_ffi::pair(&self.0, &scanout.0) };
    }

    pub fn present(&self, scanout: &Self, damage: [i32; 4]) {
        let [x0, y0, x1, y1] = damage;
        let rect = Rect { x0, y0, x1, y1 };
        // SAFETY: The compositor copies the damage and retains the paired BOs.
        let status = unsafe { entry_ffi::present(self.surface(), scanout.handle(), &rect, 1) };
        assert_ne!(status, 0);
    }

    pub fn forget(&self) {
        // SAFETY: The scanout BO stays live after leaving the display table.
        unsafe { entry_ffi::forget(self.handle()) };
    }

    pub fn draw_alone(&self, texture: &Self, sequence: &mut u64) -> i32 {
        let w = self.0.width as f32;
        let h = self.0.height as f32;
        let vertices = vertices([0., 0.], [w, h], [0.; 2]);
        let draw = ClientDraw {
            dst: self.0.clone(),
            op: COPY_CLAMP,
            inputs: [0, 0], // MFWS_IN_TEX
            textures: [texture.0.clone(), Source::default()],
            write_mask: 15,
            copy_edge: 1,
            copy_rc: [0., 0., w - 1., h - 1.],
            clip_x1: self.0.width as i32,
            clip_y1: self.0.height as i32,
            verts: vertices.as_ptr().cast(),
            count: 4,
            strip: 1,
            ..ClientDraw::default()
        };
        // SAFETY: The exclusive sequence output cannot alias the draw or strip.
        unsafe { submit(entry_ffi::draw_ops(), 1, from_ref(&draw).cast(), sequence) }
    }
}

// mfws_vertex in mfws.h, including the unused second texture coordinates.
fn vertices(low: [f32; 2], high: [f32; 2], uv: [f32; 2]) -> [[f32; 10]; 4] {
    core::array::from_fn(|index| {
        let x = if index & 1 == 0 { low[0] } else { high[0] };
        let y = if index & 2 == 0 { low[1] } else { high[1] };
        [x, y, x + uv[0], y + uv[1], 0., 0., 1., 1., 1., 1.]
    })
}
