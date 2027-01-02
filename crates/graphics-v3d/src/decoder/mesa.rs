//! Borrowed Mesa packet, QPU and CLIF interfaces. Only the generated
//! unpackers and native union projections need the C adapter.
use super::{Buffer, Device, SubmitCl};
use crate::abi::DeviceInfo;
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{from_mut, null_mut};

type Handle = *mut c_void;

#[repr(C, align(8))]
struct Stream {
    log: [u8; 32],
    file: Handle,
}

#[repr(C, align(8))]
struct Fields {
    group: Handle,
    name: [u8; 128],
    value: [u8; 128],
    state: [MaybeUninit<u8>; 40],
}

const _: () = {
    assert!(size_of::<Stream>() == 40 && offset_of!(Stream, file) == 32);
    assert!(
        size_of::<Fields>() == 304
            && offset_of!(Fields, name) == 8
            && offset_of!(Fields, value) == 136
    );
};

// SAFETY: Native forms in decoder_abi.c, clif_dump.h and v3d_decoder.h.
// Mesa retains the registered mappings and log only until clif_dump_destroy.
// The spec is a process-wide cache. Calls are serialized by the job owner.
unsafe extern "C" {
    fn v3d_spec_load(info: *const DeviceInfo) -> Handle;
    fn v3d_spec_find_instruction(spec: Handle, data: *const u8) -> Handle;
    fn v3d_group_get_name(group: Handle) -> *const c_char;
    fn v3d_group_get_length(group: Handle) -> i32;
    fn v3d_field_iterator_init(iter: *mut Fields, group: Handle, data: *const u8);
    fn v3d_field_iterator_next(clif: Handle, iter: *mut Fields) -> bool;
    fn clif_dump_init(
        info: *const DeviceInfo,
        stream: *mut Stream,
        pretty: bool,
        nobin: bool,
    ) -> Handle;
    fn clif_dump_add_bo(clif: Handle, name: *const c_char, offset: u32, size: u32, map: Handle);
    fn clif_dump_destroy(clif: Handle);
    #[cfg(any(native_command_list, native_capture, feature = "diagnostic"))]
    fn clif_dump(clif: Handle, submit: *const Submission);
    fn pectin_decoder_instruction(info: *const DeviceInfo, word: u64, fields: &mut [u8; 9])
    -> bool;
    fn pectin_decoder_packet(data: *const u8, opcode: u8, words: &mut [u32; 4]);
    fn pectin_decoder_geometry(data: *const u8, words: &mut [u32; 8]);
    fn pectin_decoder_shaders(data: *const u8, words: &mut [u32; 6]);
    fn pectin_decoder_attribute(data: *const u8) -> u32;
    fn pectin_decoder_sampler(data: *const u8, words: &mut [u32; 4]);
    fn pectin_decoder_texture(data: *const u8, words: &mut [u32; 4]);
}

// SAFETY: stdio.h and stdlib.h. FILE pointers and variadic arguments use
// the platform C ABI. Caller-owned streams are never closed here.
unsafe extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> Handle;
    fn fclose(file: Handle) -> i32;
    fn fwrite(bytes: *const u8, size: usize, count: usize, file: Handle) -> usize;
    fn snprintf(out: *mut c_char, capacity: usize, format: *const c_char, ...) -> i32;
    fn calloc(count: usize, size: usize) -> Handle;
    fn free(ptr: Handle);
}

/// # Safety
/// Retain the device, the initialized BO fields and all maps through the
/// callback. Supply a live FILE. The callback must not retain the CLIF handle.
unsafe fn with_clif(
    info: *const DeviceInfo,
    bos: &[*mut Buffer],
    file: Handle,
    pretty: bool,
    action: impl FnOnce(Handle),
) {
    let mut stream = Stream { log: [0; 32], file };
    // SAFETY: The stream stays stationary until the final destroy. Each
    // registered BO lends a terminated name and its mapping or a null pointer.
    unsafe {
        let clif = clif_dump_init(info, &mut stream, pretty, false);
        // CLIF dumps substitute a single zeroed allocation for missing maps.
        // Validation keeps the original null pointers for residency checks.
        let mut size = 0;
        if pretty {
            for &bo in bos {
                if (*bo).map.is_null() {
                    size = size.max((*bo).size);
                }
            }
        }
        let zero = if size == 0 {
            null_mut()
        } else {
            calloc(1, size as usize)
        };
        for &bo in bos {
            let name = (&raw const (*bo).name).cast::<c_char>();
            let name = if *name == 0 { c"bo".as_ptr() } else { name };
            let map = if (*bo).map.is_null() { zero } else { (*bo).map };
            clif_dump_add_bo(clif, name, (*bo).offset, (*bo).size, map);
        }
        action(clif);
        clif_dump_destroy(clif);
        free(zero);
    }
}

/// # Safety
/// Retain the idle device, command fields, buffers and writable stream.
#[cfg(any(native_command_list, native_capture, feature = "diagnostic"))]
pub(crate) unsafe fn dump_record(
    dev: *mut Device,
    submit: *const SubmitCl,
    bos: &[*mut Buffer],
    file: Handle,
) {
    // SAFETY: Submission::read copies only the seven initialized submission words.
    unsafe {
        with_clif((*dev).devinfo, bos, file, true, |clif| {
            clif_dump(clif, &Submission::read(submit))
        })
    };
}

pub(super) struct Context<'a> {
    info: *const DeviceInfo,
    spec: Handle,
    clif: Handle,
    bos: &'a [*mut Buffer],
    log: Handle,
}

// drm_v3d_submit_cl from Mesa's drm-uapi/v3d_drm.h. CLIF needs only
// the command and tile ranges. All sync, BO and extension fields stay zero.
#[repr(C)]
pub(super) struct Submission {
    pub bcl: [u32; 2],
    pub rcl: [u32; 2],
    sync: [u32; 3],
    pub allocation: [u32; 2],
    pub state: u32,
    handles: u64,
    count: u32,
    flags: u32,
    perfmon: u32,
    pad: u32,
    extensions: u64,
}

const _: () = {
    assert!(size_of::<Submission>() == 72 && align_of::<Submission>() == 8);
    assert!(offset_of!(Submission, bcl) == 0 && offset_of!(Submission, rcl) == 8);
    assert!(offset_of!(Submission, allocation) == 28 && offset_of!(Submission, state) == 36);
};

impl Submission {
    /// # Safety
    /// Keep the seven leading fields live and initialized until copied.
    unsafe fn read(submit: *const SubmitCl) -> Self {
        // SAFETY: Only the initialized command and tile fields are accessed.
        unsafe {
            Self {
                bcl: [(*submit).bcl_start, (*submit).bcl_end],
                rcl: [(*submit).rcl_start, (*submit).rcl_end],
                sync: [0; 3],
                allocation: [(*submit).qma, (*submit).qms],
                state: (*submit).qts,
                handles: 0,
                count: 0,
                flags: 0,
                perfmon: 0,
                pad: 0,
                extensions: 0,
            }
        }
    }
}

/// # Safety
/// Keep the device, submitted fields, command storage, names and BOs live and
/// idle. Every mapped range read by Mesa must contain initialized job bytes.
/// Serialize decoder access and provide a writable stream or null.
pub(super) unsafe fn validate(
    dev: *mut Device,
    submit: *const SubmitCl,
    bos: &[*mut Buffer],
    log: Handle,
    stats: &mut super::Stats,
) -> u32 {
    // SAFETY: The native submission can have uninitialized trailing handle
    // and sync slots. Only its initialized prefix is accessed here.
    unsafe {
        let sink = fopen(c"/dev/null".as_ptr(), c"w".as_ptr());
        let info = (*dev).devinfo;
        let spec = v3d_spec_load(info);
        if sink.is_null() {
            return 1;
        }
        let submission = Submission::read(submit);
        with_clif(info, bos, sink, false, |clif| {
            let context = Context {
                info,
                spec,
                clif,
                bos,
                log,
            };
            super::Validator::new(&context, stats).check(submission);
        });
        fclose(sink);
    }
    stats.errors
}

pub(super) enum Fault {
    Missing,
    Unknown(u8),
    Truncated,
}

pub(super) struct Packet<'a> {
    pub opcode: u8,
    pub name: &'a str,
    pub length: u32,
    data: *const u8,
    group: Handle,
    clif: Handle,
}

impl Packet<'_> {
    pub fn id(&self) -> u16 {
        if self.opcode == 121 {
            // SAFETY: Each rendering configuration has a sub-id byte
            // within the verified packet length.
            0x100 | u16::from(unsafe { *self.data.add(1) } & 7)
        } else {
            self.opcode.into()
        }
    }

    pub fn words(&self) -> [u32; 4] {
        let mut words = [0; 4];
        // SAFETY: Mesa identified the opcode and the entire spec length
        // lies inside this packet's live mapping.
        unsafe { pectin_decoder_packet(self.data, self.opcode, &mut words) };
        words
    }

    pub fn addresses(&self, mut unknown: impl FnMut(&str, &str)) {
        let mut fields = MaybeUninit::<Fields>::uninit();
        // SAFETY: init zeroes the complete iterator. Each successful advance
        // writes terminated text while borrowing the packet and CLIF state.
        unsafe {
            v3d_field_iterator_init(fields.as_mut_ptr(), self.group, self.data);
            let fields = fields.assume_init_mut();
            while v3d_field_iterator_next(self.clif, from_mut(fields)) {
                let value = CStr::from_bytes_until_nul(&fields.value).expect("Mesa field value");
                if value.to_bytes().windows(10).any(|s| s == b"BO unknown") {
                    let name = CStr::from_bytes_until_nul(&fields.name).expect("Mesa field name");
                    unknown(&name.to_string_lossy(), &value.to_string_lossy());
                }
            }
        }
    }
}

impl Context<'_> {
    fn lookup(&self, address: u32, len: u32) -> Option<*mut Buffer> {
        self.bos.iter().copied().find(|&bo| {
            // SAFETY: These two fields are live even on an unmapped BO.
            unsafe {
                address >= (*bo).offset
                    && address.wrapping_add(len) <= (*bo).offset.wrapping_add((*bo).size)
            }
        })
    }

    pub fn resident(&self, address: u32, len: u32) -> bool {
        self.lookup(address, len).is_some()
    }

    fn mapped(&self, address: u32, len: u32) -> Option<*const u8> {
        let bo = self.lookup(address, len)?;
        // SAFETY: The owner keeps each non-null mapping live through the
        // operation. Check the actual range before pointer arithmetic, even
        // when the original unsigned residency comparison wraps.
        unsafe {
            let at = address - (*bo).offset;
            let map = (*bo).map;
            if map.is_null() || at.checked_add(len)? > (*bo).size {
                return None;
            }
            Some(map.cast::<u8>().add(at as usize))
        }
    }

    pub fn packet(&self, at: u32) -> Result<Packet<'_>, Fault> {
        let data = self.mapped(at, 1).ok_or(Fault::Missing)?;
        // SAFETY: The submitted stream supplies the opcode and any sub-id.
        // The spec retains its group name. Verify the complete packet before
        // iteration or calling the generated unpackers.
        unsafe {
            let opcode = *data;
            // Only opcode 121 in v3d_packet.xml has a sub-id. Mesa
            // inspects the second byte during instruction lookup.
            if opcode == 121 && self.mapped(at, 2) != Some(data) {
                return Err(Fault::Truncated);
            }
            let group = v3d_spec_find_instruction(self.spec, data);
            if group.is_null() {
                return Err(Fault::Unknown(opcode));
            }
            let length = v3d_group_get_length(group) as u32;
            if self.mapped(at, length) != Some(data) {
                return Err(Fault::Truncated);
            }
            let name = CStr::from_ptr(v3d_group_get_name(group))
                .to_str()
                .expect("Mesa packet name");
            Ok(Packet {
                opcode,
                name,
                length,
                data,
                group,
                clif: self.clif,
            })
        }
    }

    pub fn rendering_config(&self, at: u32) -> Option<[u32; 4]> {
        let data = self.mapped(at, 9)?;
        let mut words = [0; 4];
        // SAFETY: The original comparison always reads RCL's first nine
        // bytes as a common configuration, even after a wrong-opcode report.
        unsafe { pectin_decoder_packet(data, 121, &mut words) };
        Some(words)
    }

    pub fn shaders(&self, at: u32, bytes: u32) -> Option<[u32; 6]> {
        let data = self.mapped(at, bytes.max(32))?;
        let mut words = [0; 6];
        // SAFETY: The header and selected attribute records fit in the mapping.
        unsafe { pectin_decoder_shaders(data, &mut words) };
        Some(words)
    }

    pub fn attribute(&self, at: u32) -> u32 {
        let data = self.mapped(at, 16).expect("checked attribute range");
        // SAFETY: A complete attribute is 16 bytes.
        unsafe { pectin_decoder_attribute(data) }
    }

    pub fn geometry(&self, at: u32) -> Option<[u32; 8]> {
        let data = self.mapped(at, 36)?;
        let mut words = [0; 8];
        // SAFETY: The geometry header, common parameters and both modes
        // occupy 16 + 4 + 2 * 8 consecutive bytes.
        unsafe { pectin_decoder_geometry(data, &mut words) };
        Some(words)
    }

    pub fn sampler(&self, at: u32) -> Option<[u32; 4]> {
        let data = self.mapped(at, 24)?;
        let mut words = [0; 4];
        // SAFETY: The complete generated sampler state is mapped.
        unsafe { pectin_decoder_sampler(data, &mut words) };
        Some(words)
    }

    pub fn texture(&self, at: u32) -> Option<[u32; 4]> {
        let data = self.mapped(at, 24)?;
        let mut words = [0; 4];
        // SAFETY: The complete generated texture state is mapped.
        unsafe { pectin_decoder_texture(data, &mut words) };
        Some(words)
    }

    pub fn instruction(&self, word: u64) -> Option<[u8; 9]> {
        let mut fields = [0; 9];
        // SAFETY: The device owns live QPU information. Only fields for
        // the active instruction kind are written.
        unsafe { pectin_decoder_instruction(self.info, word, &mut fields) }.then_some(fields)
    }

    pub fn code(&self, at: u32) -> Option<u64> {
        let data = self.mapped(at, 8)?;
        // SAFETY: Read exactly one mapped instruction, including a deliberately
        // misaligned address for which the validator issues a separate error.
        Some(unsafe { data.cast::<u64>().read_unaligned() })
    }

    pub fn uniform(&self, at: u32) -> Option<u32> {
        let data = self.mapped(at, 4)?;
        // SAFETY: Read exactly one mapped stream word without assuming alignment.
        Some(unsafe { data.cast::<u32>().read_unaligned() })
    }

    pub fn log(&self, message: core::fmt::Arguments<'_>) {
        if !self.log.is_null() {
            let line = std::format!("  ERROR: {message}\n");
            // SAFETY: The caller lent a writable FILE for this validation.
            unsafe { fwrite(line.as_ptr(), 1, line.len(), self.log) };
        }
    }
}

// Preserve printf's %g precision, exponent notation and nonfinite spellings.
pub(super) fn limits(low: f32, high: f32) -> std::string::String {
    let mut bytes = [0; 128];
    // SAFETY: Both promoted doubles match the format. The nonempty output
    // remains terminated until the text has been copied.
    unsafe {
        snprintf(
            bytes.as_mut_ptr(),
            bytes.len(),
            c"[%g, %g]".as_ptr(),
            f64::from(low),
            f64::from(high),
        );
        CStr::from_ptr(bytes.as_ptr())
            .to_string_lossy()
            .into_owned()
    }
}
