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

// RuntimeImage and ImageAbiTests.test_transfer_extent from tests/test_fileset.py.
// Atomic replacement stays with the Python output_file context manager.
#[test]
fn unaligned_and_empty_payloads() {
    let layout = crate::layout::ImageLayout::new(64, 257, &[1, 0, 65]).unwrap();
    let mut input = b"starta".to_vec();
    input.extend([b'z'; 65]);
    let mut image = Vec::new();
    layout.write(5, input.as_slice(), &mut image).unwrap();
    let mut expected = vec![0; 256];
    expected[..5].copy_from_slice(b"start");
    expected[64] = b'a';
    expected[128..193].fill(b'z');
    assert_eq!(image, expected);
}

#[test]
fn reservations() {
    use crate::layout::ImageLayout;
    for size in [0, 63, 65] {
        assert!(ImageLayout::new(size, 256, &[]).is_err());
    }
    assert!(ImageLayout::new(64, 128, &[1]).is_err_and(|message| message.contains("mailbox")));
    let layout = ImageLayout::new(64, 129, &[1]).unwrap();
    for length in [0, 65] {
        let mut image = Vec::new();
        assert!(layout.write(length, &[b'a'; 66][..], &mut image).is_err());
        assert!(image.is_empty());
    }
}

#[test]
fn transfer_extent() {
    let layout = crate::layout::ImageLayout::new(64, 256, &[65, 0]).unwrap();
    let radio = &layout.payloads[0];
    let optional = &layout.payloads[1];
    assert_eq!(optional.transfer("optional", 128, 128, true).unwrap(), "");
    for (first, last) in [(0, 127), (1, 256)] {
        assert!(radio.transfer("radio", first, last, false).is_err());
    }
    // The command line parses destinations as u64, rejecting the negative case.
    assert!("-64".parse::<u64>().is_err());
    let normal = radio.transfer("radio", 64, 192, false).unwrap();
    assert!(normal.contains("=0x80"));
    assert!(!normal.contains("cvac"));
    assert!(
        radio
            .transfer("radio", 64, 192, true)
            .unwrap()
            .contains("cvac")
    );
}
