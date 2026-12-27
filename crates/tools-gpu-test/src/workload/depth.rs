//! Transient depth, indexed culling, persistent D24S8 and shadow sampling.

use super::*;
use crate::ffi::Shader;

const SIDE: u32 = 256;
const SIZE: [u32; 2] = [SIDE, SIDE];
const RED: [f32; 3] = [1., 0., 0.];
const GREEN: [f32; 3] = [0., 1., 0.];
const BLUE: [f32; 3] = [0., 0., 1.];
const WRITE_DEPTH: Depth = Depth {
    write: true,
    always: false,
};
type Vertex = [f32; 7];

pub(super) fn run(gpu: &Device) -> Result<u32, ()> {
    let mut frame = gpu.raster(c"fb3d", SIDE, SIDE)?;
    let Some(pipe) = gpu.pipeline(Shader::Color) else {
        println!("FAIL     WAVE7A: 3D pipeline compile failed");
        return Ok(1);
    };
    let mut failures = depth(gpu, &mut frame, &pipe)?;
    failures += indexed(gpu, &mut frame, &pipe)?;
    failures += multipass(gpu, &mut frame, &pipe)?;
    failures += shadow(gpu, &mut frame)?;
    Ok(failures)
}

fn corners(
    [x0, y0, x1, y1]: [u32; 4],
    [top, bottom]: [f32; 2],
    [r, g, b]: [f32; 3],
) -> [Vertex; 4] {
    let vertex = |x, y, z| {
        [
            2. * x as f32 / SIDE as f32 - 1.,
            1. - 2. * y as f32 / SIDE as f32,
            z,
            r,
            g,
            b,
            1.,
        ]
    };
    [
        vertex(x0, y0, top),
        vertex(x1, y0, top),
        vertex(x1, y1, bottom),
        vertex(x0, y1, bottom),
    ]
}

fn quad(rect: [u32; 4], z: [f32; 2], color: [f32; 3]) -> [Vertex; 6] {
    let [a, b, c, d] = corners(rect, z, color);
    [a, b, d, b, c, d]
}

fn vertices<'a, const N: usize>(
    gpu: &'a Device,
    name: &CStr,
    shapes: &[[Vertex; N]],
) -> Result<Buffer<'a>, ()> {
    let values = shapes.as_flattened().as_flattened();
    let mut buffer = gpu.buffer(name, values.len())?;
    buffer.floats(values);
    Ok(buffer)
}

fn draw<'a>(pipe: &'a Pipeline<'a>, vertices: &'a Buffer<'a>, count: u32) -> Draw<'a> {
    Draw {
        stride: 28,
        offset: 12,
        count,
        ..Draw::quad(pipe, vertices, SIZE)
    }
}

struct Check {
    name: &'static str,
    label: &'static str,
    summary: &'static str,
    tolerance: u32,
}

impl Check {
    fn run(
        &self,
        gpu: &Device,
        frame: &Surface<'_>,
        passes: &[(&'static CStr, Option<&Job<'_>>)],
        expected: impl Fn(u32, u32) -> Option<u32>,
    ) -> u32 {
        // Both jobs must validate before either is allowed to reach the GPU.
        if passes.iter().any(|(_, job)| job.is_none()) {
            println!("FAIL     {}: encode/validate failed", self.name);
            return 1;
        }
        let ok = passes.iter().all(|(phase, job)| job.unwrap().submit(phase));
        if gpu.offline {
            return 0;
        }
        if !ok {
            println!("FAIL     {}: submit failed", self.name);
            return 1;
        }
        let mut cmp = Comparison::default();
        for y in 0..SIDE {
            for x in 0..SIDE {
                if let Some(want) = expected(x, y) {
                    cmp.pixel(
                        self.label,
                        x,
                        y,
                        frame.word((y * SIDE + x) as usize),
                        want,
                        self.tolerance,
                    );
                }
            }
        }
        print!(
            "         {}: {} of {} pixels ",
            self.summary, cmp.wrong, cmp.checked
        );
        if self.tolerance == 0 {
            println!("wrong");
        } else {
            println!("off by >1 (max diff {})", cmp.worst);
        }
        println!("{}     {}", status(cmp.wrong), self.name);
        u32::from(cmp.wrong != 0)
    }
}

fn depth(gpu: &Device, frame: &mut Surface<'_>, pipe: &Pipeline<'_>) -> Result<u32, ()> {
    println!(
        "\n[8/11] DEPTH3D 256x256 transient D32F: near green (z=0.25) drawn before far red (z=0.75) + sloped blue (z=0..1)"
    );
    let vb = vertices(
        gpu,
        c"depth3d_vb",
        &[
            quad([64, 64, 192, 192], [0.25; 2], GREEN),
            quad([128, 64, 256, 192], [0.75; 2], RED),
            quad([96, 64, 224, 192], [0., 1.], BLUE),
        ],
    )?;
    frame.words_mut().fill(UNWRITTEN);
    let target = Target {
        depth_format: Some(Format::Depth),
        ..Target::clear(frame, BLACK)
    };
    let draw = Draw {
        depth: Some(WRITE_DEPTH),
        ..draw(pipe, &vb, 18)
    };
    let job = gpu.encode(c"w7a_depth3d", target, &[draw]);
    let check = Check {
        name: "DEPTH3D",
        label: "depth3d",
        summary: "depth3d",
        tolerance: 0,
    };
    Ok(
        check.run(gpu, frame, &[(c"DEPTH3D", job.as_ref())], |x, y| {
            // Preserve the one-pixel exclusion either side of both slope crossings.
            if matches!(y, 95 | 96 | 159 | 160) && (96..224).contains(&x) {
                return None;
            }
            if !(64..192).contains(&y) {
                return Some(0xff000000);
            }
            let (z, color) = match x {
                64..192 => (0.25, 0xff00ff00),
                192..256 => (0.75, 0xffff0000),
                _ => (1., 0xff000000),
            };
            let slope = (y as f32 + 0.5 - 64.) / 128.;
            Some(if (96..224).contains(&x) && slope < z {
                0xff0000ff
            } else {
                color
            })
        }),
    )
}

fn indexed(gpu: &Device, frame: &mut Surface<'_>, pipe: &Pipeline<'_>) -> Result<u32, ()> {
    println!(
        "\n[9/11] INDEXED_CULL 256x256: u16+u32 INDEXED_PRIM_LIST, base_vertex, CW & CCW backface cull"
    );
    let vb = vertices(
        gpu,
        c"idx_vb",
        &[
            corners([32, 32, 128, 128], [0.5; 2], RED),
            corners([144, 32, 240, 128], [0.5; 2], GREEN),
            corners([144, 144, 240, 240], [0.5; 2], BLUE),
        ],
    )?;
    let mut small = gpu.buffer(c"idx_u16", 1024)?;
    let mut wide = gpu.buffer(c"idx_u32", 1024)?;
    // The first two red triangles are clockwise. Cull the green pair.
    let indices: [u16; 12] = [0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6];
    for (dst, pair) in small.words_mut().iter_mut().zip(indices.as_chunks::<2>().0) {
        *dst = u32::from(pair[0]) | (u32::from(pair[1]) << 16);
    }
    wide.words_mut()[..6].copy_from_slice(&[0, 2, 1, 0, 3, 2]);
    frame.words_mut().fill(UNWRITTEN);
    let first = Index {
        buffer: &small,
        bytes: 24,
        wide: false,
        base: 0,
        ccw: false,
    };
    let second = Index {
        buffer: &wide,
        bytes: 24,
        wide: true,
        base: 8,
        ccw: true,
    };
    let jobs = [
        Draw {
            index: Some(first),
            ..draw(pipe, &vb, 12)
        },
        Draw {
            index: Some(second),
            ..draw(pipe, &vb, 6)
        },
    ];
    let job = gpu.encode(c"w7a_indexed", Target::clear(frame, BLACK), &jobs);
    let check = Check {
        name: "INDEXED_CULL",
        label: "indexed",
        summary: "indexed_cull",
        tolerance: 0,
    };
    Ok(
        check.run(gpu, frame, &[(c"INDEXED_CULL", job.as_ref())], |x, y| {
            Some(match (x, y) {
                (32..128, 32..128) => 0xffff0000,
                (144..240, 144..240) => 0xff0000ff,
                _ => 0xff000000,
            })
        }),
    )
}

fn multipass(gpu: &Device, frame: &mut Surface<'_>, pipe: &Pipeline<'_>) -> Result<u32, ()> {
    println!(
        "\n[10/11] MULTIPASS_ZS 256x256: persistent UIF D24S8 store -> reload + STENCIL_CFG mask"
    );
    let zs = gpu.tiled(c"zs_d24s8", Format::DepthStencil)?;
    let vb1 = vertices(gpu, c"mpzs_vb1", &[quad([32, 32, 160, 160], [0.3; 2], RED)])?;
    let vb2 = vertices(
        gpu,
        c"mpzs_vb2",
        &[
            quad([0, 0, 256, 256], [0.6; 2], BLUE),
            quad([96, 96, 224, 224], [0.1; 2], [1., 1., 0.]),
        ],
    )?;
    frame.words_mut().fill(UNWRITTEN);
    let blocker = Draw {
        depth: Some(WRITE_DEPTH),
        stencil: Some(Stencil {
            replace: true,
            reference: 0x55,
        }),
        ..draw(pipe, &vb1, 6)
    };
    let target = Target {
        depth: Some(&zs),
        depth_format: Some(Format::DepthStencil),
        store: true,
        ..Target::clear(frame, BLACK)
    };
    let first = gpu.encode(c"w7a_mpzs1", target, &[blocker]);
    let blue = Draw {
        depth: Some(Depth {
            write: false,
            always: false,
        }),
        ..draw(pipe, &vb2, 6)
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
    let reload = Target {
        color: Some(frame),
        clear: None,
        depth: Some(&zs),
        depth_format: Some(Format::DepthStencil),
        store: false,
    };
    let second = gpu.encode(c"w7a_mpzs2", reload, &[blue, yellow]);
    let check = Check {
        name: "MULTIPASS_ZS",
        label: "mpzs",
        summary: "multipass_zs",
        tolerance: 0,
    };
    let passes = [
        (c"MULTIPASS_ZS_1", first.as_ref()),
        (c"MULTIPASS_ZS_2", second.as_ref()),
    ];
    Ok(check.run(gpu, frame, &passes, |x, y| {
        Some(match (x, y) {
            (96..160, 96..160) => 0xffffff00,
            (32..160, 32..160) => 0xffff0000,
            _ => 0xff0000ff,
        })
    }))
}

fn shadow(gpu: &Device, frame: &mut Surface<'_>) -> Result<u32, ()> {
    println!(
        "\n[11/11] DEPTH_ONLY_SHADOW 256x256: depth-only UIF D32F pass -> TMU DEPTH_COMP32F sample"
    );
    let pipelines = gpu
        .pipeline(Shader::Depth)
        .and_then(|p| Some((p, gpu.pipeline(Shader::SampleDepth)?)));
    let Some((shadow, sample)) = pipelines else {
        println!("FAIL     DEPTH_ONLY_SHADOW: pipeline compile failed");
        return Ok(1);
    };
    let depth = gpu.tiled(c"shadow_d32f", Format::Depth)?;
    let vb = vertices(
        gpu,
        c"shadow_vb",
        &[quad([64, 64, 192, 192], [0.25; 2], [1.; 3])],
    )?;
    let mut fullscreen = gpu.buffer(c"fsq_vb", 6 * 4)?;
    fullscreen.floats(quads::quad(-1., 1., 1., -1.).as_flattened());
    frame.words_mut().fill(UNWRITTEN);
    let target = Target {
        color: None,
        clear: None,
        depth: Some(&depth),
        depth_format: Some(Format::Depth),
        store: true,
    };
    let cast = Draw {
        depth: Some(WRITE_DEPTH),
        ..draw(&shadow, &vb, 6)
    };
    let first = gpu.encode(c"w7a_shadow1", target, &[cast]);
    let read = Draw {
        texture: Some(&depth),
        ..Draw::quad(&sample, &fullscreen, SIZE)
    };
    let second = gpu.encode(c"w7a_shadow2", Target::clear(frame, BLACK), &[read]);
    let check = Check {
        name: "DEPTH_ONLY_SHADOW",
        label: "shadow",
        summary: "depth_only_shadow",
        tolerance: 1,
    };
    let passes = [
        (c"SHADOW_1", first.as_ref()),
        (c"SHADOW_2", second.as_ref()),
    ];
    Ok(check.run(gpu, frame, &passes, |x, y| {
        Some(if (64..192).contains(&x) && (64..192).contains(&y) {
            0xff404040
        } else {
            0xffffffff
        })
    }))
}
