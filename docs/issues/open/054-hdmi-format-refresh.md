# P054 · Rejected HDMI format may leave stale stream state

[Tracker](../README.md) / [Open](README.md) · Audio · Upstream `d97d442`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Inspected | Pending |

On December 28, 2026, review of [the audio engine](../../../drivers/audio/hdmi_audio_iokit.cpp) found that
`refresh_formats` ignores the pause result and resumes even if `select_format` fails. The latter updates
`g_format` and the rate before IOAudioStream accepts the format. A rejection during a monitor change could leave
the engine expecting a different channel count or rate from the stream. The [host tests](../../../tests/drivers/run_hdmi_audio_slot.sh)
cover valid formats and packet delivery. They do not establish which failures IOAudioFamily can return here.

## Next check

Trace pause, format selection, callbacks and resume on 26B131 while changing from a surround-capable sink to stereo.
Check that the active stream format, rate and DMA layout agree after each successful or rejected transition.
