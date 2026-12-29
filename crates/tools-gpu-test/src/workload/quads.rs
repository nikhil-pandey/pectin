//! Clear, raster-to-UIF transfer, textured quad, isolation variants and AIR.

use super::*;
use crate::ffi::{Shader, lrintf, tile};
use crate::texel;

fn clear_word() -> u32 {
    let [r, g, b, a] = CLEAR.map(|v| lrintf(v * 255.0) as u32);
    (a << 24) | (r << 16) | (g << 8) | b
}

pub(super) fn clear(gpu: &Device, target: &mut Surface<'_>) -> u32 {
    let [w, h] = FRAME;
    let [r, g, b, a] = CLEAR;
    let expected = clear_word();
    target.words_mut().fill(UNWRITTEN);
    println!(
        "\n[1/7] CLEAR {w}x{h} BGRA8 raster, colour ({r:.2} {g:.2} {b:.2} {a:.2}) -> 0x{expected:08x}"
    );
    let Some(job) = gpu.encode(c"clear", Target::clear(target, CLEAR), &[]) else {
        println!("FAIL     CLEAR: encoding/validation failed, not submitted");
        return 1;
    };
    let ok = job.submit(c"CLEAR");
    if gpu.offline {
        return 0;
    }
    if !ok {
        println!("FAIL     CLEAR: submit failed");
        return 1;
    }
    let mut cmp = Comparison::default();
    for y in 0..h {
        for x in 0..w {
            cmp.pixel(
                "clear",
                x,
                y,
                target.word((y * w + x) as usize),
                expected,
                0,
            );
        }
    }
    samples(target);
    println!(
        "{}     CLEAR: {} of {} pixels wrong",
        status(cmp.wrong),
        cmp.wrong,
        cmp.checked
    );
    u32::from(cmp.wrong != 0)
}

pub(super) fn transfer(gpu: &Device, linear: &mut Surface<'_>, tiled: &mut Surface<'_>) -> u32 {
    let [w, h] = TEXTURE;
    let pixels = linear.words_mut();
    for y in 0..h {
        for x in 0..w {
            pixels[(y * w + x) as usize] = texel(x, y);
        }
    }
    let failed = match gpu.transfer(linear, tiled) {
        None => {
            println!("FAIL     TFU: encoding failed");
            true
        }
        Some(true) if gpu.offline => return 0,
        Some(false) if gpu.offline => false,
        Some(false) => {
            println!(
                "FAIL     TFU: submit failed (kernel 0x{:x}; see UART log for \"TFU FAIL\")",
                gpu.last_error()
            );
            true
        }
        Some(true) => {
            let mut back = vec![0; (w * h) as usize];
            tile(tiled, &mut back, false);
            let mut cmp = Comparison::default();
            for y in 0..h {
                for x in 0..w {
                    cmp.pixel("tfu", x, y, back[(y * w + x) as usize], texel(x, y), 0);
                }
            }
            println!(
                "         kernel {} us; samples: (0,0)=0x{:08x} (255,0)=0x{:08x} (0,255)=0x{:08x} (100,37)=0x{:08x}",
                gpu.kernel_us(),
                back[0],
                back[255],
                back[255 * w as usize],
                back[37 * w as usize + 100]
            );
            println!(
                "{}     TFU: {} of {} texels wrong after untiling",
                status(cmp.wrong),
                cmp.wrong,
                cmp.checked
            );
            if cmp.wrong == 0 {
                return 0;
            }
            true
        }
    };
    // The original diagnostic isolates QUAD from a failed TFU conversion.
    println!("         (job 3 uses a CPU-tiled texture instead)");
    tile(tiled, linear.words_mut(), true);
    u32::from(failed)
}

pub(super) fn quad(x0: f32, y0: f32, x1: f32, y1: f32) -> [[f32; 4]; 6] {
    [
        [x0, y0, 0., 0.],
        [x1, y0, 1., 0.],
        [x0, y1, 0., 1.],
        [x1, y0, 1., 0.],
        [x1, y1, 1., 1.],
        [x0, y1, 0., 1.],
    ]
}

pub(super) fn vertices(pixels: bool) -> [[f32; 4]; 6] {
    let [w, h] = FRAME.map(|v| v as f32);
    let [x, y] = ORIGIN.map(|v| v as f32);
    let [tw, th] = TEXTURE.map(|v| v as f32);
    if pixels {
        return quad(x, y, x + tw, y + th);
    }
    // Metal's clip-space Y axis points up.
    quad(
        2. * x / w - 1.,
        1. - 2. * y / h,
        2. * (x + tw) / w - 1.,
        1. - 2. * (y + th) / h,
    )
}

#[derive(Clone, Copy)]
struct Variant {
    phase: &'static CStr,
    file: &'static CStr,
    shader: Shader,
}

impl Variant {
    fn name(self) -> &'static str {
        self.phase.to_str().unwrap()
    }

    fn expected(self, x: u32, y: u32) -> (u32, u32) {
        let [w, h] = TEXTURE;
        match self.shader {
            Shader::Flat => (0xffff00ff, 0),
            Shader::Uv => {
                let r = lrintf((x as f32 + 0.5) / w as f32 * 255.) as u32;
                let g = lrintf((y as f32 + 0.5) / h as f32 * 255.) as u32;
                (0xff000000 | (r << 16) | (g << 8), 2)
            }
            Shader::Texc => (texel(w / 2, h / 2), 0),
            _ => (texel(x, y), 1),
        }
    }

    fn run<'a>(
        self,
        gpu: &Device,
        target: &mut Surface<'_>,
        tiled: &'a Surface<'a>,
        mut draw: Draw<'a>,
    ) -> u32 {
        let name = self.name();
        target.words_mut().fill(UNWRITTEN);
        if matches!(self.shader, Shader::Quad | Shader::Texc) {
            draw.texture = Some(tiled);
        }
        let Some(job) = gpu.encode(self.file, Target::clear(target, CLEAR), &[draw]) else {
            println!("FAIL     {name}: encoding/validation failed, not submitted");
            return 1;
        };
        let ok = job.submit(self.phase);
        if gpu.offline {
            return 0;
        }
        if !ok {
            println!("FAIL     {name}: submit failed");
            return 1;
        }

        let [w, h] = FRAME;
        let [x0, y0] = ORIGIN;
        let [tw, th] = TEXTURE;
        let mut quad = Comparison::default();
        let mut background = Comparison::default();
        let label = if self.shader == Shader::Quad {
            self.file.to_str().unwrap()
        } else {
            name
        };
        let clear = clear_word();
        for y in 0..h {
            for x in 0..w {
                let got = target.word((y * w + x) as usize);
                if (x0..x0 + tw).contains(&x) && (y0..y0 + th).contains(&y) {
                    let (value, tol) = self.expected(x - x0, y - y0);
                    quad.pixel(label, x, y, got, value, tol);
                } else {
                    background.pixel("background", x, y, got, clear, 0);
                }
            }
        }
        samples(target);
        let message = match self.phase.to_bytes() {
            b"QUAD" => "pixels off by more than 1",
            b"AIR" => "quad pixels off by more than 1",
            _ => "quad pixels wrong",
        };
        println!(
            "         {label}: {} of {} {message} (max channel diff {}); background: {} of {} wrong",
            quad.wrong, quad.checked, quad.worst, background.wrong, background.checked
        );
        let wrong = quad.wrong + background.wrong;
        if wrong != 0 {
            binning_report(&job);
        }
        println!("{}     {name}", status(wrong));
        u32::from(wrong != 0)
    }
}

pub(super) fn render(
    gpu: &Device,
    target: &mut Surface<'_>,
    tiled: &Surface<'_>,
    pipe: &Pipeline<'_>,
    vb: &Buffer<'_>,
) -> Result<u32, ()> {
    let quad = Variant {
        phase: c"QUAD",
        file: c"quad",
        shader: Shader::Quad,
    };
    let mut failures = quad.run(gpu, target, tiled, Draw::quad(pipe, vb, FRAME));
    let [x, y] = ORIGIN;
    let [w, h] = TEXTURE;
    let variants = [
        (
            Variant {
                phase: c"FLAT",
                file: c"v4_FLAT",
                shader: Shader::Flat,
            },
            "constant magenta, no varyings, no texture",
        ),
        (
            Variant {
                phase: c"UV",
                file: c"v5_UV",
                shader: Shader::Uv,
            },
            "colour = (u, v, 0, 1) from varyings, no texture",
        ),
        (
            Variant {
                phase: c"TEXC",
                file: c"v6_TEXC",
                shader: Shader::Texc,
            },
            "texture sampled at (0.5, 0.5), no varyings",
        ),
    ];
    for (i, (variant, description)) in variants.into_iter().enumerate() {
        let name = variant.name();
        println!(
            "\n[{}/7] {name} clear + {w}x{h} quad at ({x},{y}): {description}",
            i + 4
        );
        let Some(pipe) = gpu.pipeline(variant.shader) else {
            println!("FAIL     {name}: shader compile failed");
            failures += 1;
            continue;
        };
        failures += variant.run(gpu, target, tiled, Draw::quad(&pipe, vb, FRAME));
    }
    Ok(failures + air(gpu, target, tiled)?)
}

fn air(gpu: &Device, target: &mut Surface<'_>, tiled: &Surface<'_>) -> Result<u32, ()> {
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
    let [w, h] = FRAME.map(|n| n as f32);
    let mut vb = gpu.buffer(c"air_vertices", 6 * 4)?;
    let mut uniform = gpu.buffer(c"air_mvp", 1024)?;
    vb.floats(vertices(true).as_flattened());
    // Column-major transform from pixel coordinates into Metal clip space.
    uniform.floats(&[
        2. / w,
        0.,
        0.,
        0.,
        0.,
        -2. / h,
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
    let draw = Draw {
        linear: true,
        uniform: Some(&uniform),
        ..Draw::quad(&pipe, &vb, FRAME)
    };
    let variant = Variant {
        phase: c"AIR",
        file: c"air",
        shader: Shader::Quad,
    };
    let result = variant.run(gpu, target, tiled, draw);
    drop(pipe);
    Ok(result)
}
