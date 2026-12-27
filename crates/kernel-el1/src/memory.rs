//! EL0 translation, direct-map accesses and instruction cache maintenance.
#![allow(
    unsafe_code,
    reason = "EL1 translation registers and live page aliases"
)]

use crate::hardware::El1;
use crate::instructions::replacement;
use core::arch::asm;
use core::ffi::c_void;
use core::ptr;

const PAGE_MASK: u64 = 0x3fff;
const NOP: u32 = 0xd503201f;

pub struct Instruction {
    pc: u64,
    pub physical: u64,
    kva: u64,
    pub word: u32,
}

pub enum Fault {
    RetryFetch,
    Unhandled,
    Abort { address: u64, syndrome: u32 },
}

type Resolve = unsafe extern "C" fn(*mut c_void, u64, i32, *mut *mut u8) -> i32;

// SAFETY: el1.py binds the XNU direct-map routine, its RAM bounds and the
// driver's first data word. Other declarations match el1_bindings.c and scalar.h.
unsafe extern "C" {
    fn xnu_phystokv(physical: u64) -> u64;
    static gphys_base: u64;
    static real_phys_size: u64;
    static mut pectin_kept_sites: *mut u64;
    safe fn el1_kept_slot(physical: u64) -> u32;
    fn el1_unused_flagm(page: *const u32, site: u32) -> i32;
    fn el1_scalar_access(
        context: *mut c_void,
        resolve: Resolve,
        address: u64,
        width: u32,
        store: i32,
        value: &mut u64,
    ) -> i32;
    fn el1_extend_load(value: u64, width: u32, operation: u32) -> u64;
}

// PAR_EL1 is per-CPU scratch state. Keep IRQ and FIQ masked from AT until
// the read of PAR_EL1, restoring the original mask in the same asm block.
macro_rules! translate {
    ($kind:literal, $address:expr) => {{
        let par: u64;
        // SAFETY: Each call names an EL1 AT operation. Address translation
        // does not dereference its input. An early output preserves DAIF.
        unsafe {
            asm!("mrs {saved}, daif", "msr daifset, #3", concat!("at ", $kind, ", {va}"),
                 "isb", "mrs {par}, par_el1", "msr daif, {saved}",
                 va = in(reg) $address, saved = out(reg) _, par = out(reg) par,
                 options(nostack))
        }
        par
    }};
}

fn physical(par: u64, va: u64) -> u64 {
    (par & 0x0000_ffff_ffff_f000) | (va & 4095)
}

// EL0 can map device memory. XNU panics if asked for its direct-map alias.
fn kernel_alias(pa: u64) -> u64 {
    // SAFETY: XNU initializes these aligned 64-bit globals before EL0 runs.
    let base = unsafe { ptr::read_volatile(&raw const gphys_base) };
    // SAFETY: Same lifetime and layout as gphys_base.
    let size = unsafe { ptr::read_volatile(&raw const real_phys_size) };
    if pa.wrapping_sub(base) >= size {
        return 0;
    }
    // SAFETY: The address is within XNU's physical RAM range.
    unsafe { xnu_phystokv(pa) }
}

fn translate_user(address: u64, write: bool) -> u64 {
    if write {
        translate!("s1e0w", address)
    } else {
        translate!("s1e0r", address)
    }
}

// DABT_EL0, IL=1, WnR and the six PAR_EL1 fault status bits (saved_state.h).
pub fn syndrome(par: u64, store: bool) -> u32 {
    (0x24 << 26) | (1 << 25) | (u32::from(store) << 6) | ((par >> 1) as u32 & 63)
}

fn fetch(pc: u64, failure: &mut u64) -> u64 {
    let par = translate!("s1e0r", pc);
    if par & 1 == 0 && physical(par, pc) != 0 {
        return physical(par, pc);
    }
    // The user fetch may have been from a JSC execute-only mapping.
    *failure = translate!("s1e1r", pc);
    if *failure & 1 != 0 {
        0
    } else {
        physical(*failure, pc)
    }
}

impl El1 {
    pub fn at_el0(&self, address: u64, write: bool) -> u64 {
        translate_user(address, write)
    }

    pub fn instruction(&self, pc: u64) -> Result<Instruction, Fault> {
        let mut failure = 0;
        let mut pa = fetch(pc, &mut failure);
        for _ in 0..4096 {
            let again = fetch(pc, &mut failure);
            if pa != 0 && again == pa {
                break;
            }
            pa = again;
        }
        if pa == 0 {
            // Retry translation and access-flag faults via XNU's normal fetch.
            return Err(match (failure >> 3) & 15 {
                1 | 2 => Fault::RetryFetch,
                _ => Fault::Unhandled,
            });
        }
        let kva = kernel_alias(pa);
        if kva == 0 || kva & 3 != 0 {
            return Err(Fault::Unhandled);
        }
        // SAFETY: The direct map provides a readable, aligned instruction word.
        let word = unsafe { read_instruction(kva) };
        Ok(Instruction {
            pc,
            physical: pa,
            kva,
            word,
        })
    }

    pub fn scalar(
        &self,
        address: u64,
        width: u32,
        store: bool,
        value: &mut u64,
    ) -> Result<(), Fault> {
        if !matches!(width, 1 | 2 | 4 | 8) {
            return Err(Fault::Unhandled);
        }
        let mut fault = Fault::Unhandled;
        // SAFETY: scalar.h accepts exactly these widths, resolves both parts
        // before access, and calls resolve synchronously with our private fault
        // slot and separate result pointer. The word is initialized for stores.
        let status = unsafe {
            el1_scalar_access(
                (&raw mut fault).cast(),
                resolve,
                address,
                width,
                store.into(),
                value,
            )
        };
        if status == 0 { Ok(()) } else { Err(fault) }
    }
}

/// # Safety
/// scalar_access lends a live, exclusive fault slot and a separately writable
/// byte-pointer slot, for one synchronous EL0 translation. Store is zero or one.
unsafe extern "C" fn resolve(
    fault: *mut c_void,
    address: u64,
    store: i32,
    result: *mut *mut u8,
) -> i32 {
    let par = translate_user(address, store != 0);
    if par & 1 != 0 {
        let syndrome = syndrome(par, store != 0);
        // SAFETY: This slot belongs exclusively to this scalar_access call.
        unsafe {
            fault
                .cast::<Fault>()
                .write(Fault::Abort { address, syndrome })
        };
        return 2;
    }
    let kva = kernel_alias(physical(par, address));
    // SAFETY: scalar.h owns this out-parameter and uses the direct-map alias
    // only when non-null, for the aligned access or current byte span.
    unsafe { result.write(kva as *mut u8) };
    i32::from(kva == 0)
}

pub fn extend_load(value: u64, width: u32, operation: u32) -> u64 {
    // SAFETY: Limit the sign-bit shift in scalar.h to 0..63.
    unsafe { el1_extend_load(value, width.clamp(1, 8), operation) }
}

pub fn barrier() {
    // SAFETY: Order the emulated RCpc access in the inner shareable domain.
    unsafe { asm!("dmb ish", options(nostack)) };
}

pub fn invalidate() {
    // SAFETY: EL1 may invalidate all I-cache aliases in the shareable domain.
    unsafe { asm!("ic ialluis", "dsb ish", "isb", options(nostack)) }
}

/// Pages can also be accessed through concurrent user and assembly aliases.
/// Do not create Rust references into those pages, even for a single word.
///
/// # Safety
/// kva must name an aligned instruction in a readable direct-map page.
unsafe fn read_instruction(kva: u64) -> u32 {
    let word: u32;
    // SAFETY: One naturally aligned load works even on a read-only alias.
    unsafe {
        asm!("ldr {word:w}, [{kva}]", word = out(reg) word, kva = in(reg) kva, options(nostack))
    }
    word
}

/// # Safety
/// The CPU implements FEAT_LSE and kva is a writable, aligned direct-map word.
#[target_feature(enable = "lse")]
unsafe fn replace_flag(kva: u64, expected: u32) -> bool {
    let observed: u32;
    // SAFETY: Atomically change only the instruction that was analyzed.
    // The caller publishes any replacement through both caches.
    unsafe {
        asm!("cas {old:w}, {nop:w}, [{kva}]", old = inout(reg) expected => observed,
             nop = in(reg) NOP, kva = in(reg) kva, options(nostack))
    }
    observed == expected
}

impl Instruction {
    // Reread even the first word, as another thread may have changed the code.
    pub fn words(&self, single_step: bool) -> impl Iterator<Item = u32> + '_ {
        let bytes = if single_step {
            4
        } else {
            4096 - (self.pc & 4095)
        };
        (0..bytes).step_by(4).map(|offset| {
            // SAFETY: The aligned instruction and its direct-map alias share
            // the low 12 bits. Every load stays in this translated 4 KiB span.
            unsafe { read_instruction(self.kva + offset) }
        })
    }

    pub fn rewrite_page(&self) -> bool {
        let page = self.kva & !PAGE_MASK;
        if translate!("s1e1w", page) & 1 != 0 {
            return false;
        }
        for offset in (0..0x4000).step_by(4) {
            // SAFETY: The EL1 probe covers this complete 16 KiB aligned page.
            // No exclusive reference is formed to concurrently executing code.
            let word = unsafe { read_instruction(page + offset) };
            let new = replacement(word);
            if word != new {
                // SAFETY: The probe also grants write access to this aligned word.
                unsafe {
                    asm!("str {new:w}, [{kva}]", new = in(reg) new, kva = in(reg) page + offset, options(nostack))
                }
            }
        }
        for offset in (0..0x4000).step_by(64) {
            // SAFETY: Clean each line of the same direct-map page to PoU.
            unsafe { asm!("dc cvau, {}", in(reg) page + offset, options(nostack)) };
        }
        // SAFETY: Complete all cleans before invalidating I-cache aliases.
        unsafe { asm!("dsb ish", options(nostack)) };
        invalidate();
        true
    }

    pub fn drop_unused_flag(&self) {
        // SAFETY: The driver's aligned first word is initially null. The
        // published table lives until shutdown and is shared with fast_path.S.
        let table = unsafe { ptr::read_volatile(&raw const pectin_kept_sites) };
        if table.is_null() {
            return;
        }
        let kept = table.wrapping_add(el1_kept_slot(self.physical) as usize);
        let previous: u64;
        // SAFETY: kept_slot masks into the driver's 16384 aligned words.
        // Use the same single-word accesses as fast_path.S. A stale slot
        // only requests another analysis and publishes no other data.
        unsafe { asm!("ldr {}, [{}]", out(reg) previous, in(reg) kept, options(nostack)) }
        if previous == self.physical {
            return;
        }
        let page = (self.kva & !PAGE_MASK) as *const u32;
        let index = ((self.kva & PAGE_MASK) >> 2) as u32;
        if translate!("s1e0w", self.pc) & 1 == 0
            // SAFETY: index is in bounds and the current page is readable.
            || unsafe { el1_unused_flagm(page, index) } == 0
            || translate!("s1e1w", self.kva) & 1 != 0
        {
            // SAFETY: The driver keeps the table writable through shutdown.
            unsafe { asm!("str {}, [{}]", in(reg) self.physical, in(reg) kept, options(nostack)) }
            return;
        }
        // SAFETY: Cortex-A76 supports LSE. The EL1 probe verified write access
        // to this aligned direct-map word, which is still mapped for this trap.
        if unsafe { replace_flag(self.kva, self.word) } {
            // SAFETY: Publish the replaced word before invalidating aliases.
            unsafe { asm!("dc cvau, {}", "dsb ish", in(reg) self.kva, options(nostack)) };
            invalidate();
        }
    }
}
