use crate::native::{self, Smart};
use std::ffi::CString;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::process::ExitCode;

fn low64(page: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(page[offset..offset + 8].try_into().unwrap())
}

fn report(device: &mut Smart) -> ExitCode {
    let mut health = [0; 512];
    let mut log = [0; 512];
    let mut controller = [0; 4096];
    let mut namespace = [0; 4096];
    let status = device.read_health(&mut health);
    if status != 0 {
        eprintln!("SMARTReadData failed 0x{status:x}");
        return ExitCode::FAILURE;
    }
    println!(
        "SMARTReadData temperature_K={} warning=0x{:x} spare={} threshold={} used={} \
         read_units={} written_units={} cycles={} hours={} unsafe_shutdowns={} media_errors={}",
        u16::from_le_bytes([health[1], health[2]]),
        health[0],
        health[3],
        health[4],
        health[5],
        low64(&health, 32),
        low64(&health, 48),
        low64(&health, 112),
        low64(&health, 128),
        low64(&health, 144),
        low64(&health, 160)
    );

    let mut status = device.identify(&mut controller, 0);
    if status == 0 {
        status = device.identify(&mut namespace, 1);
    }
    let blocks = low64(&namespace, 0);
    if status != 0 || blocks == 0 {
        eprintln!("Identify failed or namespace empty 0x{status:x}");
        return ExitCode::FAILURE;
    }
    // Preserve the 40-byte, space-padded model as returned by the controller.
    let model = controller[24..64].split(|&byte| byte == 0).next().unwrap();
    let mut out = io::stdout().lock();
    let _ = out.write_all(b"model=");
    let _ = out.write_all(model);
    let _ = writeln!(out, " namespace_blocks={blocks}");
    drop(out);

    let status = device.log_page(&mut log);
    if status != 0 || log != health {
        eprintln!("GetLogPage failed or sample changed 0x{status:x}");
        return ExitCode::FAILURE;
    }
    println!("PASS SMARTReadData and GetLogPage agree across 512 bytes");
    ExitCode::SUCCESS
}

pub(super) fn run() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let [_, bsd] = args.as_slice() else {
        return ExitCode::from(2);
    };
    let name = CString::new(bsd.as_bytes()).unwrap();
    let Some(disk) = native::block_device(&name) else {
        eprintln!("No IOBlockStorageDevice for {}", bsd.to_string_lossy());
        return ExitCode::FAILURE;
    };
    if !native::capable(&disk) {
        drop(disk);
        eprintln!("{} does not advertise NVMe SMART", bsd.to_string_lossy());
        return ExitCode::FAILURE;
    }
    match Smart::open(disk) {
        Ok(mut device) => report(&mut device),
        Err(status) => {
            eprintln!("NVMe SMART plug-in unavailable 0x{status:x}");
            ExitCode::FAILURE
        }
    }
}
