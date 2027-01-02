//! Offline half of the standalone GPU comparison from tools/graphics/gpu_test/gpu_test.c.
//! Preserve live buffers, draw order, file names and stdout bytes across both launchers.
#![forbid(unsafe_code)]

mod compute;
mod depth;

use crate::cli::Options;
use crate::ffi::{self, Buffer, Device, Format, Pipeline, Shader, Surface};
use pectin_graphics_v3d::diagnostic::Draw;
use std::ffi::{CStr, OsStr};
use std::fs::{self, DirBuilder};
use std::io::Write;
use std::os::unix::{ffi::OsStrExt, fs::DirBuilderExt};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
pub(crate) const TEXTURE: [u32; 2] = [256, 256];
const CLEAR: [f32; 4] = [0.10, 0.20, 0.40, 1.0];

pub(crate) struct Target<'a> {
    pub color: Option<&'a Surface<'a>>,
    pub clear: Option<[f32; 4]>,
    pub depth: Option<&'a Surface<'a>>,
    pub depth_format: Option<Format>,
    pub store: bool,
}

fn target<'a>(frame: &'a Surface<'a>, clear: [f32; 4]) -> Target<'a> {
    Target {
        color: Some(frame),
        clear: Some(clear),
        depth: None,
        depth_format: None,
        store: false,
    }
}

pub(crate) fn start(options: &Options<'_>) {
    if let Some(dir) = options.dump {
        let _ = DirBuilder::new()
            .mode(0o755)
            .create(OsStr::from_bytes(dir.to_bytes()));
    }
    println!("pectin-gpu-test: V3D rendering test (OFFLINE: encode + validate only)");
}

pub(crate) fn finish(_: bool, failures: u32) -> i32 {
    let errors = if failures == 0 { "" } else { " WITH ERRORS" };
    println!("\nOFFLINE: all jobs encoded and validated{errors}; nothing was executed");
    i32::from(failures != 0)
}

fn render(
    gpu: &Device,
    framebuffer: &mut Surface<'_>,
    name: &CStr,
    phase: &'static CStr,
    draws: &[Draw<'_>],
) -> u32 {
    framebuffer.words_mut().fill(0xdeadbeef);
    if let Some(job) = gpu.encode(name, target(framebuffer, CLEAR), draws) {
        job.submit(phase);
        0
    } else {
        println!(
            "FAIL     {}: encoding/validation failed, not submitted",
            phase.to_string_lossy()
        );
        1
    }
}

fn upload(gpu: &Device, linear: &mut Surface<'_>, tiled: &mut Surface<'_>) -> u32 {
    for (index, pixel) in linear.words_mut().iter_mut().enumerate() {
        let x = (index % 256) as u32;
        let y = (index / 256) as u32;
        *pixel = 0xff000000 | ((x ^ y) << 16) | (y << 8) | x;
    }
    let result = gpu.transfer(linear, tiled);
    if result.is_none() {
        println!("FAIL     TFU: encoding failed");
    }
    if result != Some(true) {
        println!("         (job 3 uses a CPU-tiled texture instead)");
        ffi::tile(tiled, linear.words_mut(), true);
    }
    u32::from(result.is_none())
}

fn quad<'a>(pipe: &'a Pipeline<'a>, vertices: &'a Buffer<'a>) -> Draw<'a> {
    Draw {
        pipe,
        vertices,
        stride: 16,
        offset: 8,
        size: [WIDTH, HEIGHT],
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

fn corners(x0: f32, x1: f32, y0: f32, y1: f32) -> [[f32; 4]; 6] {
    [
        [x0, y0, 0., 0.],
        [x1, y0, 1., 0.],
        [x0, y1, 0., 1.],
        [x1, y0, 1., 0.],
        [x1, y1, 1., 1.],
        [x0, y1, 0., 1.],
    ]
}

pub(crate) fn run(gpu: &Device) -> Result<u32, ()> {
    let mut fb = gpu
        .raster(c"offscreen_rt", WIDTH, HEIGHT)
        .inspect_err(|_| {
            println!("FAIL     cannot allocate the 1920x1080 offscreen render target");
        })?;
    let [r, g, b, a] = CLEAR.map(|v| ffi::lrintf(v * 255.) as u32);
    let word = (a << 24) | (r << 16) | (g << 8) | b;
    println!("\n[1/7] CLEAR 1920x1080 BGRA8 raster, colour (0.10 0.20 0.40 1.00) -> 0x{word:08x}");
    let mut failures = render(gpu, &mut fb, c"clear", c"CLEAR", &[]);
    println!("\n[2/7] TFU 256x256 BGRA8 raster -> UIF");
    let (Ok(mut linear), Ok(mut tiled)) = (
        gpu.raster(c"tex_linear", 256, 256),
        gpu.tiled(c"tex_uif", Format::Bgra),
    ) else {
        println!("FAIL     cannot allocate texture BOs");
        return Err(());
    };
    failures += upload(gpu, &mut linear, &mut tiled);

    println!("\n[3/7] QUAD clear + 256x256 textured quad at (832,412), nearest filtering");
    let Some(pipe) = gpu.pipeline(Shader::Quad) else {
        println!("FAIL     QUAD: shader compile failed");
        return Err(());
    };
    let [cs, vs, fs] = pipe.counts;
    println!("         shaders: cs {cs}, vs {vs}, fs {fs} QPU instructions");
    let mut vb = gpu.buffer(c"vertices", 24)?;
    let verts = corners(
        2. * 832. / 1920. - 1.,
        2. * 1088. / 1920. - 1.,
        1. - 2. * 412. / 1080.,
        1. - 2. * 668. / 1080.,
    );
    vb.floats(verts.as_flattened());
    let mut draw = quad(&pipe, &vb);
    draw.texture = Some(&tiled);
    failures += render(gpu, &mut fb, c"quad", c"QUAD", &[draw]);

    let variants = [
        (
            Shader::Flat,
            c"FLAT",
            c"v4_FLAT",
            "constant magenta, no varyings, no texture",
        ),
        (
            Shader::Uv,
            c"UV",
            c"v5_UV",
            "colour = (u, v, 0, 1) from varyings, no texture",
        ),
        (
            Shader::Texc,
            c"TEXC",
            c"v6_TEXC",
            "texture sampled at (0.5, 0.5), no varyings",
        ),
    ];
    for (i, (shader, phase, file, description)) in variants.into_iter().enumerate() {
        let label = phase.to_string_lossy();
        println!(
            "\n[{}/7] {label} clear + 256x256 quad at (832,412): {description}",
            4 + i
        );
        let Some(variant) = gpu.pipeline(shader) else {
            println!("FAIL     {label}: shader compile failed");
            failures += 1;
            continue;
        };
        let mut d = quad(&variant, &vb);
        if shader == Shader::Texc {
            d.texture = Some(&tiled);
        }
        failures += render(gpu, &mut fb, file, phase, &[d]);
    }
    failures += air(gpu, &mut fb, &tiled)?;
    failures += depth::run(gpu)?;
    failures += compute::run(gpu)?;
    drop(pipe);
    Ok(failures)
}

pub(crate) fn read_air(path: &CStr) -> Option<Vec<u8>> {
    let bytes = fs::read(OsStr::from_bytes(path.to_bytes())).ok()?;
    (bytes.len() > 20).then_some(bytes)
}

pub(crate) fn air_stages(bytes: &[u8]) -> Option<([u8; 2], &[u8], &[u8])> {
    let header = bytes.get(..20)?;
    let word = |i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap()) as usize;
    if &header[..4] != b"MFAP" || word(4) != 1 {
        return None;
    }
    let end_vertex = 20 + word(12);
    let end_fragment = end_vertex + word(16);
    Some((
        [header[8], header[9]],
        bytes.get(20..end_vertex)?,
        bytes.get(end_vertex..end_fragment)?,
    ))
}

pub(crate) fn announce_air(path: &CStr) {
    print!("\n[7/7] AIR  SkyLight SimpleVertex + SimpleTextureFragment (from ");
    let _ = std::io::stdout().write_all(path.to_bytes());
    println!("), 256x256 quad at (832,412), linear filtering, mvp in buffer(1)");
}

fn air(gpu: &Device, fb: &mut Surface<'_>, tiled: &Surface<'_>) -> Result<u32, ()> {
    let pipe = match gpu.air_pipeline() {
        None => {
            print!("\n[7/7] AIR  skipped: ");
            let _ = std::io::stdout().write_all(gpu.air_path().to_bytes());
            println!(" not found or not readable (see --air)");
            return Ok(0);
        }
        Some(Err(())) => {
            println!("FAIL     AIR: shader compile failed");
            return Ok(1);
        }
        Some(Ok(pipe)) => pipe,
    };
    let mut vb = gpu.buffer(c"air_vertices", 24)?;
    let mut ubo = gpu.buffer(c"air_mvp", 1024)?;
    vb.floats(corners(832., 1088., 412., 668.).as_flattened());
    ubo.floats(&[
        2. / 1920.,
        0.,
        0.,
        0.,
        0.,
        -2. / 1080.,
        0.,
        0.,
        0.,
        0.,
        1.,
        0.,
        -1.,
        1.,
        0.,
        1.,
    ]);
    let mut draw = quad(&pipe, &vb);
    draw.texture = Some(tiled);
    draw.linear = true;
    draw.uniform = Some(&ubo);
    Ok(render(gpu, fb, c"air", c"AIR", &[draw]))
}
