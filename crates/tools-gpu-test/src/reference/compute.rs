//! Original CSD dispatches. Each call retains its own buffers until submission completes.

use crate::ffi::{Device, GROUP_SIZE, Kernel};

pub(super) fn run(gpu: &Device) -> Result<u32, ()> {
    Ok(add(gpu)? + shared(gpu)?)
}

fn add(gpu: &Device) -> Result<u32, ()> {
    println!(
        "\n[12/13] CSD_VECADD 4096 threads (64 wg x 64): C[i] = A[i] * k + B[i] via SUBMIT_CSD"
    );
    let Some(pipeline) = gpu.compute(Kernel::VecAdd) else {
        println!("FAIL     CSD_VECADD: compute shader compile failed");
        return Ok(1);
    };
    let mut a = gpu.buffer(c"csd_a", 4096)?;
    let mut b = gpu.buffer(c"csd_b", 4096)?;
    let mut c = gpu.buffer(c"csd_c", 4096)?;
    let mut u = gpu.buffer(c"csd_u", 1024)?;
    u.floats(&[2.5]);
    for i in 0..4096 {
        a.words_mut()[i] = ((i % 97) as f32 * 0.25 - 10.).to_bits();
        b.words_mut()[i] = (((i * 7) % 53) as f32 * 0.5).to_bits();
        c.words_mut()[i] = (-999f32).to_bits();
    }
    if !pipeline.run(c"CSD_VECADD", &a, &b, Some((&c, &u))).0 {
        println!("FAIL     CSD_VECADD: submit failed");
        return Ok(1);
    }
    println!("         csd_vecadd encoded & submitted (offline)");
    Ok(0)
}

fn shared(gpu: &Device) -> Result<u32, ()> {
    println!(
        "\n[13/13] CSD_SHARED_BARRIER 1024 threads (16 wg x 64): shared memory reverse + neighbor sum across barrier"
    );
    let Some(pipeline) = gpu.compute(Kernel::Shared) else {
        println!("FAIL     CSD_SHARED_BARRIER: compute shader compile failed");
        return Ok(1);
    };
    const THREADS: usize = 16 * GROUP_SIZE as usize;
    let mut input = gpu.buffer(c"csd_sh_in", THREADS)?;
    let mut output = gpu.buffer(c"csd_sh_out", THREADS)?;
    for i in 0..THREADS {
        input.words_mut()[i] = i as u32 * 3 + 17;
        output.words_mut()[i] = 0xdeadbeef;
    }
    if !pipeline.run(c"CSD_SHARED_BARRIER", &input, &output, None).0 {
        println!("FAIL     CSD_SHARED_BARRIER: submit failed");
        return Ok(1);
    }
    println!(
        "         csd_shared encoded & submitted (offline, shared_size={} B/wg)",
        pipeline.shared
    );
    Ok(0)
}
