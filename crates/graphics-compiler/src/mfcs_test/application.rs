//! --rp compiles and draws each application pipeline immediately.
//! --rp-all creates the whole captured set before requesting any draws.
use super::{Error, compute::Linked, message, now_us, path, read, records, render, sscanf};
use crate::pass::{Texture, creation::Descriptor as Pass};
use crate::pass_ffi::DrawState;
use crate::render::Color;
use crate::render_ffi::Descriptor;
use core::ffi::{CStr, c_char, c_int};
use core::ptr::null;
use std::ffi::CString;

#[derive(Default)]
struct Links {
    // The original capture reader retains all linked AIR modules, and
    // reuses its eight length slots when a file could not be opened.
    storage: Vec<(CString, Option<Vec<u8>>)>,
    lengths: [usize; 8],
}

impl Links {
    fn add(&mut self, dir: &CStr, index: usize, slot: usize, name: &CStr) -> Linked {
        let prefix = format!("p{index:03}_link{slot}_");
        let file = path::<1024>(dir, &[prefix.as_bytes(), name.to_bytes(), b".bc"].concat());
        let code = read(&file);
        if let Some(bytes) = &code {
            self.lengths[slot] = bytes.len();
        }
        self.storage.push((name.to_owned(), code));
        let (name, code) = self.storage.last().unwrap();
        Linked {
            name: name.as_ptr(),
            bitcode: code.as_ref().map_or(null(), Vec::as_ptr),
            size: self.lengths[slot],
        }
    }
}

#[derive(Default)]
struct Attachments {
    color: [Color; 8],
    depth: u32,
    stencil: u32,
}

impl Attachments {
    fn parse(&mut self, line: &CStr) {
        let [
            mut index,
            mut format,
            mut blend,
            mut s0,
            mut d0,
            mut op0,
            mut s1,
            mut d1,
            mut op1,
            mut mask,
        ] = [0u32; 10];
        // SAFETY: Ten unsigned int outputs in descriptor order.
        let fields = unsafe {
            sscanf(
                line.as_ptr(),
                c"color%u fmt %u blend %u rgb %u %u op %u a %u %u op %u mask %u".as_ptr(),
                &raw mut index,
                &raw mut format,
                &raw mut blend,
                &raw mut s0,
                &raw mut d0,
                &raw mut op0,
                &raw mut s1,
                &raw mut d1,
                &raw mut op1,
                &raw mut mask,
            )
        };
        if fields == 10 && (index as usize) < self.color.len() {
            self.color[index as usize] = Color::capture(
                format,
                [blend, s0, d0, op0, s1, d1, op1].map(|v| v as u8),
                mask as u8,
            );
        } else {
            let (mut depth, mut stencil) = (0u32, 0u32);
            // SAFETY: Both %u destinations are separate u32s.
            if unsafe {
                sscanf(
                    line.as_ptr(),
                    c"depth %u stencil %u".as_ptr(),
                    &raw mut depth,
                    &raw mut stencil,
                )
            } == 2
            {
                self.depth = depth;
                self.stencil = stencil;
            }
        }
    }

    fn pass(&self) -> Pass {
        let mut pass = Pass::capture(64, 64);
        for (slot, color) in self.color.iter().enumerate() {
            if color.pixel_format != 0 {
                let address = (0x7000 + slot as u32, 0x1000_0000 + slot as u32 * 0x10_0000);
                pass.color_target(slot, color.pixel_format, address, 64 * 16, 1, 1);
            }
        }
        pass.transient_depth_stencil(self.depth, self.stencil);
        pass
    }
}

struct Application {
    pipeline: Option<render::Pipeline>,
    names: [CString; 2],
    code: [Option<Vec<u8>>; 2],
    attachments: Attachments,
    error: Error,
}

impl Application {
    fn load(dir: &CStr, index: usize, links: &mut Links) -> Option<Self> {
        let filename = path::<1024>(dir, format!("p{index:03}.txt").as_bytes());
        let data = read(&filename)?;
        let (mut vertex, mut fragment) = ([0u8; 160], [0u8; 160]);
        let mut linked = Vec::new();
        let mut attachments = Attachments::default();
        for line in records::<512>(&data) {
            // SAFETY: Both terminated stage names fit in 160 bytes.
            if unsafe {
                sscanf(
                    line.as_ptr(),
                    c"vertex %159s".as_ptr(),
                    vertex.as_mut_ptr().cast::<c_char>(),
                ) == 1
                    || sscanf(
                        line.as_ptr(),
                        c"fragment %159s".as_ptr(),
                        fragment.as_mut_ptr().cast::<c_char>(),
                    ) == 1
            } {
                continue;
            }
            let mut name = [0u8; 160];
            if linked.len() < 8
                // SAFETY: The %159s conversion and final NUL fit in name.
                && unsafe {
                    sscanf(
                        line.as_ptr(),
                        c"linked %159s".as_ptr(),
                        name.as_mut_ptr().cast::<c_char>(),
                    )
                } == 1
            {
                let name = CStr::from_bytes_until_nul(&name).unwrap();
                linked.push(links.add(dir, index, linked.len(), name));
                continue;
            }
            attachments.parse(&line);
        }
        let names =
            [vertex, fragment].map(|bytes| CStr::from_bytes_until_nul(&bytes).unwrap().to_owned());
        let code = core::array::from_fn(|stage| {
            let kind = if stage == 0 { "vs" } else { "fs" };
            let prefix = format!("p{index:03}_{kind}_");
            let file = path::<1024>(
                dir,
                &[prefix.as_bytes(), names[stage].as_bytes(), b".bc"].concat(),
            );
            read(&file)
        });
        let mut error = [0; 512];
        let pipeline = if let [Some(vs), Some(fs)] = &code {
            let mut desc = Descriptor::target_fixture(vs, &names[0], &names[1], 0, None);
            desc.split_fragment(fs);
            desc.state.color = attachments.color;
            desc.state
                .depth_stencil(attachments.depth, attachments.stencil);
            if !linked.is_empty() {
                let count = if std::env::var_os("RP_NO_LINKED").is_some() {
                    0
                } else {
                    linked.len() as u32
                };
                desc.fragment_links(linked.as_ptr().cast(), count);
            }
            // SAFETY: Both stages and every linked descriptor, name and
            // AIR blob stay live through the synchronous pipeline creation.
            unsafe { render::Pipeline::create(&desc, &mut error) }
        } else {
            None
        };
        Some(Self {
            pipeline,
            names,
            code,
            attachments,
            error,
        })
    }

    fn draw(mut self, index: usize) -> bool {
        let good = if let Some(pipeline) = self.pipeline {
            let pass = self.attachments.pass();
            let mut draw = DrawState::new(pipeline.raw(), 64, 64, 4, 4);
            for slot in 0..4 {
                draw.texture(
                    slot,
                    Texture {
                        handle: 0x7100 + slot as u32,
                        va: 0x2000_0000 + slot as u32 * 0x10_0000,
                        width: 32,
                        height: 32,
                        pitch: 32 * 8,
                        pixel_format: 115,
                        ..Texture::default()
                    },
                );
            }
            // SAFETY: The synthetic handles and GPU addresses are the
            // original application probe's descriptor values. There are
            // no borrowed upload bytes. The pipeline outlives pass end.
            unsafe {
                render::encode(&pass, &mut self.error, |pass, error| {
                    draw.submit(pass, error)
                })
            }
            .is_some()
        } else {
            false
        };
        let [vertex, fragment] = self.names.each_ref().map(|name| name.to_string_lossy());
        if good {
            println!("  p{index:03} {vertex} + {fragment}: ok");
        } else {
            println!(
                "  p{index:03} {vertex} + {fragment}: FAILED: {}",
                message(&self.error)
            );
        }
        drop(self.code);
        good
    }
}

pub(super) fn run(dir: &CStr, create_all: bool) -> c_int {
    let mut links = Links::default();
    let mut pending = Vec::new();
    let mut count = 0;
    let mut ok = 0;
    let start = now_us();
    for index in 0..256 {
        let Some(application) = Application::load(dir, index, &mut links) else {
            break;
        };
        count += 1;
        if create_all {
            pending.push(application);
        } else {
            ok += usize::from(application.draw(index));
        }
    }
    if !pending.is_empty() {
        println!(
            "  all {count} pipelines created in {} ms",
            now_us().wrapping_sub(start) / 1000
        );
        for (index, application) in pending.into_iter().enumerate() {
            ok += usize::from(application.draw(index));
        }
    }
    println!(
        "  {count} pipelines drawn in {} ms",
        now_us().wrapping_sub(start) / 1000
    );
    let status = if ok == count { "PASSED" } else { "FAILED" };
    println!("{status}: {ok} of {count} render pipelines compiled and encoded");
    c_int::from(ok != count)
}
