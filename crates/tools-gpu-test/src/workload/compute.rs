//! V3D 7.1 compute dispatches and their CPU readback checks.

use super::*;
use crate::ffi::{GROUP_SIZE, Kernel};

pub(super) fn run(gpu: &Device) -> Result<u32, ()> {
    let add = vec_add(gpu)?;
    Ok(add + shared(gpu)?)
}

fn vec_add(gpu: &Device) -> Result<u32, ()> {
    const N: usize = 4096;
    const SCALE: f32 = 2.5;
    println!(
        "\n[12/13] CSD_VECADD 4096 threads (64 wg x 64): C[i] = A[i] * k + B[i] via SUBMIT_CSD"
    );
    let Some(pipe) = gpu.compute(Kernel::VecAdd) else {
        println!("FAIL     CSD_VECADD: compute shader compile failed");
        return Ok(1);
    };
    let mut a = gpu.buffer(c"csd_a", N)?;
    let mut b = gpu.buffer(c"csd_b", N)?;
    let mut c = gpu.buffer(c"csd_c", N)?;
    let mut uniform = gpu.buffer(c"csd_u", 1024)?;
    uniform.floats(&[SCALE]);
    for i in 0..N {
        a.words_mut()[i] = ((i % 97) as f32 * 0.25 - 10.).to_bits();
        b.words_mut()[i] = (((i * 7) % 53) as f32 * 0.5).to_bits();
    }
    c.words_mut().fill((-999f32).to_bits());
    let (ok, wall) = pipe.run(c"CSD_VECADD", &a, &b, Some((&c, &uniform)));
    if !ok {
        println!("FAIL     CSD_VECADD: submit failed");
        return Ok(1);
    }
    if gpu.offline {
        println!("         csd_vecadd encoded & submitted (offline)");
        return Ok(0);
    }
    let mut wrong = 0;
    for i in 0..N {
        let want = f32::from_bits(a.word(i)) * SCALE + f32::from_bits(b.word(i));
        let got = f32::from_bits(c.word(i));
        if (got - want).abs() > 1e-4 {
            if wrong < 6 {
                println!("         mismatch [{i}]: got {got:.6} want {want:.6}");
            }
            wrong += 1;
        }
    }
    println!(
        "         csd_vecadd: kernel {} us, wall {wall} us, {wrong} of {N} wrong",
        gpu.kernel_us()
    );
    println!("{}     CSD_VECADD", status(wrong));
    Ok(u32::from(wrong != 0))
}

fn shared(gpu: &Device) -> Result<u32, ()> {
    const N: usize = 1024;
    const WIDTH: usize = GROUP_SIZE as usize;
    println!(
        "\n[13/13] CSD_SHARED_BARRIER 1024 threads (16 wg x 64): shared memory reverse + neighbor sum across barrier"
    );
    let Some(pipe) = gpu.compute(Kernel::Shared) else {
        println!("FAIL     CSD_SHARED_BARRIER: compute shader compile failed");
        return Ok(1);
    };
    let mut input = gpu.buffer(c"csd_sh_in", N)?;
    let mut output = gpu.buffer(c"csd_sh_out", N)?;
    for (i, word) in input.words_mut().iter_mut().enumerate() {
        *word = i as u32 * 3 + 17;
    }
    output.words_mut().fill(UNWRITTEN);
    let (ok, wall) = pipe.run(c"CSD_SHARED_BARRIER", &input, &output, None);
    if !ok {
        println!("FAIL     CSD_SHARED_BARRIER: submit failed");
        return Ok(1);
    }
    if gpu.offline {
        println!(
            "         csd_shared encoded & submitted (offline, shared_size={} B/wg)",
            pipe.shared
        );
        return Ok(0);
    }
    let mut wrong = 0;
    for base in (0..N).step_by(WIDTH) {
        for lane in 0..WIDTH {
            let next = (lane + 1) % WIDTH;
            let want = input
                .word(base + WIDTH - 1 - lane)
                .wrapping_add(input.word(base + WIDTH - 1 - next));
            let i = base + lane;
            let got = output.word(i);
            if got != want {
                if wrong < 6 {
                    println!("         mismatch [{i}]: got {got} want {want}");
                }
                wrong += 1;
            }
        }
    }
    println!(
        "         csd_shared: shared_size={} B/wg, kernel {} us, wall {wall} us, {wrong} of {N} wrong",
        pipe.shared,
        gpu.kernel_us()
    );
    println!("{}     CSD_SHARED_BARRIER", status(wrong));
    Ok(u32::from(wrong != 0))
}
