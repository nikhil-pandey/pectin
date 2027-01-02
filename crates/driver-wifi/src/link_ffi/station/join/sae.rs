//! Firmware external-auth event setup from cyw43455_link.cpp at e41c679f.
use super::{Active, profile};
#[cfg(target_os = "none")]
use pectin_kernel_iokit::log_words;

impl Active<'_> {
    pub(super) fn enable_sae_events(&mut self) -> bool {
        let mut legacy = [0; 16];
        if !self.get(c"event_msgs", &mut legacy) {
            return false;
        }
        let mut mask = [0; 29];
        profile::pack_sae_events(&mut mask, &legacy);
        if !self.iovar(c"event_msgs_ext", &mask) {
            return false;
        }
        let mut active = [0; 29];
        let count = self
            .query(
                262,
                Some(c"event_msgs_ext"),
                &mut active,
                true,
                &[1, 0, 0, 25],
            )
            .unwrap_or(0);
        let valid = count > 27 && active[0] == 1 && active[2] > 23;
        let bits = if valid { active[27] >> 3 & 7 } else { 0 };
        #[cfg(target_os = "none")]
        // SAFETY: Three unsigned words for readback, count and event bits.
        unsafe {
            log_words(
                c"[pectin:wifi] SAE event mask accepted (readback=%u bytes=%u bits187-189=%u)\n",
                &[valid.into(), count as u64, bits.into()],
            )
        }
        #[cfg(native_wifi_link)]
        let _ = bits;
        true
    }

    pub(super) fn log_sae_configuration(&mut self) {
        let mut cap = [0; 768];
        let read = self.query(262, Some(c"cap"), &mut cap, true, &[]).is_some();
        let external = read
            && cap.split(|&byte| byte == 0).next().is_some_and(|words| {
                words
                    .split(|&byte| byte == b' ')
                    .any(|word| matches!(word, b"extsae" | b"sae_ext"))
            });
        let mut values = [0; 3];
        let mut mask = 0u32;
        for (index, (name, slot)) in [c"auth", c"wpa_auth", c"mfp"]
            .into_iter()
            .zip(&mut values)
            .enumerate()
        {
            let mut value = [0; 4];
            if self.get(name, &mut value) {
                *slot = u32::from_le_bytes(value);
                mask |= 1 << index;
            }
        }
        #[cfg(target_os = "none")]
        // SAFETY: The read and external flags, mask and three unsigned
        // configuration values match the six format arguments in order.
        unsafe {
            log_words(
                c"[pectin:wifi] SAE configuration (cap_read=%u external=%u read_mask=%u auth=%u wpa_auth=%x mfp=%u)\n",
                &[read.into(), external.into(), mask.into(), values[0].into(), values[1].into(), values[2].into()],
            )
        }
        #[cfg(native_wifi_link)]
        let _ = (external, mask, values);
    }
}
