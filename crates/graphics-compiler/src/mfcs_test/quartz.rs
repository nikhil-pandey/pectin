//! AIR modules, stage constants and vertex layouts shared by WindowServer
//! creation captures and QuartzCore draws.
use super::{
    Error, Run, Section,
    constants::{Value, resolve},
    lines, message, path, read, records, render, sscanf,
};
use crate::compiler::BUFFERS;
use crate::pass::Texture;
use crate::pass_ffi::DrawState;
use crate::render::{Color, Constants};
use crate::render_ffi::Descriptor;
use crate::texture::{SLOTS, Sampler};
use core::ffi::{CStr, c_char};
use std::ffi::CString;
use std::rc::Rc;

mod compare;
mod draws;
mod storm;
pub(super) use draws::replay;
pub(super) use storm::storm;

struct Module {
    name: CString,
    code: Vec<u8>,
}

#[derive(Default)]
struct Cache(Vec<Rc<Module>>);

impl Cache {
    fn find(&mut self, section: &Section<'_>, name: &CStr) -> Option<Rc<Module>> {
        if let Some(found) = self.0.iter().find(|entry| entry.name.as_c_str() == name) {
            return Some(Rc::clone(found));
        }
        if self.0.len() >= 16 {
            return None;
        }
        let code = section.file(name.to_bytes(), b".bc")?;
        let module = Rc::new(Module {
            name: name.to_owned(),
            code,
        });
        self.0.push(Rc::clone(&module));
        Some(module)
    }
}

// Retain the exact bitcode addresses used to identify duplicate pipeline
// requests. The native pointers in descriptor refer to these stable owners.
struct Program {
    descriptor: Descriptor,
    _stages: [Rc<Module>; 2],
    _tables: Rc<[Constants; 2]>,
}

impl Program {
    fn create(&self, error: &mut Error) -> Option<render::Pipeline> {
        // SAFETY: The bitcode, stage names and active constants stay in their
        // original allocations until after the last creation request.
        unsafe { render::Pipeline::create(&self.descriptor, error) }
    }
}

enum PreparationError {
    Missing(String),
    Constants(&'static str, String),
}

#[derive(Default)]
struct Template {
    names: [CString; 2],
    values: [Vec<Value>; 2],
    color: Color,
    attributes: Vec<[u32; 4]>,
    layouts: Vec<[u32; 4]>,
}

// Each capture record starts with a literal tag, followed by at most
// nine unsigned conversions. Prefix matching preserves scanf's treatment
// of optional spaces between the tag and the first number.
fn numbers<const N: usize>(record: &CStr, tag: &[u8]) -> Option<[u32; N]> {
    let data = record.to_bytes_with_nul().strip_prefix(tag)?;
    let mut digits = [0u32; 9];
    let [a, b, c, d, e, f, g, h, i] = &mut digits;
    // SAFETY: The suffix remains terminated and the fixed format writes
    // only to the nine distinct unsigned int slots.
    let count = unsafe {
        sscanf(
            data.as_ptr().cast(),
            c"%u %u %u %u %u %u %u %u %u".as_ptr(),
            &raw mut *a,
            &raw mut *b,
            &raw mut *c,
            &raw mut *d,
            &raw mut *e,
            &raw mut *f,
            &raw mut *g,
            &raw mut *h,
            &raw mut *i,
        )
    };
    (count >= N as i32).then(|| digits[..N].try_into().unwrap())
}

impl Template {
    fn stage(&mut self, line: &CStr) -> Option<bool> {
        let bytes = line.to_bytes_with_nul();
        let stage = match bytes[0] {
            b'v' => 0,
            b'f' => 1,
            _ => return None,
        };
        if bytes[1] == b' ' {
            let mut base = [0u8; 96];
            let mut specialized = [0u8; 96];
            // SAFETY: A stage prefix leaves a terminated suffix. Both
            // %95s outputs have room for 95 bytes and a terminator.
            let count = unsafe {
                sscanf(
                    bytes[2..].as_ptr().cast(),
                    c"%95s %95s".as_ptr(),
                    base.as_mut_ptr().cast::<c_char>(),
                    specialized.as_mut_ptr().cast::<c_char>(),
                )
            };
            if count > 0 {
                self.names[stage] = CStr::from_bytes_until_nul(&base).unwrap().to_owned();
            }
            return Some(count == 2);
        }
        let value = Value::parse(CStr::from_bytes_with_nul(&bytes[1..]).unwrap())?;
        if self.values[stage].len() < 80 {
            self.values[stage].push(value);
        }
        Some(true)
    }

    fn description(&mut self, record: &CStr) {
        if let Some([format, blend, sr, dr, op, sa, da, opa, mask]) = numbers(record, b"color") {
            self.color = Color::capture(
                format,
                [blend, sr, dr, op, sa, da, opa].map(|v| v as u8),
                mask as u8,
            );
        } else if let Some(attr) = numbers::<4>(record, b"attr")
            && attr[0] < 16
        {
            self.attributes.push(attr);
        } else if let Some(layout) = numbers::<4>(record, b"layout")
            && layout[0] < BUFFERS as u32
        {
            self.layouts.push(layout);
        }
    }

    fn prepare(
        &self,
        section: &Section<'_>,
        cache: &mut Cache,
        defer: bool,
    ) -> Result<Program, PreparationError> {
        let [v, f] = &self.names;
        let vertex = cache.find(section, v);
        let fragment = cache.find(section, f);
        let (Some(vertex), Some(fragment)) = (vertex, fragment) else {
            return Err(PreparationError::Missing(format!(
                "no AIR for {} / {}",
                v.to_string_lossy(),
                f.to_string_lossy()
            )));
        };
        let constants = |module: &Module, index: usize, stage: &'static str| {
            let mut error = [0; 512];
            resolve(&module.code, self.values[index].iter(), &mut error)
                .ok_or_else(|| PreparationError::Constants(stage, message(&error).into_owned()))
        };
        let tables = Rc::new([
            constants(&vertex, 0, "vertex")?,
            constants(&fragment, 1, "fragment")?,
        ]);
        let mut descriptor =
            Descriptor::target_fixture(&vertex.code, &vertex.name, &fragment.name, 0, None);
        descriptor.split_fragment(&fragment.code);
        descriptor.selected_constants(&tables);
        descriptor.state.color[0] = self.color;
        for &attr in &self.attributes {
            descriptor.state.capture_attribute(attr);
        }
        for &layout in &self.layouts {
            descriptor.state.capture_layout(layout);
        }
        descriptor.defer_translation = u8::from(defer);
        Ok(Program {
            descriptor,
            _stages: [vertex, fragment],
            _tables: tables,
        })
    }
}

fn sampler(record: &CStr, draw: &mut DrawState) -> bool {
    let Some([slot, min, mag, mip, s, t, normalized, border]) = numbers(record, b"fsamp") else {
        return false;
    };
    if slot >= SLOTS as u32 {
        return false;
    }
    let r = numbers::<9>(record, b"fsamp").map_or(t, |v| v[8]);
    draw.sampler(
        slot as usize,
        Sampler::capture_3d([min, mag, mip, s, t, normalized, border], r),
    );
    min == 1 || mag == 1
}

// Components and bytes per component in qcrp_pattern.h.
fn format(pixel_format: u32) -> (u32, u32) {
    match pixel_format {
        1 | 10 | 11 => (1, 1),
        30 | 31 => (2, 1),
        70 | 71 | 80 | 81 => (4, 1),
        25 => (1, 2),
        65 => (2, 2),
        115 => (4, 2),
        55 => (1, 4),
        105 => (2, 4),
        125 => (4, 4),
        _ => (0, 0),
    }
}

fn bpp(pixel_format: u32) -> u32 {
    let (components, size) = format(pixel_format);
    components * size
}
