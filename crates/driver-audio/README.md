# Pectin HDMI audio driver

The [format logic](src/format.rs) enumerates signed LPCM records in channel, depth and rate order, validates
requested rates and ring ranges, and chooses speaker counts from [sink capabilities](src/sink.rs).
The [IOAudioFamily callbacks](../../drivers/audio/hdmi_audio_iokit.cpp) check PCM and stream identity
before lending a format record. Rust ignores the driver tag on input and sets it to zero on output.
A supported request for the current format succeeds while playing. A different supported format requires
the engine to pause first.

The [watchdog](src/transport.rs) arms for 100 ms with DMA interrupts or 4 ms when polling. On a polled
ring wrap it computes the elapsed time from the new frame, including a wrap to frame zero. The native
timer converts nanoseconds to absolute time, publishes progress and samples the last progress timestamp
again. An interrupt can have published a newer time. A link change stops the stream immediately, and an
unchanged position times out after 64 ms.

The [HDMI driver](../../drivers/audio/hdmi_audio_bcm2712.cpp) samples the link registers under a generation
check. The [stream plan](src/stream.rs) decodes the clock, filters rates by packet capacity, and prepares the
MAI settings, HDMI InfoFrame and IEC status for a supported stream. Rust also selects the DMA request for
the chip revision. The native driver keeps ordered register access, packet publication and DMA ownership.

The twelve compile-time cases from the [slot fixture](../../tests/drivers/hdmi_audio_slot_test.cpp) at
`1c288223` check the MAI control words and channel maps in [format.rs](src/format.rs) and the C0 and D0 DMA requests
in [stream.rs](src/stream.rs). Rust also checks each six-bit MAI threshold and the DMA4 policy mask.
The MIT-licensed `drivers/display/mai_positions.hpp` and `drivers/audio/dma4_channel.hpp` supplied the remaining
native register fields. The nine-word packet layout from `drivers/audio/audio_image.hpp` remains in
[hdmi_audio_format.hpp](../../drivers/audio/hdmi_audio_format.hpp).

For each validated mix frame, [sample conversion](src/volume.rs) advances the gain once, writes the PCM buffer
and returns the HDMI samples in macOS channel order. The native writer publishes the
[encoded subframes](src/transport.rs) to the DMA ring. [Packet ownership checks](src/loan.rs) protect the
firmware's original InfoFrame during teardown. Rust keeps both nine-word snapshots under the display lock
and validates each reported change against the link generation. The native caller still confirms each write.

Run `bazelisk test //crates/driver-audio:tests` for [format negotiation](src/format/tests.rs),
[restoration](src/loan/tests.rs), the simulated hardware slot and the
[direct volume workload](src/volume/tests.rs). It compares integer PCM conversion with an independent
floating-point calculation across all three depths.
The slot fixture simulates hardware. Check live rate changes and teardown during the
[final Pi pass](../../docs/rust-migration.md#final-pi-verification).
