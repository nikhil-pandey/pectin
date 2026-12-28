//! BootArguments cases from tests/test_fileset.py::ImageAbiTests.

use crate::boot_args::{BootArguments, SERIAL_SUFFIX, serial_slot};

const BOOT: BootArguments = BootArguments {
    virtual_base: 0x10000,
    physical: 0x2000,
    managed: 0xa000,
    actual: 0xb000,
    reserved_end: 0x3800,
    framebuffer: 0x9000,
    stride: 4096,
    width: 1024,
    height: 768,
    tree: 0x2800,
    tree_length: 501,
};

#[test]
fn runtime_serial_slot() {
    let mut command = vec![b'x'; 1023 - b" serial=3".len()];
    let mut data = BOOT.encode(&command).unwrap();
    let offset = serial_slot(&command).unwrap();
    assert_eq!(data[offset], 0);
    data[offset..offset + SERIAL_SUFFIX.len()].copy_from_slice(SERIAL_SUFFIX);
    assert_eq!(
        &data[0x6c..0x46c],
        [command.as_slice(), b" serial=3\0"].concat()
    );
    command.push(b'x');
    for bad in [command.as_slice(), b"-v serial=3", b"serial=0"] {
        assert!(serial_slot(bad).is_err());
    }
}

#[test]
fn keep_system_signature_enforcement() {
    BOOT.encode(b"-v rd=disk0s3 label=amfi").unwrap();
    for flag in ["amfi", "amfi_get_out_of_my_way=1", "-amfi_test", "AMFI=0"] {
        let command = format!("-v\t{flag} rd=disk0s3");
        let error = BOOT.encode(command.as_bytes()).unwrap_err();
        assert!(error.contains("AMFI"), "{flag}");
    }
}

#[test]
fn argument_offsets() {
    let data = BOOT.encode(&[b'x'; 1023]).unwrap();
    let word = |offset: usize| u64::from_le_bytes(data[offset..offset + 8].try_into().unwrap());
    assert_eq!(data.len(), 4096);
    assert_eq!(&data[..8], &[2, 0, 2, 0, 0, 0, 0, 0]);
    assert_eq!([8, 16, 24, 32].map(word), [0x10000, 0x2000, 0xa000, 0x3800]);
    assert_eq!(
        [40, 48, 56, 64, 72, 80].map(word),
        [0x9000, 1, 4096, 1024, 768, 32]
    );
    assert_eq!(word(0x60), 0x10800);
    assert_eq!(&data[0x68..0x6c], &501u32.to_le_bytes());
    assert_eq!(&data[0x6c..0x46b], &[b'x'; 1023]);
    assert_eq!(&data[0x46b..0x470], &[0; 5]);
    assert_eq!([word(0x470), word(0x478)], [0, 0xb000]);
    assert!(data[0x480..].iter().all(|&byte| byte == 0));
    for bad in [&[b'x'; 1024][..], b"a\0b"] {
        assert!(BOOT.encode(bad).is_err());
    }
}
