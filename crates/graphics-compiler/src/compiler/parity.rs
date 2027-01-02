//! Direct comparisons with the original compute dispatch decisions in mfcs.c.

mod bindings;
mod memory;
mod pipeline;
mod plans;

#[test]
fn dispatch() {
    pipeline::creation();
    pipeline::variant_cache();
    bindings::preparation();
    bindings::completion();
    bindings::dispatch();
    memory::usage();
    memory::imageblocks();
    memory::buffers();
    plans::boxes();
    plans::submissions();
}
