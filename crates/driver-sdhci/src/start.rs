//! Initialization, activation and identification from sdhci_bcm2712.cpp at cf1ce10.
#![forbid(unsafe_code)]

use crate::bus::{self, Tuner};
use crate::card;
use crate::command::{Host, Request};
use crate::transfer;
use core::ffi::CStr;

const RESPONSE_48: u32 = 0x1a;
const RESPONSE_136: u32 = 9;
const RESPONSE_BUSY: u32 = 0x1b;
const RESPONSE_NO_CRC: u32 = 2;

#[repr(C)]
pub struct PowerReport {
    pub ms: u64,
    pub attempts: u32,
    pub cmd55_failures: u32,
    pub acmd41_failures: u32,
    pub ocr: u32,
    pub v2: bool,
    pub ready: bool,
}

#[repr(C)]
pub struct Identification {
    pub cid3: u32,
    pub cid2: u32,
    pub version: u32,
}

#[repr(C)]
pub struct ModeRequest {
    pub requested: i32,
    pub speed_limit: u32,
    pub low_voltage: bool,
}

pub trait Port: bus::Port {
    fn now(&self) -> u64;
    fn delay(&self, us: u32);
    fn failed(&self, index: u32);
    fn report(&self, result: PowerReport);
    fn high_capacity(&self, enabled: bool);
    fn switch_voltage(&self) -> bool;
    fn voltage_ready(&self, ocr: u32);
    fn cid(&self, words: &[u32; 4]);
    fn rca(&self, address: u32);
    fn capacity(&self, bytes: u64, blocks: u64);
    fn wide(&self);
    fn scr(&self, bytes: &[u8; 8], counted: bool);
    fn speed(&self, class: u8);
    fn disable_uhs(&self) -> bool;
    fn begin_pass(&self, allow_1v8: bool) -> bool;
    fn mode_request(&self) -> ModeRequest;
    fn publish(&self, id: Identification, name: Option<&'static CStr>, mhz: u32);
    fn report_retry(&self, no_response: bool);
    fn power_off(&self);
    fn finish(&self, ok: bool, ms: u64);
}

enum Failure {
    Cmd0,
    NoResponse,
    Other,
}

fn send(host: &impl Host, index: u32, parameter: u32, flags: u32, reply: &mut [u32; 4]) -> bool {
    Request {
        index,
        parameter,
        flags,
    }
    .execute(host, Some(reply), &mut [])
}

fn activate(port: &impl Port, allow_1v8: bool, reply: &mut [u32; 4]) -> Result<bool, Failure> {
    let tuner = port.tuner();
    let host = tuner.commands();
    let reset = Request {
        index: 0,
        parameter: 0,
        flags: 0,
    };
    if !reset.execute(host, None, &mut []) {
        port.failed(0);
        return Err(Failure::Cmd0);
    }
    port.delay(2000);

    let cmd8 = send(host, 8, 0x1aa, RESPONSE_48, reply);
    let request = card::power_request(cmd8, reply[0], allow_1v8);
    let mut attempts = 0u32;
    let mut cmd55_failures = 0u32;
    let mut acmd41_failures = 0u32;
    let mut ocr = 0;
    let start = port.now();
    let end = tuner.deadline(1_000_000);
    let power = loop {
        attempts = attempts.wrapping_add(1);
        if !send(host, 55, 0, RESPONSE_48, reply) {
            cmd55_failures = cmd55_failures.wrapping_add(1);
        } else if send(host, 41, request.argument, RESPONSE_NO_CRC, reply) {
            ocr = reply[0];
        } else {
            acmd41_failures = acmd41_failures.wrapping_add(1);
        }
        let power = card::power_status(ocr, request.v2, allow_1v8, attempts, cmd55_failures);
        if power.ready || tuner.expired(end) {
            break power;
        }
        port.delay(2000);
    };
    port.report(PowerReport {
        ms: port.now().wrapping_sub(start) / 1000,
        attempts,
        cmd55_failures,
        acmd41_failures,
        ocr,
        v2: request.v2,
        ready: power.ready,
    });
    if !power.ready {
        return Err(if power.no_response {
            Failure::NoResponse
        } else {
            Failure::Other
        });
    }
    port.high_capacity(power.high_capacity);
    if power.switch_1v8 {
        if !send(host, 11, 0, RESPONSE_48, reply) || !port.switch_voltage() {
            port.failed(11);
            return Err(Failure::Other);
        }
        port.voltage_ready(ocr);
    }
    Ok(power.high_capacity)
}

// Preserve partial publication on failure. A successful CMD2 updates the
// CID even if the address or card-specific data cannot subsequently be read.
fn identify(port: &impl Port, allow_1v8: bool) -> Result<Identification, Failure> {
    let mut reply = [0; 4];
    let high_capacity = activate(port, allow_1v8, &mut reply)?;
    if !port.time_left(c"CMD2") {
        return Err(Failure::Other);
    }
    let host = port.tuner().commands();
    let required = |index, parameter, flags, words: &mut [u32; 4]| {
        if send(host, index, parameter, flags, words) {
            Ok(())
        } else {
            port.failed(index);
            Err(Failure::Other)
        }
    };
    required(2, 0, RESPONSE_136, &mut reply)?;
    let [_, _, cid2, cid3] = reply;
    port.cid(&reply);
    required(3, 0, RESPONSE_48, &mut reply)?;
    let address = reply[0] & 0xffff_0000;
    port.rca(address);
    required(9, address, RESPONSE_136, &mut reply)?;
    let version = transfer::version(reply[3]);
    let bytes = transfer::capacity(reply[1], reply[2], reply[3]);
    port.capacity(bytes, bytes / 512);
    required(7, address, RESPONSE_BUSY, &mut reply)?;

    if send(host, 55, address, RESPONSE_48, &mut reply) && send(host, 6, 2, RESPONSE_48, &mut reply)
    {
        port.wide();
    }
    if !high_capacity {
        send(host, 16, 512, RESPONSE_48, &mut reply);
    }

    // Optional reads use independent APP_CMD prefixes. Always attempt SD
    // Status even when the configuration register could not be read.
    let mut read = |index, bytes: &mut [u8]| {
        send(host, 55, address, RESPONSE_48, &mut reply)
            && Request {
                index,
                parameter: 0,
                flags: 0x3a,
            }
            .execute(host, None, bytes)
    };
    let mut scr = [0; 8];
    if read(51, &mut scr) {
        port.scr(&scr, scr[3] & 2 != 0);
    }
    let mut status = [0; 64];
    if read(13, &mut status) {
        port.speed(status[8]);
    }
    Ok(Identification {
        cid3,
        cid2,
        version,
    })
}

fn pass(port: &impl Port, allow_1v8: bool) -> Result<(), Failure> {
    if !port.begin_pass(allow_1v8) || !bus::clock(port, 400_000) {
        return Err(Failure::Other);
    }
    let id = identify(port, allow_1v8)?;
    if !port.time_left(c"bus speed switch") {
        return Err(Failure::Other);
    }
    let request = port.mode_request();
    let (name, mhz) = bus::negotiate(
        port,
        request.low_voltage,
        request.requested,
        request.speed_limit,
    );
    // Keep any reported mode name even if its final clock failed.
    port.publish(id, name, mhz);
    if mhz == 0 {
        Err(Failure::Other)
    } else {
        Ok(())
    }
}

// The initial probe and each speed reduction enter with the slot locked.
// A speed reduction sets recovering before calling us. Verification reads
// in that pass can retry commands but cannot start another initialization.
pub fn initialize(port: &impl Port) -> bool {
    let start = port.now();
    let ok = if port.disable_uhs() {
        pass(port, false).is_ok()
    } else {
        match pass(port, true) {
            Ok(()) => true,
            // CMD0, CMD8 and CMD55 already ran at 3.3 V and 400 kHz.
            Err(Failure::Cmd0) => false,
            Err(Failure::NoResponse) => {
                port.report_retry(true);
                false
            }
            Err(Failure::Other) => {
                port.report_retry(false);
                pass(port, false).is_ok()
            }
        }
    };
    if !ok {
        port.power_off();
    }
    port.finish(ok, port.now().wrapping_sub(start) / 1000);
    ok
}
