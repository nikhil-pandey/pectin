# P109 · Shared GPU fault can change before retirement

[Tracker](../README.md) / [Open](README.md) · GPU · Seen at `3e0a65b`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

In [the V3D driver](../../../drivers/gpu/v3d71_hw.cpp), `worker_thread` clears `g.fault` before taking
`g.hw_lock`. After releasing the lock it finishes cache work and unpins buffers before reading the fault for a
failed job. A direct `submit_tfu` can call `note_fault` under the hardware lock in either interval. The
worker could clear a direct failure or attribute the wrong fault to a queued job. The same accesses predate
the [Rust queue changes](../../../crates/driver-gpu/src/queue.rs). No incorrect result was observed on hardware.

Check ownership of the fault across direct and queued work, including cancelled jobs that skip the hardware
lock. In the final Pi pass, compare completion history, per-fault counters and wakeups during concurrent
submission and recovery. Include both single jobs and render/compute pairs.
