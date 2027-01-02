//! Read the Stage 1 handover with aligned volatile words. The temporary
//! mapping and the later private copy have different owners and lifetimes.
use super::{Retained, State, log, sys::*};
use crate::firmware::{
    self, Mapping,
    target::{Target, TargetList},
};
use core::{
    ffi::CStr,
    mem::MaybeUninit,
    ptr, slice,
    sync::atomic::{AtomicU32, Ordering},
};
use pectin_platform_firmware::{Tree, usb::Tuning};
use pectin_platform_rp1 as rp1;

struct Copy {
    data: *mut u8,
    bytes: u32,
    capacity: usize,
}
impl Drop for Copy {
    fn drop(&mut self) {
        // SAFETY: The mapped pages have already been released. This
        // allocation was rounded up to a whole number of volatile words.
        unsafe { kpi_IOFreeData(self.data.cast(), self.capacity) }
    }
}

fn range() -> Result<Mapping, &'static CStr> {
    let chosen = Retained::chosen().ok_or(c"IODeviceTree:/chosen not found")?;
    let property = chosen.property(c"firmware-fdt");
    drop(chosen);
    let data = property
        .ok_or(c"no /chosen firmware-fdt (kernel image packed without the Stage-1 FDT handover)")?;
    // SAFETY: Validate the object's type and exact length before reading
    // its bytes. The owned OSData lives until the range has been decoded.
    unsafe {
        if kpi_OSMetaClassBase_metaCast(data.0, c"OSData".as_ptr()).is_null() {
            return Err(c"/chosen firmware-fdt is not data");
        }
        let bytes = kpi_OSData_getBytesNoCopy(data.0);
        let value = if !bytes.is_null() && kpi_OSData_getLength(data.0) == 16 {
            bytes.cast::<[u8; 16]>().as_ref()
        } else {
            None
        };
        firmware::mapping(value, 16384)
    }
}
impl Copy {
    fn read() -> Result<Self, &'static CStr> {
        let range = range()?;
        let map_error = c"could not map the firmware FDT";
        // SAFETY: Stage 1 reserved these pages outside XNU memory. Both
        // IOKit references outlive the aligned volatile reads. The checked
        // length includes the final rounded word and is at most one MiB.
        unsafe {
            let memory = Retained::owned(kpi_IOMemoryDescriptor_withPhysicalAddress(
                range.base,
                range.length,
                1,
            ))
            .ok_or(map_error)?;
            let mapping =
                Retained::owned(kpi_IOMemoryDescriptor_map(memory.0, 0)).ok_or(map_error)?;
            let va = kpi_IOMemoryMap_getVirtualAddress(mapping.0);
            if va == 0 {
                return Err(map_error);
            }
            let capacity = range.words as usize * 4;
            let data = kpi_IOMallocData(capacity).cast::<u8>();
            if data.is_null() {
                return Err(c"out of memory copying the firmware FDT");
            }
            let source = ptr::with_exposed_provenance::<u32>(va + range.offset as usize);
            for i in 0..range.words as usize {
                data.cast::<u32>()
                    .add(i)
                    .write_unaligned(source.add(i).read_volatile());
            }
            #[cfg(target_arch = "aarch64")]
            core::arch::asm!("dmb ld", options(nostack, preserves_flags));
            Ok(Self {
                data,
                bytes: range.bytes,
                capacity,
            })
        }
    }
    fn bytes(&self) -> &[u8] {
        // SAFETY: read initialized every byte of the private allocation.
        unsafe { slice::from_raw_parts(self.data, self.bytes as usize) }
    }
    fn tree(&self) -> Option<Tree<'_>> {
        Tree::from_bytes(self.bytes())
    }
}

fn allocate() -> Option<&'static mut MaybeUninit<Target<'static>>> {
    // SAFETY: An allocation either fails or is exclusive and suitably
    // aligned. Unpublished nodes are freed after the walk, and published
    // nodes remain immutable and allocated for the entire boot.
    unsafe {
        kpi_IOMallocData(size_of::<Target>())
            .cast::<MaybeUninit<Target>>()
            .as_mut()
    }
}
fn release(mut list: TargetList<'static>) {
    while let Some(node) = list {
        list = node.next.take();
        // SAFETY: The list never escaped. This detached node is returned
        // exactly once to its original allocator with its original size.
        unsafe { kpi_IOFreeData(ptr::from_mut(node).cast(), size_of::<Target>()) }
    }
}

// SAFETY: hevc_engine.cpp reads the same atomic word with acquire ordering.
#[unsafe(no_mangle)]
static pectin_boot_hevc_identity: AtomicU32 = AtomicU32::new(0);

fn hevc(tree: &Tree<'_>) {
    let mask = pectin_driver_hevc::observe(tree);
    let mut description = [0u8; 40];
    let mut reason = 0;
    if mask == 4095 {
        reason = pectin_driver_hevc::check_identity(tree, |name| {
            for (out, byte) in description
                .iter_mut()
                .zip(name.iter().copied().take(39).chain([0]))
            {
                *out = byte
            }
        })
        .err()
        .unwrap_or(0);
    }
    let valid = u32::from(mask == 4095 && reason == 0);
    // SAFETY: The platform service is a borrowed XNU singleton. Each
    // property setter copies the value or terminated string synchronously.
    unsafe {
        let platform = kpi_IOService_getPlatform();
        if !platform.is_null() && description[0] != 0 {
            kpi_IORegistryEntry_setPropStr(
                platform,
                c"Pi5HEVCSibling".as_ptr(),
                description.as_ptr().cast(),
            );
        }
        let publish = |key: &CStr, value: u32| {
            let platform = kpi_IOService_getPlatform();
            if !platform.is_null() {
                kpi_IORegistryEntry_setPropU64(platform, key.as_ptr(), value.into(), 32);
            }
        };
        publish(c"Pi5HEVCReason", reason);
        pectin_boot_hevc_identity.store(valid, Ordering::Release);
        publish(c"Pi5HEVCTreeOK", valid);
        log(
            c"[pectin:hevc] fdt=0x%x domain=%u reset=%u pisp-share=%u power/owner unknown\n",
            &[
                mask.into(),
                ((mask >> 12) & 1).into(),
                ((mask >> 13) & 1).into(),
                ((mask >> 9) & 1).into(),
            ],
        );
        publish(c"Pi5HEVCFDTMask", mask);
    }
}

pub(super) fn read(state: &mut State) -> Result<(), &'static CStr> {
    let copy = Copy::read()?;
    let mut targets = None;
    let result = state.record.collect(
        copy.bytes(),
        |text, uuid| {
            // SAFETY: The parser input includes a terminator, and the UUID
            // output holds exactly 16 exclusive bytes.
            unsafe { kpi_uuid_parse(text.as_ptr().cast(), uuid) == 0 }
        },
        &mut targets,
        allocate,
    );
    let tree = copy.tree();
    if let (Ok(()), Some(tree)) = (&result, &tree) {
        pectin_driver_sensors::discover_cooling(*tree, &mut state.fan);
        state.led = pectin_driver_power::discover_led(*tree);
        state.settings = rp1::board_settings(tree);
        let head = targets
            .as_deref_mut()
            .map_or(ptr::null_mut(), ptr::from_mut);
        // SAFETY: The two repr(C) target layouts are checked in both
        // crates. Each link was initialized by collect and remains live.
        unsafe { rp1::discover_header(tree, head.cast(), &mut state.ports) }
    }
    if !state.ports.config.valid {
        release(targets)
    }
    let mut probe = 1u32;
    // SAFETY: The boot argument parser fills one caller-owned u32.
    unsafe {
        kpi_PE_parse_boot_argn(c"pi5_hevc_probe".as_ptr(), (&raw mut probe).cast(), 4);
    }
    result?;
    if probe != 0
        && let Some(tree) = tree
    {
        hevc(&tree)
    }
    state.valid = true;
    Ok(())
}

// SAFETY: Apple USB supplies two exclusive tuning records. An early PCI
// match uses its own firmware copy without consulting startup state.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_boot_usb_interrupts(tuning: &mut [Tuning; 2]) -> u32 {
    let Ok(copy) = Copy::read() else { return 0 };
    let Some(tree) = copy.tree() else { return 0 };
    rp1::usb_interrupts(&tree, tuning)
}

// SAFETY: NVMe requests a scalar wiring flag. No mapping escapes.
#[unsafe(no_mangle)]
extern "C" fn pectin_boot_pcie1_msi() -> bool {
    Copy::read().is_ok_and(|copy| copy.tree().is_some_and(|tree| rp1::pcie1_msi(&tree)))
}

// SAFETY: Ethernet requests a scalar wiring flag. No mapping escapes.
#[unsafe(no_mangle)]
extern "C" fn pectin_boot_ethernet_interrupt() -> bool {
    Copy::read().is_ok_and(|copy| copy.tree().is_some_and(|tree| rp1::eth_interrupt(&tree)))
}
