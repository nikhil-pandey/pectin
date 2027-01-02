//! Display mappings from native/display.h and graphics/metal/renderer/display.h
//! at f481b7f9. Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
//! Only the native presenter accesses the mapped pixels.
use super::client::{ANYWHERE, mach_task_self_};
#[cfg(not(feature = "fixed-test"))]
use super::client::{map_memory as acquire, scalar as query};
#[cfg(feature = "fixed-test")]
use super::fixed_test::host::display::{acquire, query};
use crate::display::{self, Display, Mode, Rect, Refresh};
use core::{
    mem::offset_of,
    ptr::{NonNull, null_mut},
};

const FRAMEBUFFER_INFO: u32 = 9;
const FRAMEBUFFER_VA: u32 = 10;
const PRIMARY: u32 = 0xfb00;

struct Source {
    connection: u32,
    index: u32,
}

#[repr(u32)]
pub(super) enum Change {
    Retry,
    Current,
    Replaced,
}

#[derive(Default)]
#[repr(C)]
pub(super) struct Screen {
    pub(super) index: u32,
    pub(super) mode: Mode,
    pub(super) cpu: [*mut u8; 2],
    pub(super) handle: u32,
    pub(super) address: u32,
    pub(super) flip: i32,
    pub(super) next_check: f64,
}

layout!(
    Screen,
    80,
    8,
    index = 0,
    mode = 8,
    cpu = 40,
    handle = 56,
    address = 60,
    flip = 64,
    next_check = 72
);
layout!(
    Mode,
    32,
    8,
    generation = 0,
    width = 8,
    height = 12,
    pitch = 16,
    size = 20,
    white = 24
);
layout!(Rect, 16, 4, x = 0, y = 4, width = 8, height = 12);
const _: () = assert!(size_of::<Change>() == 4);

impl Source {
    fn words(&self, selector: u32) -> Option<[u64; 6]> {
        let mut words = [0; 6];
        let expected = if selector == FRAMEBUFFER_INFO { 6 } else { 3 };
        let mut count = expected;
        let index = u64::from(self.index);
        // SAFETY: Both framebuffer queries borrow one scalar index. The
        // six-word output covers both the mode and three-word VA response.
        let status = unsafe {
            query(
                self.connection,
                selector,
                &index,
                1,
                words.as_mut_ptr(),
                &mut count,
            )
        };
        (status == 0 && count == expected).then_some(words)
    }
}

impl Display for Source {
    type Mapping = NonNull<u8>;

    fn info(&self) -> Option<[u64; 6]> {
        self.words(FRAMEBUFFER_INFO)
    }

    fn gpu(&self) -> Option<[u64; 3]> {
        let words = self.words(FRAMEBUFFER_VA)?;
        Some([words[0], words[1], words[2]])
    }

    fn map(&self, back: bool) -> Option<(Self::Mapping, u64)> {
        let kind = PRIMARY
            .wrapping_add(2_u32.wrapping_mul(self.index))
            .wrapping_add(back.into());
        let mut address = 0;
        let mut size = 0;
        // SAFETY: The task receives the requested display mapping. The
        // kernel can reuse this memory type, so never unmap a rejected reply.
        if unsafe {
            acquire(
                self.connection,
                kind,
                mach_task_self_,
                &mut address,
                &mut size,
                ANYWHERE,
            )
        } != 0
        {
            return None;
        }
        Some((NonNull::new(address as *mut u8)?, size))
    }
}

/// # Safety
/// The presenter owns the initialized display record and serializes its
/// updates. The client must keep all current mappings live.
pub(super) unsafe fn back(screen: *mut Screen, connection: u32) {
    // SAFETY: Take a snapshot before making the synchronous requests.
    let (source, mode, front, back) = unsafe {
        (
            Source {
                connection,
                index: (*screen).index,
            },
            (*screen).mode,
            !(*screen).cpu[0].is_null(),
            !(*screen).cpu[1].is_null(),
        )
    };
    if let Some(address) = source.back(mode, front, back) {
        // SAFETY: The second mode snapshot accepted the back mapping.
        unsafe { (*screen).cpu[1] = address.as_ptr() };
    }
}

/// # Safety
/// Supply the same initialized, exclusively updated record and retained
/// display client required by back.
pub(super) unsafe fn refresh(screen: *mut Screen, connection: u32) -> Change {
    // SAFETY: Both global display records are initialized before use.
    let (source, current) = unsafe {
        (
            Source {
                connection,
                index: (*screen).index,
            },
            (!(*screen).cpu[0].is_null()).then_some((*screen).mode),
        )
    };
    match source.refresh(current) {
        None => Change::Retry,
        Some(Refresh::Current { white }) => {
            // SAFETY: Retain both mappings and every other mode field.
            unsafe { (*screen).mode.white = white };
            Change::Current
        }
        Some(Refresh::Replaced {
            mode,
            cpu,
            handle,
            address,
        }) => {
            // SAFETY: The stable second snapshot allows publication in
            // the original order. The display index and deadline stay intact.
            unsafe {
                (*screen).cpu[0] = cpu.as_ptr();
                (*screen).cpu[1] = null_mut();
                (*screen).mode = mode;
                (*screen).flip = 0;
                (*screen).handle = handle;
                (*screen).address = address;
            }
            Change::Replaced
        }
    }
}

// SAFETY: Unique native/display.h comparison of two copied snapshots.
#[unsafe(no_mangle)]
extern "C" fn pectin_same_mode(a: Mode, b: Mode) -> bool {
    a.same_buffers(b)
}

/// # Safety
/// Retain the display and client required by back.
// SAFETY: Unique back mapping entry declared by native/display.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_back(screen: *mut Screen, connection: u32) {
    // SAFETY: The presenter owns the record through publication.
    unsafe { back(screen, connection) }
}

/// # Safety
/// Retain the display and client required by refresh.
// SAFETY: Unique mapping refresh entry declared by native/display.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_refresh_display(screen: *mut Screen, connection: u32) -> Change {
    // SAFETY: The presenter owns the record through publication.
    unsafe { refresh(screen, connection) }
}

// SAFETY: Unique native/display.h entry with copied texture and display sizes.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_display_fit(w: usize, h: usize, width: u32, height: u32) -> Rect {
    display::fit(w, h, width, height)
}
