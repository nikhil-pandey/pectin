//! Template and UART cases from tools/prepare/test_prepare.py.

use crate::boot::{QUIET_FAN_CURVE, boot_command, boot_config};

const ROOT: &str = "6cd305a3-5a4d-4de4-9b83-75461fb0a781";
const CMDLINE: &str = include_str!("../../../config/cmdline.txt");
const CONFIG: &str = include_str!("../../../config/config.txt");

#[test]
fn boot_command_template() {
    let option = "root=PARTUUID={root_uuid}";
    for extra in [
        "",
        " console=serial0,115200",
        " console=serial0,115200 quiet",
    ] {
        assert_eq!(
            boot_command(&format!("{option}{extra}"), ROOT, "logo", "brief").unwrap(),
            format!("root=PARTUUID={}{extra}", ROOT.to_uppercase())
        );
    }
    for bad in [
        String::new(),
        "quiet".into(),
        format!("root=PARTUUID={ROOT}"),
        format!("{option} root=other"),
        format!("{option} {option}"),
        format!("{option}\nquiet"),
        format!("{option}\0"),
        format!("extra={{root_uuid}} {option}"),
    ] {
        let error = boot_command(&bad, ROOT, "logo", "brief").unwrap_err();
        assert!(error.contains("config/cmdline.txt"));
    }
}

#[test]
fn boot_logging_and_uart_console() {
    let uid = ROOT.to_uppercase();
    let cases = [
        ("logo", "brief", "console=serial0,115200 quiet "),
        ("logo", "verbose", "console=serial0,115200 "),
        ("logo", "firmware", "console=serial0,115200 quiet "),
        ("logo", "off", ""),
        ("verbose", "brief", "console=serial0,115200 quiet -v "),
        ("verbose", "firmware", "console=serial0,115200 quiet -v "),
        ("verbose", "off", "-v "),
    ];
    for (hdmi, uart, prefix) in cases {
        assert_eq!(
            boot_command(CMDLINE, ROOT, hdmi, uart).unwrap(),
            format!("{prefix}root=PARTUUID={uid}\n")
        );
    }
    for (hdmi, uart) in [
        ("invalid", "brief"),
        ("logo", "invalid"),
        ("verbose", "verbose"),
    ] {
        assert!(boot_command(CMDLINE, ROOT, hdmi, uart).is_err());
    }
    for uart in ["brief", "off"] {
        assert_eq!(
            boot_config(CONFIG, uart, "debug", "default").unwrap(),
            CONFIG
        );
    }
    for uart in ["verbose", "firmware"] {
        let cfg = boot_config(CONFIG, uart, "debug", "default").unwrap();
        assert!(cfg.contains("\nuart_2ndstage=1\n"));
        assert!(!cfg.contains("\nuart_2ndstage=0\n"));
        assert!(cfg.contains("\ndtparam=uart0=on\n"));
        assert_eq!(cfg.matches("\n#enable_rp1_uart=1\n").count(), 3);
    }
    let header = boot_config(CONFIG, "verbose", "header", "default").unwrap();
    assert!(header.contains("\nuart_2ndstage=1\n"));
    assert!(header.contains("\n#dtparam=uart0=on\n"));
    assert!(!header.contains("\ndtparam=uart0=on\n"));
    assert_eq!(header.matches("\nenable_rp1_uart=1\n").count(), 3);
    assert_eq!(header.matches("\ndtparam=uart0_console=on\n").count(), 3);
    assert!(!header.contains("\n#enable_rp1_uart=1\n"));
    assert!(!header.contains("\n#dtparam=uart0_console=on\n"));
    for (uart, console, fan) in [
        ("invalid", "debug", "default"),
        ("brief", "invalid", "default"),
        ("off", "header", "default"),
        ("brief", "debug", "invalid"),
    ] {
        assert!(boot_config(CONFIG, uart, console, fan).is_err());
    }
    let quiet = boot_config(CONFIG, "brief", "debug", "quiet").unwrap();
    assert!(quiet.starts_with(CONFIG));
    for setting in QUIET_FAN_CURVE.lines() {
        assert!(quiet.contains(&format!("\n{setting}\n")));
    }
    let combo = boot_config(CONFIG, "firmware", "header", "quiet").unwrap();
    assert!(combo.contains("\nuart_2ndstage=1\n"));
    assert_eq!(combo.matches("\ndtparam=uart0_console=on\n").count(), 3);
    assert!(combo.contains("\ndtparam=fan_temp0=55000\n"));
    assert!(combo.contains("\ndtparam=fan_temp3_speed=255\n"));
    let error = boot_config("[pi500]\n#dtparam=spi=on\n", "brief", "debug", "quiet").unwrap_err();
    assert!(error.contains("[all]"));
}
