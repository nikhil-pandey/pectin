//! Stage 1 fallback memory and load addresses from kernel/pack.py for 26B131.

// Stage 1 requests this BGRA framebuffer if the monitor does not answer.
const WIDTH: u64 = 1920;
const HEIGHT: u64 = 1080;
const STRIDE: u64 = 7680;
const VIDEO_BYTES: u64 = 8 * 1024 * 1024;
const _: () = assert!(STRIDE * HEIGHT <= VIDEO_BYTES);

pub fn reservations(fields: &[u64]) -> Result<[u64; 8], &'static str> {
    let [
        profile,
        physical,
        panic_size,
        el2,
        el2_bytes,
        wifi,
        bluetooth,
        radio_end,
        tree,
    ] = *fields
    else {
        return Err("Expected RAM profile and eight link parameters");
    };
    let memory = match profile {
        3 => 0xbc00_0000,
        7 => 0x1_bc00_0000,
        15 => 0x3_bc00_0000,
        _ => return Err("Unknown fallback RAM profile"),
    };

    // XNU's arm_init checks /chosen dram-size against boot_args.memSizeActual.
    // Include /pram in both so is_dram_addr selects Normal non-cacheable memory.
    // Otherwise check_for_panic_log's early bzero can fault on Device-GRE.
    // Exclude it from /memory and memSize to keep the VM from reusing its pages.
    // The fallback framebuffer sits immediately above DRAM.
    let dram = memory - VIDEO_BYTES;
    let managed = dram.checked_sub(panic_size).ok_or("Invalid panic region")?;
    let panic = physical
        .checked_add(managed)
        .ok_or("Invalid panic region")?;
    let framebuffer = physical.checked_add(dram).ok_or("Invalid framebuffer")?;
    if !panic.is_multiple_of(0x4000) {
        return Err("Unaligned panic region");
    }

    // The incoming firmware FDT and splash are below EL2. Keep the two radio
    // extents disjoint and below both XNU's physical base and the device tree.
    if el2.checked_add(el2_bytes).is_none_or(|end| end > wifi)
        || wifi >= bluetooth
        || bluetooth >= radio_end
        || radio_end > physical
        || radio_end > tree
        || panic >= framebuffer
    {
        return Err("Radio firmware reservation intersects the boot memory layout");
    }
    Ok([
        WIDTH,
        HEIGHT,
        STRIDE,
        VIDEO_BYTES,
        framebuffer,
        managed,
        panic,
        dram,
    ])
}

pub fn kernel(fields: &[u64]) -> Result<[u64; 4], &'static str> {
    let [
        arguments,
        ramdisk,
        length,
        virtual_base,
        physical,
        kernel,
        frame,
    ] = *fields
    else {
        return Err("Expected kernel, RAM disk and linked USB frame parameters");
    };
    let end = if length == 0 {
        arguments.checked_add(0x1_0000)
    } else {
        ramdisk.checked_add(length)
    };
    let reserved_end = end
        .and_then(|end| end.checked_next_multiple_of(4 * 1024 * 1024))
        .ok_or("Kernel data reservation overflow")?;
    // Stage 1 accepts RAM derived from the OTP only if /pram starts above this guard.
    let guard = reserved_end
        .checked_add(16 * 1024 * 1024)
        .ok_or("Kernel data guard overflow")?;
    let frame_pa = frame
        .checked_sub(virtual_base)
        .and_then(|offset| physical.checked_add(offset))
        .ok_or("Missing linked Apple USB MSI frame")?;
    let offset = frame_pa
        .checked_sub(kernel)
        .ok_or("Missing linked Apple USB MSI frame")?;
    Ok([reserved_end, guard, frame_pa, offset])
}
