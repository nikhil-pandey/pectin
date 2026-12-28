//! A snapshot for a named Pi. Only a verified response updates its last-seen record.
use std::io::{self, Write};
use std::time::Duration;

use pectin_tools_lab::{
    Result,
    inspect::{self, Status},
    inventory::{Device, Inventory},
};

use crate::output::{self, BOLD, DIM, GOOD, LABEL, WARNING, escape};

pub fn checking(system: &str, host: &str, limit: Duration) {
    if output::interactive(&io::stderr()) {
        let _ = writeln!(
            output::stderr(),
            "{LABEL}Checking {system}{LABEL:#} via {}  {DIM}·  up to {}s{DIM:#}",
            escape(host),
            limit.as_secs()
        );
    }
}

pub fn run(inventory: &Inventory, device: &Device) -> Result<()> {
    let status = inspect::check(device, checking)?;
    if let Err(error) = inventory.observe(device, &status.observation()) {
        let _ = writeln!(
            output::stderr(),
            "{WARNING}warning{WARNING:#}  Could not save last seen for {} ({})",
            escape(&device.name),
            escape(&error.to_string())
        );
    }

    let mut out = output::stdout();
    let name = escape(&device.name);
    let interactive = output::interactive(&io::stdout());
    match status {
        Status::MacOs {
            version,
            build,
            model,
            memory_bytes,
            uptime,
            temperature_c,
            ..
        } => {
            let version = escape(&version);
            let build = escape(&build);
            let host = device.macos.as_deref().unwrap();
            let memory = format!("{:.1}", memory_bytes as f64 / 1_073_741_824.);
            let memory = memory.trim_end_matches(".0");
            writeln!(
                out,
                "{GOOD}●{GOOD:#} {BOLD}{name}{BOLD:#}  macOS {version} ({build})"
            )?;
            writeln!(out, "{LABEL}SSH{LABEL:#}          {}", escape(host))?;
            writeln!(
                out,
                "{LABEL}Hardware{LABEL:#}     {} · {memory} GiB",
                escape(&model)
            )?;
            if let Some(elapsed) = uptime {
                writeln!(
                    out,
                    "{LABEL}Uptime{LABEL:#}       {}",
                    elapsed_time(elapsed)
                )?;
            }
            if let Some(temp) = temperature_c {
                writeln!(out, "{LABEL}SoC temp{LABEL:#}     {temp:.1}°C")?;
            }
            if interactive {
                writeln!(
                    out,
                    "\n{DIM}Live metrics{DIM:#}  {BOLD}pctl monitor {name}{BOLD:#}"
                )?;
            }
        }
        Status::Recovery {
            image, available, ..
        } => {
            let host = device.recovery.as_deref().unwrap();
            let free = match available.strip_suffix(['K', 'M', 'G', 'T']) {
                Some(number) => format!("{number} {}iB", &available[number.len()..]),
                None => format!("{available} B"),
            };
            writeln!(out, "{GOOD}●{GOOD:#} {BOLD}{name}{BOLD:#}  Linux recovery")?;
            writeln!(out, "{LABEL}SSH{LABEL:#}          {}", escape(host))?;
            writeln!(
                out,
                "{LABEL}Next trial{LABEL:#}   {image} · {GOOD}SHA-256 verified{GOOD:#}"
            )?;
            writeln!(out, "{LABEL}BOOT free{LABEL:#}    {free}")?;
            if interactive {
                writeln!(out, "\n{DIM}Follow UART{DIM:#}  {BOLD}pctl logs -f{BOLD:#}")?;
            }
        }
    }
    Ok(())
}

fn elapsed_time(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let minutes = seconds / 60;
    let hours = minutes / 60;
    if hours >= 24 {
        format!("{}d {}h", hours / 24, hours % 24)
    } else if hours > 0 {
        format!("{hours}h {}m", minutes % 60)
    } else if minutes > 0 {
        format!("{minutes}m {}s", seconds % 60)
    } else {
        format!("{seconds}s")
    }
}
