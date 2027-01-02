//! The boot descriptor, copied firmware tree and the single-board NVRAM format.
#[cfg(any(test, target_os = "none"))]
use core::mem::MaybeUninit;
#[cfg(any(test, target_os = "none"))]
use pectin_platform_firmware::property;

// The Wi-Fi image ends before the Bluetooth HCD at 0x42ef0000.
#[cfg(any(test, target_os = "none"))]
pub const ADDRESS: u32 = 0x42e0_0000;
#[cfg(any(test, target_os = "none"))]
const CAPACITY: u32 = 0x42ef_0000 - ADDRESS;

#[cfg(target_os = "none")]
pub fn tree_location(property: &[u8]) -> Option<(u64, u32)> {
    let property: &[u8; 16] = property.try_into().ok()?;
    let [low, high, size, reserved] = property
        .as_chunks::<4>()
        .0
        .first_chunk::<4>()?
        .map(u32::from_le_bytes);
    let address = u64::from(low) | (u64::from(high) << 32);
    if reserved != 0
        || address == 0
        || address & 7 != 0
        || !(40..=pectin_platform_firmware::FDT_MAX).contains(&(size as usize))
    {
        return None;
    }
    let padded = (size + 3) & !3;
    (address <= 0x4008_0000 - u64::from(padded)).then_some((address, size))
}

#[repr(C)]
pub struct Descriptor {
    pub bytes: u32,
    pub binary_bytes: u32,
    pub nvram_bytes: u32,
    pub clm_bytes: u32,
    pub crc32: u32,
}

// Keep the five fields in the caller. Copying the return value out of a
// separate stack slot pulls in compiler-builtins memcpy, which uses XNU's x18.
#[cfg(any(test, target_os = "none"))]
#[inline(always)]
pub fn descriptor(data: &[u8; 32]) -> Option<Descriptor> {
    let [pa, high, bytes, reserved, binary, nvram, clm, crc32] = data
        .as_chunks::<4>()
        .0
        .first_chunk::<8>()?
        .map(u32::from_le_bytes);
    if pa != ADDRESS
        || high != 0
        || reserved != 0
        || binary == 0
        || nvram == 0
        || clm == 0
        || binary.checked_add(nvram)?.checked_add(clm)? != bytes
        || bytes > CAPACITY
    {
        return None;
    }
    Some(Descriptor {
        bytes,
        binary_bytes: binary,
        nvram_bytes: nvram,
        clm_bytes: clm,
        crc32,
    })
}

#[cfg(any(test, target_os = "none"))]
fn valid_mac(mac: &[u8; 6]) -> bool {
    mac[0] & 1 == 0 && *mac != [0; 6]
}

#[cfg(any(test, target_os = "none"))]
pub fn board_mac(tree: &[u8]) -> Option<[u8; 6]> {
    let alias = property(tree, b"/aliases", b"wifi0")?;
    let path = alias.strip_suffix(&[0])?;
    if alias.len() > 256 || !path.starts_with(b"/") || path.contains(&0) {
        return None;
    }
    let mac: [u8; 6] = property(tree, path, b"local-mac-address")?
        .try_into()
        .ok()?;
    valid_mac(&mac).then_some(mac)
}

#[cfg(any(test, target_os = "none"))]
pub const NVRAM_MAX: usize = 4096;

/// Keep calibration entries in order, including repeated keys. Only macaddr is replaced.
#[cfg(any(test, target_os = "none"))]
pub fn nvram(out: &mut [MaybeUninit<u8>], input: &[u8], mac: &[u8; 6]) -> Option<u32> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    if !(8..=NVRAM_MAX).contains(&out.len()) || input.len() > NVRAM_MAX || !valid_mac(mac) {
        return None;
    }
    let mut used = 0;
    let mut replaced = false;
    for line in input.split(|&b| b == b'\n' || b == b'\r') {
        let mut entry = line.split(|&b| b == b'#').next()?;
        while matches!(entry.first(), Some(b' ' | b'\t')) {
            entry = entry.get(1..)?;
        }
        if entry.is_empty() {
            continue;
        }
        if !entry.iter().all(|b| (b' '..=b'~').contains(b)) {
            return None;
        }
        let key = entry.get(..entry.iter().position(|&b| b == b'=')?)?;
        if key.is_empty() || key.contains(&b' ') {
            return None;
        }
        if key == b"macaddr" {
            if replaced {
                return None;
            }
            let target = out.get_mut(used..)?.first_chunk_mut::<26>()?;
            target[..8].write_copy_of_slice(b"macaddr=");
            for (part, &byte) in target[8..].as_chunks_mut::<3>().0.iter_mut().zip(mac) {
                part[0].write(HEX[usize::from(byte >> 4)]);
                part[1].write(HEX[usize::from(byte & 15)]);
                part[2].write(b':');
            }
            target[25].write(0);
            used += 26;
            replaced = true;
        } else {
            let target = out.get_mut(used..)?.get_mut(..entry.len() + 1)?;
            for (dest, &byte) in target.iter_mut().zip(entry) {
                dest.write(byte);
            }
            target.last_mut()?.write(0);
            used += entry.len() + 1;
        }
    }
    let aligned = (used + 4) & !3; // NUL end marker and padding.
    if !replaced || aligned + 4 > out.len() {
        return None;
    }
    out.get_mut(used..aligned)?.fill(MaybeUninit::new(0));
    let words = (aligned / 4) as u32;
    let token = ((!words << 16) | words).to_le_bytes();
    out.get_mut(aligned..)?
        .first_chunk_mut::<4>()?
        .write_copy_of_slice(&token);
    Some((aligned + 4) as u32)
}
