//! Exercise the same startup methods and retained target records as the kernel.
use crate::startup;
use core::ffi::CStr;
pub(super) fn init() {
    // SAFETY: One invocation per process, after installing the FDT mapping.
    unsafe { startup::initialize() };
    let ports = startup::ports();
    let mut next = ports.targets;
    // SAFETY: The driver owns the complete immutable list, including copies
    // of the names that must survive the release of the firmware buffer.
    while let Some(target) = unsafe { next.as_ref() } {
        next = target.next;
        if target.compatible[0] == 0 {
            continue;
        }
        let bus = if target.spi { "spi" } else { "i2c" };
        let address = target.address;
        let clock = if target.spi {
            ports.config.spi_hz[address as usize]
        } else {
            ports.config.i2c_hz
        };
        if clock == 0 {
            continue;
        }
        let name = CStr::from_bytes_until_nul(&target.compatible).unwrap();
        std::println!(
            "target {bus} {address} {} hz={} mode={}",
            name.to_string_lossy(),
            target.hz,
            target.mode
        );
    }

    std::println!(
        "[harness] recorded={}",
        u8::from(startup::recorded().is_some())
    );
    if let Some(charge) = startup::charge() {
        std::println!("[harness] rtc charge {charge} uV");
    }
    for port in 0..2 {
        if let Some(node) = startup::audio(port, 10) {
            std::println!("[harness] HDMI{port} audio DREQ {}", node.dma_request & 31);
        }
    }
    let mut label = [0; 80];
    // SAFETY: Startup owns the record, the label is exclusive, and the
    // scripted dictionary is a permanent fixture tag.
    unsafe {
        if !startup::root_matching(label.as_mut_ptr(), label.len()).is_null() {
            let label = CStr::from_ptr(label.as_ptr());
            std::println!(
                "[harness] keystore matching label {}",
                label.to_string_lossy()
            );
        }
    }
}
