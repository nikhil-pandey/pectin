//! Stage 1 from kernel/pack.py at 4bdb1a2, including the patches ported at cc34ed2.

use crate::boot_args::SERIAL_SUFFIX;
use crate::layout::align64;

/// The validated payload and its copy instructions share a destination.
pub struct Transfer<'a> {
    pub name: &'a str,
    pub start: u64,
    pub limit: u64,
    pub length: u64,
    pub code: String,
}

fn timebase(tree: u64, frequency: u64, offsets: &[u64; 9]) -> Result<String, &'static str> {
    // The root clock is 32 bits. Each of four CPUs has two 64-bit frequencies.
    // The MMU is off, so emit aligned word stores and clear each high word.
    let mut stores = Vec::with_capacity(17);
    for (index, offset) in offsets.iter().enumerate() {
        stores.push(format!(
            "    ldr     x1, ={offset:#x}\n    str     w3, [x9, x1]"
        ));
        if index != 0 {
            let high = offset.checked_add(4).ok_or("Clock offset overflow")?;
            stores.push(format!(
                "    ldr     x1, ={high:#x}\n    str     wzr, [x9, x1]"
            ));
        }
    }
    Ok(format!(
        include_str!("../native/timebase.S.in"),
        tree = tree,
        frequency = frequency,
        stores = stores.join("\n"),
    ))
}

fn identity(
    tree: u64,
    arguments: u64,
    physical: u64,
    buffer: u64,
    mailbox: u64,
    fields: &[u64],
) -> Result<[String; 4], &'static str> {
    // Without the OTP query, Stage 1 leaves the packed identity and memory unchanged.
    if fields.is_empty() {
        return Ok(Default::default());
    }
    let [
        dynamic,
        framebuffer_size,
        panic_size,
        guard,
        serial,
        mlb,
        unique_id,
        die,
        chip,
        board,
        dram,
        memory,
        panic,
        framebuffer,
        seed,
    ] = *fields
    else {
        return Err("Expected identity settings and eleven device tree offsets");
    };
    let query = include_str!("../native/query_identity.S.in").to_string();
    let patch = format!(include_str!("../native/patch_identity.S.in"), tree = tree);
    let ram = match dynamic {
        0 => format!(
            include_str!("../native/static_ram.S.in"),
            arguments = arguments,
            tree = tree,
            dram = dram,
        ),
        1 => format!(
            include_str!("../native/dynamic_ram.S.in"),
            physical = physical,
            framebuffer_size = framebuffer_size,
            panic_size = panic_size,
            guard = guard,
            arguments = arguments,
            tree = tree,
            dram = dram,
            memory_size = memory.checked_add(8).ok_or("Memory offset overflow")?,
            panic = panic,
            framebuffer = framebuffer,
        ),
        _ => return Err("Invalid dynamic RAM setting"),
    };
    let helpers = format!(
        include_str!("../native/identity.S.in"),
        buffer = buffer,
        mailbox = mailbox,
        tree = tree,
        unique_id = unique_id,
        die = die,
        chip = chip,
        board = board,
        serial = serial,
        mlb = mlb,
        seed = seed,
    );
    Ok([query, patch, ram, helpers])
}

/// Interleave the startup patches and copy instructions before the parent assembles the prefix.
pub fn source(
    image_size: u64,
    ramdisk_size: u64,
    transfers: &[Transfer<'_>],
    fields: &[u64],
) -> Result<String, &'static str> {
    let [el2, records, tree, arguments, kernel, wifi, bluetooth] = transfers else {
        return Err("Expected seven Stage 1 payloads");
    };
    if !transfers.iter().map(|transfer| transfer.name).eq([
        "el2",
        "records",
        "tree",
        "arguments",
        "kernel",
        "wifi",
        "bluetooth",
    ]) {
        return Err("Unexpected Stage 1 payload order");
    }
    let Some((
        &[
            console,
            debug_uart,
            buffer,
            mailbox,
            physical,
            ramdisk_source,
            reserved_end,
        ],
        fields,
    )) = fields.split_first_chunk()
    else {
        return Err("Expected Stage 1 link addresses");
    };
    let Some((
        &[
            serial_slot,
            usb_ranges,
            uart_reg,
            serial_device,
            offset,
            frequency,
        ],
        fields,
    )) = fields.split_first_chunk()
    else {
        return Err("Expected boot argument and device tree locations");
    };
    let Some((clocks, fields)) = fields.split_first_chunk() else {
        return Err("Expected nine clock offsets");
    };
    let fdt = format!(
        include_str!("../native/firmware_fdt.S.in"),
        tree = tree.start,
        offset = offset,
        el2 = el2.start,
    );
    let timer = timebase(tree.start, frequency, clocks)?;
    let [query, identity_patch, ram, helpers] = identity(
        tree.start,
        arguments.start,
        physical,
        buffer,
        mailbox,
        fields,
    )?;
    let location = |offset| {
        tree.start
            .checked_add(offset)
            .ok_or("Tree address overflow")
    };
    let usb_parent = location(usb_ranges)?
        .checked_add(12)
        .ok_or("USB range overflow")?;
    let slot = arguments
        .start
        .checked_add(serial_slot)
        .ok_or("Serial slot overflow")?;
    Ok(format!(
        include_str!("../native/stage1.S.in"),
        image_size = image_size,
        el2 = el2.start,
        el2_end = el2.limit,
        console = console,
        debug_uart = debug_uart,
        buffer = buffer,
        mailbox = mailbox,
        query = query,
        copy_el2 = el2.code,
        copy_records = records.code,
        copy_tree = tree.code,
        uart_reg = location(uart_reg)?,
        serial_name = location(serial_device)?,
        serial_end = u16::from_le_bytes(*b"al"),
        identity_patch = identity_patch,
        fdt = fdt,
        usb_parent = usb_parent,
        bus = 1_u64 << 36,
        timer = timer,
        copy_arguments = arguments.code,
        slot = slot,
        ram = ram,
        copy_kernel = kernel.code,
        kernel = kernel.start,
        kernel_size = kernel.length,
        ramdisk_size = ramdisk_size,
        ramdisk_source = ramdisk_source,
        // The RAM disk begins at the exclusive limit of the boot arguments.
        ramdisk = arguments.limit,
        ramdisk_copy = align64(ramdisk_size)?,
        arguments = arguments.start,
        copy_wifi = wifi.code,
        copy_bluetooth = bluetooth.code,
        physical = physical,
        reserved_end = reserved_end,
        helpers = helpers,
        serial_suffix = str::from_utf8(SERIAL_SUFFIX).map_err(|_| "Invalid serial suffix")?,
    ))
}
