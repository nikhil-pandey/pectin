# Pectin HDMI audio driver

The [format logic](src/format.rs) matches signed LPCM records, validates requested rates and ring ranges,
and chooses speaker counts from [sink capabilities](src/sink.rs).
The [IOAudioFamily callbacks](../../drivers/audio/hdmi_audio_iokit.cpp) check PCM and stream identity
before lending a format record. Rust ignores the driver tag on input and
sets it to zero on output. The native engine checks whether a supported change can take effect.

The [HDMI driver](../../drivers/audio/hdmi_audio_bcm2712.cpp) owns clocks, register access, packet publication
and DMA. Rust provides [sample conversion](src/volume.rs), [subframe and DMA calculations](src/transport.rs)
and [packet ownership checks](src/loan.rs).

Run `bazelisk test //crates/driver-audio:tests` for the C++ and Rust format, packet, loan and volume checks.
The slot fixture simulates hardware. Check live rate changes and teardown during the
[final Pi pass](../../docs/rust-migration.md#final-pi-verification).
