//! Hardware-only scene from tests/pi/fixed.c at 542aa2db. Each pipeline
//! writes one tightly packed BGRA frame to stdout in resident program order.
use super::*;
use crate::transfer::TfuJob;
use core::mem::MaybeUninit;
use std::eprintln;
use std::io::{self, Write};

#[path = "scene/pixels.rs"]
mod pixels;

const SIDE: usize = 64;
const PIXELS: usize = SIDE * SIDE;
const WIDTH: u32 = SIDE as u32;
const SOLID: i32 = 0;
const HALF: i32 = 2;
const XR: i32 = 3;
const MASK: i32 = 4;
const QUAD_SAMPLER: i32 = 5;
const MESH_LIT: i32 = 6;
const MESH_SAMPLER: i32 = 8;
const GPU_INFO: u32 = 0;
const SUBMIT_TFU: u32 = 4;
const SYNC_BUFFER: u32 = 7;

// SAFETY: Darwin IOKitLib.h and mach_init.h. The scalar and struct methods
// synchronously borrow their argument buffers. native/fixed.c verifies the
// renderer layouts, GPU selectors and resident pipeline indices.
unsafe extern "C" {
    static mut mach_task_self_: u32;
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
    fn IOServiceOpen(service: u32, task: u32, kind: u32, connection: &mut u32) -> i32;
    fn IOObjectRelease(service: u32) -> i32;
    fn IOServiceClose(connection: u32) -> i32;
    fn IOConnectCallStructMethod(
        connection: u32,
        method: u32,
        input: *const c_void,
        size: usize,
        output: &mut Info,
        bytes: &mut usize,
    ) -> i32;
    fn IOConnectCallScalarMethod(
        connection: u32,
        method: u32,
        input: &u64,
        count: u32,
        output: *mut u64,
        outputs: *mut u32,
    ) -> i32;
    fn IOConnectCallMethod(
        connection: u32,
        method: u32,
        input: *const u64,
        count: u32,
        job: &TfuJob,
        size: usize,
        elapsed: &mut u64,
        outputs: &mut u32,
        data: *mut c_void,
        bytes: *mut usize,
    ) -> i32;
    safe static pectin_test_allocate: unsafe extern "C" fn(u32, &mut Buffer, u64) -> bool;
    safe static pectin_test_end_pass: unsafe extern "C" fn(&mut Renderer, *mut u64) -> i32;
}

struct Client(u32);

impl Client {
    fn open() -> Result<Self, i32> {
        // SAFETY: Default port zero, terminated service name and ownership of
        // the matching dictionary transferred to IOServiceGetMatchingService.
        let service = unsafe {
            IOServiceGetMatchingService(0, IOServiceMatching(c"PectinV3DAccelerator".as_ptr()))
        };
        if service == 0 {
            return Err(1);
        }
        let mut port = 0;
        // SAFETY: The retained service is released exactly once after open.
        let status = unsafe {
            let status = IOServiceOpen(service, mach_task_self_, 0, &mut port);
            IOObjectRelease(service);
            status
        };
        if status != 0 { Err(2) } else { Ok(Self(port)) }
    }

    fn allocate(&self, bytes: usize) -> Option<Buffer> {
        let mut buffer = Buffer::default();
        // SAFETY: The unique output lives through allocation. The same client
        // retains the resulting shared mapping until all submissions finish.
        if unsafe { pectin_test_allocate(self.0, &mut buffer, bytes as u64) }
            && !buffer.cpu.is_null()
            && buffer.size >= bytes as u64
        {
            Some(buffer)
        } else {
            None
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: One matching close for the live connection and its mappings.
        unsafe { IOServiceClose(self.0) };
    }
}

struct Scene<'a> {
    client: &'a Client,
    gpu: Renderer,
    raster: Buffer,
    coverage: Buffer,
    tiled: Buffer,
    target: Buffer,
}

fn texture() -> Texture {
    Texture::new(WIDTH, WIDTH, 0)
}

fn quad(rgba: [f32; 4]) -> Quad {
    Quad {
        x: 0.0,
        y: 0.0,
        width: SIDE as f32,
        height: SIDE as f32,
        u0: 0.0,
        v0: 0.0,
        u1: 1.0,
        v1: 1.0,
        rgba,
    }
}

const SIZES: [u32; 5] = [WIDTH, WIDTH, WIDTH, 1, WIDTH];

fn model() -> [u32; 44] {
    let mut words = [0; 44];
    for index in [0, 5, 10, 15] {
        words[index] = 1_f32.to_bits();
        words[16 + index] = 1_f32.to_bits();
    }
    words[34] = 1_f32.to_bits();
    words[35] = 0.15_f32.to_bits();
    words[38] = 3_f32.to_bits();
    words[40..43].fill(WIDTH);
    words
}

impl<'a> Scene<'a> {
    fn new(client: &'a Client) -> Option<Self> {
        let mut info = Info::default();
        let mut bytes = size_of::<Info>();
        let mut gpu = Renderer::default();
        // SAFETY: GPU_INFO takes no input and returns one checked information
        // record. The renderer exclusively owns its freshly mapped streams.
        unsafe {
            if IOConnectCallStructMethod(client.0, GPU_INFO, null(), 0, &mut info, &mut bytes) != 0
                || bytes != size_of::<Info>()
                || !pectin_test_initialize(&mut gpu, client.0, &info)
            {
                return None;
            }
        }
        Some(Self {
            client,
            gpu,
            raster: client.allocate(PIXELS * 8)?,
            coverage: client.allocate(PIXELS)?,
            target: client.allocate(PIXELS * 4)?,
            tiled: client.allocate(texture().surface().bytes as usize)?,
        })
    }

    fn begin(&mut self, load: bool, depth: bool) -> bool {
        let target = Target {
            address: self.target.address,
            handle: self.target.handle,
            width: SIDE,
            height: SIDE,
            pitch: SIDE * 4,
            clear: if load { 0 } else { 0x1234_5678 },
            load,
            depth,
        };
        // SAFETY: All four mappings and command streams are live with no outstanding pass.
        unsafe { pectin_test_begin_pass(&mut self.gpu, target) }
    }

    fn upload(&mut self, inputs: &mut Inputs) -> bool {
        let port = self.client.0;
        let handle = u64::from(self.raster.handle);
        // SAFETY: Synchronize the source using a single scalar and no output.
        unsafe { IOConnectCallScalarMethod(port, SYNC_BUFFER, &handle, 1, null_mut(), null_mut()) };
        if port == 0 || self.raster.address == 0 || self.tiled.address == 0 {
            return false;
        }
        let layout = texture();
        let job = layout.transfer(self.raster.address, self.tiled.address, WIDTH);
        let mut elapsed = 0;
        let mut count = 1;
        // SAFETY: Both GPU buffers are retained. The TFU borrows its fixed
        // request and returns one scalar. The sampler writes two disjoint slots.
        unsafe {
            if IOConnectCallMethod(
                port,
                SUBMIT_TFU,
                null(),
                0,
                &job,
                size_of::<TfuJob>(),
                &mut elapsed,
                &mut count,
                null_mut(),
                null_mut(),
            ) != 0
            {
                return false;
            }
            let [address, state, _] = &mut inputs.storage;
            pectin_test_sampler(
                &mut self.gpu,
                layout,
                self.tiled.address,
                true,
                true,
                true,
                address,
                state,
            )
        }
    }

    fn mesh(&mut self, pipe: i32, uniforms: &[u32; 44], storage: [u32; 3]) -> bool {
        let inputs = Inputs {
            constants: uniforms.as_ptr(),
            storage,
        };
        let gpu = &mut self.gpu;
        let mut stream = Stream {
            size: gpu.vertices.size,
            base: gpu.vertices.address,
            used: gpu.pass.vertex_bytes,
        };
        let block = stream.vertices(6, size_of::<[f32; 12]>());
        gpu.pass.vertex_bytes = stream.used;
        if !block.valid || gpu.vertices.cpu.is_null() {
            return false;
        }
        let vertices = [0, 1, 3, 0, 3, 2].map(|corner| {
            let u = (corner & 1) as f32;
            let t = (corner >> 1) as f32;
            [
                2.0 * u - 1.0,
                1.0 - 2.0 * t,
                0.5,
                0.0,
                0.0,
                1.0,
                1.0,
                0.75,
                0.5,
                1.0,
                u,
                t,
            ]
        });
        let draw = Draw {
            pipe,
            layout: &pectin_mesh,
            vertex: block.address,
            count: 6,
            limit: 6,
            bindings: inputs,
            depth: true,
            write_depth: true,
            ..Draw::default()
        };
        // SAFETY: The allocator reserved six contiguous vertices at a 16-byte
        // aligned offset. Native draw borrows the live uniforms synchronously.
        unsafe {
            gpu.vertices
                .cpu
                .add(block.start as usize)
                .cast::<[[f32; 12]; 6]>()
                .write(vertices);
            pectin_test_draw(gpu, draw) != 0
        }
    }

    fn frame(&mut self, duration: Option<&mut u64>) -> Option<&[u8; PIXELS * 4]> {
        // SAFETY: The caller supplies null or a live duration slot. A successful
        // synchronous end publishes the complete 64 by 64 BGRA mapping. The
        // exclusive scene borrow prevents another draw while bytes are read.
        unsafe {
            if pectin_test_end_pass(&mut self.gpu, duration.map_or(null_mut(), |slot| slot)) == 0 {
                return None;
            }
            Some(&*self.target.cpu.cast::<[u8; PIXELS * 4]>())
        }
    }

    fn render(&mut self, pipe: i32, output: &mut impl Write) -> bool {
        // SAFETY: The two separately allocated mappings cover these exact
        // lengths. No GPU operation can access them during input preparation.
        unsafe {
            pixels::prepare(
                pipe,
                &mut *self.raster.cpu.cast::<[MaybeUninit<u8>; PIXELS * 8]>(),
                &mut *self.coverage.cpu.cast::<[MaybeUninit<u8>; PIXELS]>(),
            );
        }
        let mesh = pipe >= MESH_LIT;
        if !self.begin(false, mesh) {
            return false;
        }
        let model = model();
        let mut inputs = Inputs {
            constants: if mesh { model.as_ptr() } else { SIZES.as_ptr() },
            storage: [self.raster.address, self.coverage.address, 0],
        };
        if matches!(pipe, QUAD_SAMPLER | MESH_SAMPLER) {
            if !self.upload(&mut inputs) {
                return false;
            }
        } else {
            self.gpu.pass.reference(self.raster.handle);
            self.gpu.pass.reference(self.coverage.handle);
        }
        let drawn = if mesh {
            self.mesh(pipe, &model, inputs.storage)
        } else {
            // SAFETY: The pass, constants and referenced storage are live.
            unsafe {
                pectin_test_draw_quad(
                    &mut self.gpu,
                    pipe,
                    quad([1.0, 0.75, 0.5, 1.0]),
                    inputs,
                    0,
                    0,
                )
            }
        };
        if !drawn {
            return false;
        }
        let mut elapsed = 0;
        let Some(bytes) = self.frame(Some(&mut elapsed)) else {
            return false;
        };
        if !pixels::check(pipe, bytes) {
            return false;
        }
        eprintln!("PASS pipeline {pipe}, {PIXELS} pixels");
        output.write_all(bytes).is_ok()
    }

    fn partial(&mut self) -> bool {
        // SAFETY: The previous pass has finished and the target has space
        // for exactly this many initialized 32-bit pixels.
        unsafe {
            for index in 0..PIXELS {
                self.target
                    .cpu
                    .cast::<u32>()
                    .add(index)
                    .write(0xff12_3400 + index as u32);
            }
        }
        if !self.begin(true, false) {
            return false;
        }
        let inputs = Inputs {
            constants: SIZES.as_ptr(),
            ..Inputs::default()
        };
        // SAFETY: The clip lies inside this active pass. The solid quad
        // uses the static uniform block and no other buffers.
        unsafe {
            pectin_test_clip(&mut self.gpu, 7, 11, 19, 23);
            if !pectin_test_draw_quad(&mut self.gpu, SOLID, quad([1.0; 4]), inputs, 0, 0) {
                return false;
            }
        }
        if !self.frame(None).is_some_and(pixels::partial) {
            return false;
        }
        eprintln!("PASS clipped draw and preserved surrounding pixels");
        true
    }
}

fn run() -> Result<(), i32> {
    let client = Client::open()?;
    let mut output = io::stdout().lock();
    let mut scene = Scene::new(&client).ok_or(3)?;
    for pipe in SOLID..=MESH_SAMPLER {
        if !scene.render(pipe, &mut output) {
            return Err(10 + pipe);
        }
    }
    if !scene.partial() {
        return Err(30);
    }
    drop(client);
    output.flush().map_err(|_| 4)
}

// SAFETY: Only the hardware scene archive provides this executable's entry.
#[unsafe(export_name = "main")]
extern "C" fn fixed_scene() -> i32 {
    run().err().unwrap_or(0)
}
