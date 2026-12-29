//! Deferred encoder arguments and replay from graphics/metal/device.m.
#![forbid(unsafe_code)]

// NSInvocation numbers self and _cmd before the selector's arguments.
const FIRST: usize = 2;

struct Pointer {
    width: usize,
    count_index: usize,
    range: bool,
    objects: bool,
}

pub(crate) struct ArgumentCopy {
    pub(crate) bytes: usize,
    pub(crate) objects: usize,
}

pub(crate) enum Error {
    Unsupported,
    TooLarge,
}

pub(crate) fn copy(
    name: &[u8],
    index: usize,
    arguments: usize,
    count: impl FnOnce(usize, bool) -> usize,
) -> Result<ArgumentCopy, Error> {
    let pointer = pointer(name, index, arguments).ok_or(Error::Unsupported)?;
    let count = count(pointer.count_index, pointer.range);
    let bytes = count.checked_mul(pointer.width).ok_or(Error::TooLarge)?;
    Ok(ArgumentCopy {
        bytes,
        objects: if pointer.objects { count } else { 0 },
    })
}

fn pointer(name: &[u8], index: usize, arguments: usize) -> Option<Pointer> {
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
        width,
        count_index: source + FIRST,
        range: parts[source] == b"withRange",
        objects,
    })
}

// An empty sub-encoder can share its start index with the next one.
// Keep every nonzero reset, including those before a tail store action.
pub(crate) fn replay<T: Copy>(
    calls: &[T],
    segments: &[usize],
    render: bool,
    mut reset: impl FnMut(),
    mut invoke: impl FnMut(T),
) {
    let mut starts = segments.iter().copied().peekable();
    for (index, call) in calls.iter().copied().enumerate() {
        while let Some(start) = starts.next_if(|&start| start <= index) {
            if start != 0 && render {
                reset();
            }
        }
        invoke(call);
    }
}
