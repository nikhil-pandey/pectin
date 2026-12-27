//! Offscreen GPU diagnostics. Keep the native order of allocations, shader
//! compilation, validation and submission so CLIF captures remain comparable.
#![forbid(unsafe_code)]

mod compute;
mod depth;
mod quads;

use crate::cli::Options;
use crate::ffi::{Buffer, Device, Format, Job, Pipeline, Surface};
use std::ffi::{CStr, OsStr};
use std::fs::{DirBuilder, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::{ffi::OsStrExt, fs::DirBuilderExt};

const FRAME: [u32; 2] = [1920, 1080];
pub(crate) const TEXTURE: [u32; 2] = [256, 256];
const ORIGIN: [u32; 2] = [832, 412];
const CLEAR: [f32; 4] = [0.10, 0.20, 0.40, 1.0];
const BLACK: [f32; 4] = [0., 0., 0., 1.];
const UNWRITTEN: u32 = 0xdeadbeef;

pub(crate) fn start(options: &Options<'_>) {
    if let Some(dir) = options.dump {
        let _ = DirBuilder::new()
            .mode(0o755)
            .create(OsStr::from_bytes(dir.to_bytes()));
    }
    let mode = if options.offline {
        "OFFLINE: encode + validate only"
    } else {
        "hardware"
    };
    println!("pectin-gpu-test: V3D rendering test ({mode})");
}

pub(crate) fn run(gpu: &Device) -> Result<u32, ()> {
    // The initial quad's resources remain live through the 3D and CSD jobs.
    let [width, height] = FRAME;
    let mut target = gpu
        .raster(c"offscreen_rt", width, height)
        .inspect_err(|_| {
            println!("FAIL     cannot allocate the {width}x{height} offscreen render target");
        })?;
    let mut failures = quads::clear(gpu, &mut target);
    let [w, h] = TEXTURE;
    println!("\n[2/7] TFU {w}x{h} BGRA8 raster -> UIF");
    let mut linear = gpu
        .raster(c"tex_linear", w, h)
        .inspect_err(|_| println!("FAIL     cannot allocate texture BOs"))?;
    let mut tiled = gpu
        .tiled(c"tex_uif", Format::Bgra)
        .inspect_err(|_| println!("FAIL     cannot allocate texture BOs"))?;
    failures += quads::transfer(gpu, &mut linear, &mut tiled);

    let [x, y] = ORIGIN;
    println!("\n[3/7] QUAD clear + {w}x{h} textured quad at ({x},{y}), nearest filtering");
    let pipe = gpu
        .pipeline(crate::ffi::Shader::Quad)
        .ok_or_else(|| println!("FAIL     QUAD: shader compile failed"))?;
    let [cs, vs, fs] = pipe.counts;
    println!("         shaders: cs {cs}, vs {vs}, fs {fs} QPU instructions");
    let mut vertices = gpu.buffer(c"vertices", 6 * 4)?;
    vertices.floats(quads::vertices(false).as_flattened());
    failures += quads::render(gpu, &mut target, &tiled, &pipe, &vertices)?;
    failures += depth::run(gpu)?;
    failures += compute::run(gpu)?;
    // Keep the original teardown order for the final BO counter query.
    drop(pipe);
    Ok(failures)
}

pub(crate) fn finish(offline: bool, failures: u32) -> i32 {
    if offline {
        let suffix = if failures != 0 { " WITH ERRORS" } else { "" };
        println!("\nOFFLINE: all jobs encoded and validated{suffix}; nothing was executed");
    } else {
        println!("\nRESULT {}: {failures} job(s) failed", status(failures));
    }
    i32::from(failures != 0)
}

fn status(wrong: u32) -> &'static str {
    if wrong == 0 { "PASS" } else { "FAIL" }
}

pub(crate) struct Target<'a> {
    pub color: Option<&'a Surface<'a>>,
    pub clear: Option<[f32; 4]>,
    pub depth: Option<&'a Surface<'a>>,
    pub depth_format: Option<Format>,
    pub store: bool,
}

impl<'a> Target<'a> {
    fn clear(color: &'a Surface<'a>, clear: [f32; 4]) -> Self {
        Self {
            color: Some(color),
            clear: Some(clear),
            depth: None,
            depth_format: None,
            store: false,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Index<'a> {
    pub buffer: &'a Buffer<'a>,
    pub bytes: u32,
    pub wide: bool,
    pub base: i32,
    pub ccw: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Depth {
    pub write: bool,
    pub always: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Stencil {
    pub replace: bool,
    pub reference: u8,
}

#[derive(Clone, Copy)]
pub(crate) struct Draw<'a> {
    pub pipe: &'a Pipeline<'a>,
    pub vertices: &'a Buffer<'a>,
    pub stride: u32,
    pub offset: u32,
    pub size: [u32; 2],
    pub first: u32,
    pub count: u32,
    pub texture: Option<&'a Surface<'a>>,
    pub linear: bool,
    pub uniform: Option<&'a Buffer<'a>>,
    pub index: Option<Index<'a>>,
    pub depth: Option<Depth>,
    pub stencil: Option<Stencil>,
}

impl<'a> Draw<'a> {
    fn quad(pipe: &'a Pipeline<'a>, vertices: &'a Buffer<'a>, size: [u32; 2]) -> Self {
        Self {
            pipe,
            vertices,
            size,
            stride: 16,
            offset: 8,
            first: 0,
            count: 6,
            texture: None,
            linear: false,
            uniform: None,
            index: None,
            depth: None,
            stencil: None,
        }
    }
}

#[derive(Default)]
struct Comparison {
    checked: u32,
    wrong: u32,
    worst: u32,
}

impl Comparison {
    fn pixel(&mut self, label: &str, x: u32, y: u32, got: u32, expected: u32, tolerance: u32) {
        self.checked += 1;
        let diff = crate::channel_difference(got, expected);
        self.worst = self.worst.max(diff);
        if diff > tolerance {
            if self.wrong < 6 {
                println!(
                    "         mismatch {label} ({x:4},{y:4}): got 0x{got:08x} expected 0x{expected:08x}"
                );
            }
            self.wrong += 1;
        }
    }
}

fn samples(frame: &Surface<'_>) {
    let [w, h] = FRAME;
    let [x, y] = ORIGIN;
    let [tw, th] = TEXTURE;
    print!("         samples:");
    for (x, y) in [
        (0, 0),
        (w - 1, 0),
        (0, h - 1),
        (w - 1, h - 1),
        (x, y),
        (x + tw - 1, y),
        (x, y + th - 1),
        (x + 100, y + 37),
    ] {
        print!(" ({x},{y})=0x{:08x}", frame.word((y * w + x) as usize));
    }
    println!();
}

fn binning_report(job: &Job<'_>) {
    for (state, name) in [(false, "tile alloc"), (true, "tile state")] {
        let Some((offset, bytes, word)) = job.tiles(state) else {
            continue;
        };
        let len = bytes as usize / 4;
        let mut first = len;
        let mut nonzero = 0;
        for i in 0..len {
            if word(i) != 0 {
                nonzero += 1;
                first = first.min(i);
            }
        }
        print!(
            "         diag {name:<10} BO 0x{offset:08x}, {bytes} bytes: {nonzero} non-zero words"
        );
        if nonzero != 0 {
            print!(", from +0x{:x}:", first * 4);
            for i in first..(first + 12).min(len) {
                print!(" {:08x}", word(i));
            }
        }
        println!();
    }
}

// tests/graphics/test_air2nir.c writes the optional MFAP file. Only its
// envelope is portable. Mesa must deserialize its own trusted NIR payloads.
pub(crate) fn read_air(path: &CStr) -> Option<Vec<u8>> {
    let mut file = File::open(OsStr::from_bytes(path.to_bytes())).ok()?;
    let size = usize::try_from(file.seek(SeekFrom::End(0)).ok()?).ok()?;
    if size <= 20 {
        return None;
    }
    file.rewind().ok()?;
    let mut data = Vec::new();
    data.try_reserve_exact(size).ok()?;
    data.resize(size, 0);
    file.read_exact(&mut data).ok()?;
    Some(data)
}

pub(crate) fn air_stages(data: &[u8]) -> Option<([u8; 2], &[u8], &[u8])> {
    if !data.starts_with(b"MFAP\x01\0\0\0") {
        return None;
    }
    let vertex_size = u32::from_le_bytes(data.get(12..16)?.try_into().ok()?) as usize;
    let fragment_size = u32::from_le_bytes(data.get(16..20)?.try_into().ok()?) as usize;
    let (vertex, rest) = data[20..].split_at_checked(vertex_size)?;
    Some(([data[8], data[9]], vertex, rest.get(..fragment_size)?))
}

pub(crate) fn announce_air(path: &CStr) {
    let [x, y] = ORIGIN;
    let [w, h] = TEXTURE;
    print!("\n[7/7] AIR  SkyLight SimpleVertex + SimpleTextureFragment (from ");
    let _ = std::io::stdout().write_all(path.to_bytes());
    println!("), {w}x{h} quad at ({x},{y}), linear filtering, mvp in buffer(1)");
}
