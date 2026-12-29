//! Transfer retries and speed recovery from drivers/storage/sdhci/sdhci_bcm2712.cpp at 2a32b02.
#![forbid(unsafe_code)]

use crate::bus::{self, Health, Tuner};
use crate::card::{self, CardKey, Recovery};
use crate::command::{Host, Request};
use crate::engine;
use crate::transfer;

#[repr(C)]
pub struct Settings {
    pub mhz: u32,
    pub adma: bool,
    pub low_voltage: bool,
    pub recovering: bool,
}

pub trait Port {
    fn tuner(&self) -> &impl Tuner;
    fn admit(&self, blocks: u32) -> bool;
    fn activity(&self, active: bool);
    fn settings(&self) -> Settings;
    fn request(&self) -> engine::Request;
    fn engine(&self) -> impl engine::Port + '_;
    fn absent(&self) -> bool;
    fn removed(&self);
    fn retune_failed(&self, loops: u32);
    fn delay_us(&self, us: u32);
    fn failed(&self, adma: bool);
    fn health(&self) -> Health;
    fn publish(&self, health: Health);
    fn identity(&self) -> CardKey;
    fn begin(&self, next: u32) -> bool;
    fn initialize(&self) -> bool;
    fn finish(&self, read_only: bool);
    fn offline(&self, next: u32);
}

fn attempts(port: &impl Port, blocks: u32, settings: Settings) -> bool {
    let plan = transfer::attempts(settings.adma, blocks, settings.low_voltage, settings.mhz);
    let tuner = port.tuner();
    let host = tuner.commands();
    for attempt in plan.attempts {
        let request = port.request();
        let device = port.engine();
        let ok = if attempt.adma {
            request.adma(&device)
        } else {
            request.pio(&device)
        };
        if ok {
            return true;
        }
        host.recover();
        if port.absent() {
            port.removed();
            return false;
        }
        if plan.stop {
            // CMD12 uses R1b. Keep the response register reads even though
            // the retry proceeds regardless of command success.
            let stop = Request {
                index: 12,
                parameter: 0,
                flags: 0x1b,
            };
            stop.execute(host, Some(&mut [0; 4]), &mut []);
        }
        if attempt.retune {
            let result = bus::tune(tuner);
            if !result.tuned {
                port.retune_failed(result.loops);
            }
        }
        port.delay_us(1_000);
    }
    port.failed(settings.adma);
    false
}

fn step_down(port: &impl Port, mhz: u32) -> bool {
    let next = bus::slower(mhz);
    if next == 0 {
        return false;
    }
    let original = port.identity();
    let read_only = port.begin(next);
    // Initialization may itself transfer blocks to verify the new speed.
    // Keep only copies of the original card state across that call.
    let mut result = Recovery::Retry;
    let mut attempt = 0;
    while matches!(result, Recovery::Retry) && !port.absent() {
        attempt += 1;
        let initialized = port.initialize();
        result = card::recover(attempt, initialized, &original, port.identity());
    }
    port.finish(read_only);
    if matches!(result, Recovery::Recovered) {
        true
    } else {
        port.offline(next);
        false
    }
}

fn transfer(port: &impl Port, blocks: u32) -> bool {
    // The controller lock stabilizes these settings until reinitialization.
    let settings = port.settings();
    let recovering = settings.recovering;
    let mhz = settings.mhz;
    let ok = attempts(port, blocks, settings);
    if recovering {
        return ok;
    }
    let health = port.health().record(ok);
    port.publish(health);
    if !ok && health.too_fast() && step_down(port, mhz) {
        // Use the new transfer mode. The additional attempts belong to the
        // same command and do not increment the slot's counters again.
        return attempts(port, blocks, port.settings());
    }
    ok
}

pub fn run(port: &impl Port, blocks: u32) -> bool {
    if !port.admit(blocks) {
        return false;
    }
    port.activity(true);
    let ok = transfer(port, blocks);
    port.activity(false);
    ok
}
