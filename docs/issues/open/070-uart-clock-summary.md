# P070 · UART clock summary loses the highest frequency counter

[Tracker](../README.md) / [Open](README.md) · Diagnostics · Kernel logging · Seen at `936d255`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | 4 GB reproduced, correction pending |

The [governor](https://github.com/nikhil-pandey/pectin/blob/f481b7f9964a3e7f6d1d07e576f8e8fe35358f68/platform/bcm2712/vc_mailbox.cpp) sends load, clocks, temperature, power readings
and all time-in-state counters in one `dvfs_summary` call through [klog](../../../kernel/runtime/vma2_kpi.hpp).
The UART output loses the last counters and the newline. This prevents a serial-only investigation from
measuring the time spent at the highest clock and can join the following message to the summary.

## Verification on December 27, 2026

On a 4 GB Pi 5 running macOS 27.2.1 (26B131), the governor offered ten levels from 1,500 to 2,400 MHz.
All eight summaries in one raw serial recording lacked the `2400:` counter. A subsequent
[pctl recording](../../../crates/tools-lab/README.md) also lacked it in all 13 summaries. Ten ended at
255 bytes and three continued with unrelated messages. No later fragment contained the missing counter.
`Pi5CPUTimeInStateSeconds` in IORegistry contained all ten levels. The precise truncation point within the
logging path remains unverified.

## Next check

Compare the formatted output with a raw [UART capture](../../uart.md) and IORegistry. Check a bounded
summary and a separate, clearly labelled counter record, including long-running counters and the maximum
supported number of levels. Each record should terminate cleanly, leave the next message intact and account
for every frequency exactly once per summary. Compare closely timed counter readings to allow for updates
between publication and logging.
