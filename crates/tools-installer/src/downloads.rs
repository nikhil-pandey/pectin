//! Ordered runtime inputs from tools/prepare/sources.py at 0eccb923.
//! The Mac installer still downloads and hashes each file before publication.

const WEBKIT: &str = concat!(
    "https://raw.githubusercontent.com/WebKit/WebKit/956f84cfdc69442db08021f699979c0f62757b34/",
    "Source/ThirdParty/libwebrtc/Source/webrtc/webkit_sdk/WebKit/"
);
const TREES: &str = "https://raw.githubusercontent.com/raspberrypi/firmware/65b6a5a78b5b8e9e9f1832ade0bb8749bca72c98/boot/";
const RADIO: &str = concat!(
    "https://raw.githubusercontent.com/RPi-Distro/firmware-nonfree/",
    "ebc0604ca8fdb9be70de35de546a665c4b150788/debian/added-firmware/"
);

const DEVICE_TREES: &[(&str, &str)] = &[
    (
        "bcm2712-rpi-500.dtb",
        "8854aa3bd4d56803df588d7164ef9dace390e2e0f7222c40c45a7adc321090fb",
    ),
    (
        "bcm2712-rpi-5-b.dtb",
        "5dc2627ac581eb9f82366bc28011e1e70a7da41a63a10ecca908ab2719766945",
    ),
    (
        "bcm2712d0-rpi-5-b.dtb",
        "5a44e1041339a04a037f4ee60213a586c6105cf23153b20398f880ec7e535d11",
    ),
    (
        "bcm2712-rpi-cm5-cm5io.dtb",
        "a60798b1cbf0ba8ef206d499f10eacb004b63e9f5f181a64681349dd1e36ce83",
    ),
    (
        "bcm2712-rpi-cm5l-cm5io.dtb",
        "ff79a7889a5ede71d177e09caa0b5a0665dfc552eed83a3e93fec179f398874c",
    ),
    (
        "overlays/bcm2712d0.dtbo",
        "b73210c9256ff4b4963365f9acc49c0f7449f17eeddf21355e23dd011da899ec",
    ),
];

fn download(path: &str, url: &str, sha256: &str) -> String {
    format!("{path}\t{url}\t{sha256}")
}

pub(crate) fn plan(headers: &str, intel: bool) -> Result<String, &'static str> {
    let mut records = Vec::new();
    for line in headers.lines() {
        let mut fields = line.split_whitespace();
        let (Some(digest), Some(name), None) = (fields.next(), fields.next(), fields.next()) else {
            return Err("Invalid WebKit header manifest");
        };
        records.push(download(
            &format!("webkit/{name}"),
            &format!("{WEBKIT}{name}"),
            digest,
        ));
    }
    for (name, digest) in DEVICE_TREES {
        records.push(download(
            &format!("firmware/{name}"),
            &format!("{TREES}{name}"),
            digest,
        ));
    }
    records.push(download(
        "firmware/brcmfmac43455-sdio.bin",
        &format!("{RADIO}cypress/cyfmac43455-sdio-standard.bin"),
        "d608f866582519c0a28d86db43040f4f1b98dd1d153e72e9752586546b4a36c3",
    ));
    records.push(download(
        "firmware/brcmfmac43455-sdio.txt",
        &format!("{RADIO}brcm/brcmfmac43455-sdio.txt"),
        "ca709be81a78bdb6932936374f39943acbd7af07fae6151011127599a3ce9e3d",
    ));
    records.push(download(
        "firmware/brcmfmac43455-sdio.clm_blob",
        &format!("{RADIO}cypress/cyfmac43455-sdio.clm_blob"),
        "9823842cae9fb9a5dd1e5fb31f595516ec7deee341354bef30bb3026eee29cc1",
    ));
    records.push(download(
        "firmware/BCM4345C0.hcd",
        concat!(
            "https://raw.githubusercontent.com/RPi-Distro/bluez-firmware/",
            "6851250bf9d51ff50e3c5b2cf2111e2419d4335b/broadcom/BCM4345C0.hcd"
        ),
        "51c45e77ddad91a19e96dc8fb75295b2087c279940df2634b23baf71b6dea42c",
    ));
    records.push(download(
        "mesa-26.3.2.tar.xz",
        "https://archive.mesa3d.org/mesa-26.3.2.tar.xz",
        "a517285df253e605b5f5cb3ed600c2b2d44540e32ce46aa118d244bec89b103d",
    ));
    if intel {
        records.push(download(
            "llvm-project-23.1.7.src.tar.xz",
            "https://github.com/llvm/llvm-project/releases/download/llvmorg-23.1.7/llvm-project-23.1.7.src.tar.xz",
            "dad1251bcc0b96000c6dc68097b571b7de9794cb77c30c0adbd35d297de6923c",
        ));
        // Rosetta 2 for 26B131, from https://swscan.apple.com/content/catalogs/others/index-rosettaupdateauto-1.sucatalog
        records.push(download(
            "apple/RosettaUpdateAuto.pkg",
            concat!(
                "https://swcdn.apple.com/content/downloads/12/32/142-52991-A_BIRZ7O16Y9/",
                "8ytqjji028dhsw6906iryimzipi6kkvcam/RosettaUpdateAuto.pkg"
            ),
            "25f217b7682ee77d47757078a8cac78a8e4e8eb3ef3a04bddf8453cc0d914f6c",
        ));
    } else {
        // A cached package would enable Intel support in the runtime recipe.
        records.push("remove-rosetta".into());
    }
    records.push(download(
        "tf-a-2.16.0.tar.gz",
        "https://codeload.github.com/ARM-software/arm-trusted-firmware/tar.gz/87cc230066271910096e025cf07376dba6c361d8",
        "70d19ea79f677ea87b432b8954a3bbff8316776da927487eacde5e559e009008",
    ));
    Ok(records.join("\n"))
}
