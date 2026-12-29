//! Deferred encoder pointer arguments from graphics/metal/device.m at 577ec4d.
#![forbid(unsafe_code)]

#[derive(Default)]
#[repr(C)]
pub(crate) struct Pointer {
    pub max_count: usize,
    pub width: u8,
    pub count_index: u8,
    pub range: bool,
    pub objects: bool,
}

// NSInvocation numbers self and _cmd before the selector's arguments.
const FIRST: usize = 2;

pub(crate) fn pointer(name: &[u8], index: usize, arguments: usize) -> Option<Pointer> {
    // Only colon-terminated parts count, up to the original 16-part limit.
    let mut parts: [&[u8]; 16] = [&[]; 16];
    let mut count = 0;
    for part in name.split_inclusive(|&byte| byte == b':').take(parts.len()) {
        let Some(label) = part.strip_suffix(b":") else {
            break;
        };
        parts[count] = label;
        count += 1;
    }
    if arguments != count + FIRST {
        return None;
    }
    let parts = &parts[..count];
    let position = index.checked_sub(FIRST)?;
    let label = parts.get(position)?;
    let objects = [
        &b"Buffers"[..],
        b"Textures",
        b"SamplerStates",
        b"Resources",
        b"resources",
        b"Heaps",
        b"heaps",
    ]
    .iter()
    .any(|suffix| label.ends_with(suffix));

    // Byte copies name their length immediately after the pointer. Arrays
    // use whichever count or range appears first in the whole selector.
    let (width, source) = if label.ends_with(b"Bytes") || label.ends_with(b"bytes") {
        let next = position + 1;
        if *parts.get(next)? != b"length" {
            return None;
        }
        (1, next)
    } else {
        let width = if objects || label.ends_with(b"offsets") || label.ends_with(b"Strides") {
            size_of::<usize>()
        } else if label.ends_with(b"Clamps") {
            size_of::<f32>()
        } else if label.ends_with(b"Viewports") {
            size_of::<[f64; 6]>()
        } else if label.ends_with(b"ScissorRects") {
            size_of::<[usize; 4]>()
        } else {
            return None;
        };
        let source = parts
            .iter()
            .position(|&part| matches!(part, b"count" | b"withRange"))?;
        (width, source)
    };
    Some(Pointer {
        max_count: usize::MAX / width,
        width: width as u8,
        count_index: (source + FIRST) as u8,
        range: parts[source] == b"withRange",
        objects,
    })
}
