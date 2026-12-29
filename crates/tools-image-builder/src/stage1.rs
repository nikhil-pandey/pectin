//! Device tree and boot argument patches from kernel/pack.py at cc34ed2.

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

fn identity(tree: u64, fields: &[u64]) -> Result<[String; 4], &'static str> {
    // Without the OTP query, Stage 1 leaves the packed identity and memory unchanged.
    if fields.is_empty() {
        return Ok(Default::default());
    }
    let [
        dynamic,
        physical,
        framebuffer_size,
        panic_size,
        guard,
        arguments,
        buffer,
        mailbox,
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

/// Return snippets in their order of appearance in the Stage 1 startup code.
pub fn patches(fields: &[u64]) -> Result<[String; 6], &'static str> {
    let Some((&[tree, offset, el2, frequency], fields)) = fields.split_first_chunk() else {
        return Err("Expected tree address, firmware FDT offset, EL2 address and clock frequency");
    };
    let Some((clocks, fields)) = fields.split_first_chunk() else {
        return Err("Expected nine clock offsets");
    };
    let fdt = format!(
        include_str!("../native/firmware_fdt.S.in"),
        tree = tree,
        offset = offset,
        el2 = el2,
    );
    let timer = timebase(tree, frequency, clocks)?;
    let [query, patch, ram, helpers] = identity(tree, fields)?;
    Ok([query, patch, fdt, timer, ram, helpers])
}
