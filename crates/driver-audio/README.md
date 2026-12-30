# Pectin HDMI audio driver

The [format logic](src/format.rs) enumerates signed LPCM records in channel, depth and rate order, validates
requested rates and ring ranges, and chooses speaker counts from [sink capabilities](src/sink.rs).
The [IOAudioFamily callbacks](../../drivers/audio/hdmi_audio_iokit.cpp) check PCM and stream identity
before lending a format record. Rust ignores the driver tag on input and
sets it to zero on output. The native engine checks whether a supported change can take effect.

The [HDMI driver](../../drivers/audio/hdmi_audio_bcm2712.cpp) samples the link registers under a generation
check. The [stream plan](src/stream.rs) decodes the clock, filters rates by packet capacity, and prepares the
MAI settings, HDMI InfoFrame and IEC status for a supported stream. Rust also selects the DMA request for
the chip revision. The native driver keeps ordered register access, packet publication and DMA ownership.

For each validated mix frame, [sample conversion](src/volume.rs) advances the gain once, writes the PCM buffer
and returns the HDMI samples in macOS channel order. The native writer publishes the
[encoded subframes](src/transport.rs) to the DMA ring. [Packet ownership checks](src/loan.rs) protect the
firmware's original InfoFrame during teardown.

Run `bazelisk test //crates/driver-audio:tests` for the C++ and Rust format, packet, loan and volume checks.
The slot fixture simulates hardware. Check live rate changes and teardown during the
[final Pi pass](../../docs/rust-migration.md#final-pi-verification).
