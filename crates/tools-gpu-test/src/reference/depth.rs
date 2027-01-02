//! Wave 7A draw descriptors from the offline C reference.

use super::{Device, Draw, Format, Pipeline, Shader, Surface, Target, corners, quad, target};
use crate::ffi::{Buffer, Job};
use core::ffi::CStr;
use pectin_graphics_v3d::diagnostic::{Depth, Index, Stencil};

const CLEAR: [f32; 4] = [0., 0., 0., 1.];
const WRITE: Depth = Depth {
    write: true,
    always: false,
};
type Vertex = [f32; 7];

fn vertex(x: f32, y: f32, z: f32, [r, g, b]: [f32; 3]) -> Vertex {
    [2. * x / 256. - 1., 1. - 2. * y / 256., z, r, g, b, 1.]
}

fn rectangle([l, t, r, b]: [f32; 4], [zt, zb]: [f32; 2], rgb: [f32; 3]) -> [Vertex; 6] {
    let top_left = vertex(l, t, zt, rgb);
    let top_right = vertex(r, t, zt, rgb);
    let bottom_left = vertex(l, b, zb, rgb);
    let bottom_right = vertex(r, b, zb, rgb);
    [
        top_left,
        top_right,
        bottom_left,
        top_right,
        bottom_right,
        bottom_left,
    ]
}

fn buffer<'a>(gpu: &'a Device, name: &CStr, vertices: &[Vertex]) -> Result<Buffer<'a>, ()> {
    let data = vertices.as_flattened();
    let mut out = gpu.buffer(name, data.len())?;
    out.floats(data);
    Ok(out)
}

fn draw<'a>(pipe: &'a Pipeline<'a>, vertices: &'a Buffer<'a>) -> Draw<'a> {
    Draw {
        stride: 28,
        offset: 12,
        size: [256, 256],
        ..quad(pipe, vertices)
    }
}

pub(super) fn run(gpu: &Device) -> Result<u32, ()> {
    let mut fb = gpu.raster(c"fb3d", 256, 256)?;
    let Some(pipe) = gpu.pipeline(Shader::Color) else {
        println!("FAIL     WAVE7A: 3D pipeline compile failed");
        return Ok(1);
    };
    let mut failures = transient(gpu, &pipe, &mut fb)?;
    failures += indexed(gpu, &pipe, &mut fb)?;
    failures += stencil(gpu, &pipe, &mut fb)?;
    failures += shadow(gpu, &mut fb)?;
    Ok(failures)
}

fn transient(gpu: &Device, pipe: &Pipeline<'_>, fb: &mut Surface<'_>) -> Result<u32, ()> {
    println!(
        "\n[8/11] DEPTH3D 256x256 transient D32F: near green (z=0.25) drawn before far red (z=0.75) + sloped blue (z=0..1)"
    );
    let vertices = [
        rectangle([64., 64., 192., 192.], [0.25; 2], [0., 1., 0.]),
        rectangle([128., 64., 256., 192.], [0.75; 2], [1., 0., 0.]),
        rectangle([96., 64., 224., 192.], [0., 1.], [0., 0., 1.]),
    ];
    let vb = buffer(gpu, c"depth3d_vb", vertices.as_flattened())?;
    fb.words_mut().fill(0xdeadbeef);
    let d = Draw {
        count: 18,
        depth: Some(WRITE),
        ..draw(pipe, &vb)
    };
    let output = Target {
        depth_format: Some(Format::Depth),
        ..target(fb, CLEAR)
    };
    let Some(job) = gpu.encode(c"w7a_depth3d", output, &[d]) else {
        println!("FAIL     DEPTH3D: encode/validate failed");
        return Ok(1);
    };
    job.submit(c"DEPTH3D");
    Ok(0)
}

fn indexed(gpu: &Device, pipe: &Pipeline<'_>, fb: &mut Surface<'_>) -> Result<u32, ()> {
    println!(
        "\n[9/11] INDEXED_CULL 256x256: u16+u32 INDEXED_PRIM_LIST, base_vertex, CW & CCW backface cull"
    );
    let vertices = [
        (32., 32., [1., 0., 0.]),
        (144., 32., [0., 1., 0.]),
        (144., 144., [0., 0., 1.]),
    ]
    .map(|(x, y, rgb)| {
        [
            vertex(x, y, 0.5, rgb),
            vertex(x + 96., y, 0.5, rgb),
            vertex(x + 96., y + 96., 0.5, rgb),
            vertex(x, y + 96., 0.5, rgb),
        ]
    });
    let vb = buffer(gpu, c"idx_vb", vertices.as_flattened())?;
    let mut small = gpu.buffer(c"idx_u16", 1024)?;
    let mut wide = gpu.buffer(c"idx_u32", 1024)?;
    // Twelve u16 indices in the device's little-endian order.
    small.words_mut()[..6].copy_from_slice(&[
        1 << 16,
        2,
        2 | (3 << 16),
        4 | (6 << 16),
        5 | (4 << 16),
        7 | (6 << 16),
    ]);
    wide.words_mut()[..6].copy_from_slice(&[0, 2, 1, 0, 3, 2]);
    fb.words_mut().fill(0xdeadbeef);
    let first = Draw {
        count: 12,
        index: Some(Index {
            buffer: &small,
            bytes: 24,
            wide: false,
            base: 0,
            ccw: false,
        }),
        ..draw(pipe, &vb)
    };
    let second = Draw {
        count: 6,
        index: Some(Index {
            buffer: &wide,
            bytes: 24,
            wide: true,
            base: 8,
            ccw: true,
        }),
        ..first
    };
    let Some(job) = gpu.encode(c"w7a_indexed", target(fb, CLEAR), &[first, second]) else {
        println!("FAIL     INDEXED_CULL: encode/validate failed");
        return Ok(1);
    };
    job.submit(c"INDEXED_CULL");
    Ok(0)
}

fn submit_pair(
    a: Option<Job<'_>>,
    b: Option<Job<'_>>,
    first: &'static CStr,
    second: &'static CStr,
    label: &str,
) -> u32 {
    // The original builds and validates both jobs before submitting either.
    let (Some(one), Some(two)) = (a, b) else {
        println!("FAIL     {label}: encode/validate failed");
        return 1;
    };
    if one.submit(first) {
        two.submit(second);
    }
    0
}

fn stencil(gpu: &Device, pipe: &Pipeline<'_>, fb: &mut Surface<'_>) -> Result<u32, ()> {
    println!(
        "\n[10/11] MULTIPASS_ZS 256x256: persistent UIF D24S8 store -> reload + STENCIL_CFG mask"
    );
    let zs = gpu.tiled(c"zs_d24s8", Format::DepthStencil)?;
    let red = rectangle([32., 32., 160., 160.], [0.3; 2], [1., 0., 0.]);
    let colors = [
        rectangle([0., 0., 256., 256.], [0.6; 2], [0., 0., 1.]),
        rectangle([96., 96., 224., 224.], [0.1; 2], [1., 1., 0.]),
    ];
    let vb1 = buffer(gpu, c"mpzs_vb1", &red)?;
    let vb2 = buffer(gpu, c"mpzs_vb2", colors.as_flattened())?;
    fb.words_mut().fill(0xdeadbeef);
    let first = Target {
        depth: Some(&zs),
        depth_format: Some(Format::DepthStencil),
        store: true,
        ..target(fb, CLEAR)
    };
    let second = Target {
        clear: None,
        store: false,
        ..first
    };
    let blocker = Draw {
        depth: Some(WRITE),
        stencil: Some(Stencil {
            replace: true,
            reference: 0x55,
        }),
        ..draw(pipe, &vb1)
    };
    let blue = Draw {
        depth: Some(Depth {
            write: false,
            always: false,
        }),
        ..draw(pipe, &vb2)
    };
    let yellow = Draw {
        first: 6,
        depth: Some(Depth {
            write: false,
            always: true,
        }),
        stencil: Some(Stencil {
            replace: false,
            reference: 0x55,
        }),
        ..blue
    };
    let job1 = gpu.encode(c"w7a_mpzs1", first, &[blocker]);
    let job2 = gpu.encode(c"w7a_mpzs2", second, &[blue, yellow]);
    Ok(submit_pair(
        job1,
        job2,
        c"MULTIPASS_ZS_1",
        c"MULTIPASS_ZS_2",
        "MULTIPASS_ZS",
    ))
}

fn shadow(gpu: &Device, fb: &mut Surface<'_>) -> Result<u32, ()> {
    println!(
        "\n[11/11] DEPTH_ONLY_SHADOW 256x256: depth-only UIF D32F pass -> TMU DEPTH_COMP32F sample"
    );
    let pipes = gpu
        .pipeline(Shader::Depth)
        .and_then(|z| Some((z, gpu.pipeline(Shader::SampleDepth)?)));
    let Some((depth, sample)) = pipes else {
        println!("FAIL     DEPTH_ONLY_SHADOW: pipeline compile failed");
        return Ok(1);
    };
    let surface = gpu.tiled(c"shadow_d32f", Format::Depth)?;
    let blocker = rectangle([64., 64., 192., 192.], [0.25; 2], [1.; 3]);
    let vb = buffer(gpu, c"shadow_vb", &blocker)?;
    let mut screen = gpu.buffer(c"fsq_vb", 24)?;
    screen.floats(corners(-1., 1., 1., -1.).as_flattened());
    fb.words_mut().fill(0xdeadbeef);
    let first = Target {
        color: None,
        clear: None,
        depth: Some(&surface),
        depth_format: Some(Format::Depth),
        store: true,
    };
    let d = Draw {
        depth: Some(WRITE),
        ..draw(&depth, &vb)
    };
    let a = gpu.encode(c"w7a_shadow1", first, &[d]);
    let read = Draw {
        size: [256, 256],
        texture: Some(&surface),
        ..quad(&sample, &screen)
    };
    let b = gpu.encode(c"w7a_shadow2", target(fb, CLEAR), &[read]);
    Ok(submit_pair(
        a,
        b,
        c"SHADOW_1",
        c"SHADOW_2",
        "DEPTH_ONLY_SHADOW",
    ))
}
