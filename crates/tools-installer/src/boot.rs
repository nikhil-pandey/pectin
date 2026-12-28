//! Per-drive settings for cmdline.txt and config.txt, from tools/prepare/layout.py.

const ROOT: &str = "root=PARTUUID={root_uuid}";
const SERIAL: &str = "console=serial0,115200";
const PI5: &str = "[board-type=0x17]";
pub const QUIET_FAN_CURVE: &str = "\
# Optional quieter fan curve
dtparam=fan_temp0=55000
dtparam=fan_temp0_hyst=5000
dtparam=fan_temp0_speed=75
dtparam=fan_temp1=65000
dtparam=fan_temp1_hyst=5000
dtparam=fan_temp1_speed=110
dtparam=fan_temp2=72000
dtparam=fan_temp2_hyst=5000
dtparam=fan_temp2_speed=160
dtparam=fan_temp3=78000
dtparam=fan_temp3_hyst=5000
dtparam=fan_temp3_speed=255
";

// Match Python str.splitlines(keepends=True), including CRLF as one boundary.
fn lines(template: &str) -> impl Iterator<Item = &str> {
    let separators = [
        '\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
    ];
    let ends = template
        .match_indices(separators)
        .map(|(i, sep)| i + sep.len());
    let mut start = 0;
    ends.chain([template.len()]).filter_map(move |end| {
        if end == start || template[..end].ends_with('\r') && template[end..].starts_with('\n') {
            return None;
        }
        let line = &template[start..end];
        start = end;
        Some(line)
    })
}

fn whitespace(c: char) -> bool {
    // str.split() and str.strip() also treat the ASCII separators as whitespace.
    c.is_whitespace() || matches!(c, '\x1c'..='\x1f')
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(whitespace).filter(|word| !word.is_empty())
}

fn check_uart(uart: &str) -> Result<(), String> {
    match uart {
        "brief" | "verbose" | "firmware" | "off" => Ok(()),
        _ => Err(format!("Unsupported UART log mode: {uart}")),
    }
}

pub fn boot_command(template: &str, root: &str, hdmi: &str, uart: &str) -> Result<String, String> {
    if !matches!(hdmi, "logo" | "verbose") {
        return Err(format!("Unsupported HDMI boot mode: {hdmi}"));
    }
    check_uart(uart)?;
    if hdmi == "verbose" && uart == "verbose" {
        return Err(
            "Verbose HDMI (-v) and verbose macOS UART logging cannot be enabled together".into(),
        );
    }
    let roots = words(template).filter(|word| word.starts_with("root="));
    if lines(template).count() != 1
        || template.contains('\0')
        || !roots.eq([ROOT])
        || template.matches("{root_uuid}").count() != 1
    {
        return Err(format!(
            "Expected one line with a single {ROOT} in config/cmdline.txt"
        ));
    }
    let bound = template.replace("{root_uuid}", &root.to_ascii_uppercase());
    if hdmi == "logo" && uart == "brief" {
        return Ok(bound);
    }

    let mut result = Vec::new();
    for word in words(&bound) {
        if matches!(word, SERIAL | "quiet" | "-v") {
            continue;
        }
        if word.starts_with("root=") {
            if uart != "off" {
                result.push(SERIAL);
            }
            if matches!(uart, "brief" | "firmware") {
                result.push("quiet");
            }
            if hdmi == "verbose" {
                result.push("-v");
            }
        }
        result.push(word);
    }
    let mut command = result.join(" ");
    if template.ends_with('\n') {
        command.push('\n');
    }
    Ok(command)
}

pub fn boot_config(template: &str, uart: &str, console: &str, fan: &str) -> Result<String, String> {
    check_uart(uart)?;
    if !matches!(console, "debug" | "header") {
        return Err(format!("Unsupported UART console connector: {console}"));
    }
    if !matches!(fan, "default" | "quiet") {
        return Err(format!("Unsupported fan curve: {fan}"));
    }
    if uart == "off" && console == "header" {
        return Err("--uart-console header requires UART logging to be enabled".into());
    }
    let firmware = matches!(uart, "verbose" | "firmware");
    if !firmware && console == "debug" && fan == "default" {
        return Ok(template.to_owned());
    }

    let mut section = "";
    let mut second_stage = 0;
    let mut uart0_disabled = 0;
    let mut rp1_enabled = 0;
    let mut console_enabled = 0;
    let mut result = String::with_capacity(template.len());
    for raw in lines(template) {
        let mut line = raw.strip_suffix('\n').unwrap_or(raw);
        let setting = line.trim_matches(whitespace);
        if setting.starts_with('[') && setting.ends_with(']') {
            section = setting;
        } else if firmware && setting == "uart_2ndstage=0" {
            line = "uart_2ndstage=1";
            second_stage += 1;
        } else if console == "header" {
            match (section, setting) {
                (PI5, "dtparam=uart0=on") => {
                    line = "#dtparam=uart0=on";
                    uart0_disabled += 1;
                }
                (PI5 | "[pi500]" | "[cm5]", "#enable_rp1_uart=1") => {
                    line = "enable_rp1_uart=1";
                    rp1_enabled += 1;
                }
                (PI5 | "[pi500]" | "[cm5]", "#dtparam=uart0_console=on") => {
                    line = "dtparam=uart0_console=on";
                    console_enabled += 1;
                }
                _ => {}
            }
        }
        result.push_str(line);
        if raw.ends_with('\n') {
            result.push('\n');
        }
    }
    if firmware && second_stage != 1 {
        return Err("Expected a single uart_2ndstage=0 line in config/config.txt".into());
    }
    if console == "header" && (uart0_disabled != 1 || rp1_enabled != 3 || console_enabled != 3) {
        return Err("Expected board UART console lines in config/config.txt".into());
    }
    if fan == "quiet" {
        if section != "[all]" {
            return Err("Expected config/config.txt to end in an [all] section".into());
        }
        if !result.ends_with('\n') {
            result.push('\n');
        }
        result.push('\n');
        result.push_str(QUIET_FAN_CURVE);
    }
    Ok(result)
}
