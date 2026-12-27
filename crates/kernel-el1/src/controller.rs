//! 26B131 interrupt routing. Only the acknowledged token determines the
//! owner, since a higher priority IRQ can overtake the timer after a peek.
use crate::hardware::{Cpu, Distributor, El1, Owner, claim_locally, owner_of};

const ID_MASK: u32 = 1023;
const VIRTUAL_TIMER: u32 = 27;

pub fn shared(distributor: Option<Distributor>, lines: u32) {
    if let Some(bank) = distributor {
        bank.configure(lines);
        El1::commit();
    }
}

pub fn banked(distributor: Option<Distributor>, cpu: Option<Cpu>) {
    Distributor::configure_local(distributor, cpu);
    El1::commit();
}

pub fn init(el1: &El1) -> i32 {
    if el1.has_gicv3() {
        return 0;
    }
    if let (Some(distributor), Some(cpu)) = (el1.distributor(), el1.interface()) {
        distributor.enable();
        banked(Some(distributor), Some(cpu));
        el1.crumb(
            0x6100,
            distributor.distributor_status(),
            cpu.interface_status(),
        );
    }
    1
}

pub fn acknowledge(el1: &El1) -> u64 {
    if el1.has_gicv3() {
        return el1.read_iar();
    }
    u64::from(el1.interface().map_or(ID_MASK, Cpu::acknowledge))
}

pub fn finish(el1: &El1, token: u64) {
    if el1.has_gicv3() {
        el1.write_eoir(token);
    } else if let Some(cpu) = el1.interface() {
        cpu.complete(token as u32);
    }
}

pub fn irq(el1: &El1) -> u64 {
    let controller = el1.controller();
    if el1.has_gicv3() {
        return controller;
    }
    let Some(cpu) = el1.interface() else {
        return controller;
    };
    let hint = cpu.peek() & ID_MASK;
    if !claim_locally(controller != 0, hint) {
        return controller;
    }
    if hint != VIRTUAL_TIMER {
        el1.crumb(0x6200, hint.into(), cpu.control().into());
    }

    let token = cpu.acknowledge();
    let owner = owner_of(controller != 0, token);
    if owner == Owner::Spurious {
        return 0;
    }
    if owner == Owner::Clock {
        el1.signal_clock(token);
    }
    cpu.complete(token);
    if owner != Owner::Redeliver {
        return 0;
    }
    if let Some(bank) = el1.distributor() {
        bank.redeliver(token);
        El1::commit();
    } else {
        el1.crumb(0x6400, token.into(), 0);
    }
    controller
}
