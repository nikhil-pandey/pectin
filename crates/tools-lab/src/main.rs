#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod cli;
mod dashboard;
mod devices;
mod history;
mod output;
mod setup;
mod status;
mod trial;

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use pectin_tools_lab::{Result, SshFailure, hosts, logs::Journal, monitor, recovery::Action, uart};

use cli::{Command, HostAction, Uart};
use output::{BAD, BOLD, DIM, GOOD, LABEL, WARNING, escape};
use pectin_tools_lab::inventory::{Inventory, Observation};

fn run(command: Command) -> Result<ExitCode> {
    match command {
        Command::Init(args) => setup::init(args)?,
        Command::Prepare => setup::prepare()?,
        Command::Config => devices::config()?,
        Command::Discover { config, bonjour } => devices::discover(config.as_deref(), bonjour)?,
        Command::Doctor { name, local } => devices::doctor(name.as_deref(), local)?,
        Command::Ssh { name } => {
            let device = devices::saved(name.as_deref())?;
            let result = pectin_tools_lab::shell(&device)?;
            return Ok(ExitCode::from(result.code().unwrap_or(1) as u8));
        }
        Command::Hosts {
            command,
            config,
            ssh,
            refresh,
        } => match command {
            Some(HostAction::Add(args)) => setup::add(args)?,
            Some(HostAction::Edit { name }) => setup::edit(&name)?,
            Some(HostAction::Show { name }) => devices::show(&name)?,
            Some(HostAction::Remove { name }) => {
                Inventory::open()?.remove(&name)?;
                writeln!(
                    output::stdout(),
                    "{GOOD}Removed {name}{GOOD:#} from this controller. Key files and the Pi are unchanged."
                )?;
            }
            None if config.is_some() || ssh => list_hosts(config.as_deref())?,
            None => devices::list(refresh)?,
        },
        Command::Logs(options) => history::run(options)?,
        Command::Mark { text } => {
            let timestamp = Journal::open()?.mark(&text)?;
            if output::interactive(&io::stdout()) {
                writeln!(
                    output::stdout(),
                    "{GOOD}✓ Note saved{GOOD:#}  {DIM}{}{DIM:#}  {}",
                    history::time(timestamp),
                    escape(&text)
                )?;
            }
        }
        Command::Uart {
            command: Uart::List,
        } => list_ports()?,
        Command::Uart {
            command: Uart::Capture { port },
        } => {
            let recorder = uart::Recorder::claim(Journal::open()?)?
                .ok_or("another pctl recorder owns this journal. Follow it with pctl logs -f")?;
            match port.as_deref() {
                Some(name) if !name.starts_with('/') => {
                    let device = devices::saved(Some(name))?;
                    let serial = device
                        .probe
                        .ok_or("no saved probe serial. Choose a port with pctl uart list")?;
                    recorder.capture_serial(&serial, print_status)?;
                }
                path => recorder.capture(path, print_status)?,
            }
        }
        Command::Monitor {
            host,
            config,
            interval,
            duration,
            json,
        } => {
            let (device, managed) = devices::monitor_target(host, config)?;
            let inventory = Inventory::open()?;
            let mut update = managed;
            let journal = Journal::open()?;
            let mut dashboard = (!json)
                .then(|| dashboard::Dashboard::new(&device.name, duration.is_none(), interval))
                .transpose()?;
            let result = monitor(&device, interval, duration, io::stderr(), |sample| {
                let row = journal.sample(sample)?;
                if update && let Some(version) = &sample.os_version {
                    update = false;
                    let observation = Observation {
                        environment: "macOS".into(),
                        model: sample.model.clone(),
                        os_version: Some(version.clone()),
                        time_ms: sample.time_ms,
                    };
                    if let Err(error) = inventory.observe(&device, &observation) {
                        let _ = writeln!(
                            output::stderr(),
                            "{WARNING}warning{WARNING:#}  Could not save last seen ({})",
                            escape(&error.to_string())
                        );
                    }
                }
                match &mut dashboard {
                    Some(display) => display.show(sample),
                    None => io::stdout().lock().write_all(row.as_bytes()),
                }
            });
            if let Some(mut display) = dashboard {
                display.finish(result.is_ok())?;
            }
            result?;
        }
        Command::Status { host } => {
            let device = match host {
                Some(name) => match devices::lookup(&name)? {
                    Some(device) => device,
                    None => return trial::run(&name, Action::Status),
                },
                None => devices::saved(None)?,
            };
            status::run(&Inventory::open()?, &device)?;
        }
        Command::Deploy { host, kernel } => return trial::run(&host, Action::Deploy(&kernel)),
        Command::Boot { host } => return trial::run(&host, Action::Boot),
        Command::Rollback { host } => return trial::run(&host, Action::Rollback),
    }
    Ok(ExitCode::SUCCESS)
}

fn list_hosts(config: Option<&Path>) -> Result<()> {
    let names = hosts::aliases(config)?;
    let mut out = output::stdout();
    if !output::interactive(&io::stdout()) {
        for name in names {
            writeln!(out, "{name}")?;
        }
        return Ok(());
    }
    let file = match config {
        None => String::new(),
        Some(path) => {
            let path = escape(&path.to_string_lossy());
            format!(" -F '{}'", path.replace('\'', "'\\''"))
        }
    };
    if names.is_empty() {
        writeln!(out, "{BOLD}No named SSH hosts found.{BOLD:#}")?;
        writeln!(
            out,
            "Use your Pi's macOS login and address, for example\n  pctl monitor alex@pi.local{file}"
        )?;
        if config.is_none() {
            writeln!(
                out,
                "\nFor a separate SSH configuration, run pctl hosts -F FILE."
            )?;
        }
        return Ok(());
    }
    writeln!(
        out,
        "{BOLD}Configured SSH hosts{BOLD:#}\n{DIM}Reachability unchecked{DIM:#}\n"
    )?;
    for name in &names {
        writeln!(out, "  {LABEL}{name}{LABEL:#}")?;
    }
    let target = if names.len() == 1 { &names[0] } else { "ALIAS" };
    writeln!(
        out,
        "\nFor a Pi running macOS, use its alias\n  {BOLD}pctl monitor {target}{file}{BOLD:#}"
    )?;
    writeln!(out, "Linux recovery · pctl status --help")?;
    Ok(())
}

fn list_ports() -> Result<()> {
    let ports = uart::ports()?;
    if ports.is_empty() {
        writeln!(
            output::stderr(),
            "{WARNING}No Raspberry Pi Debug Probe found.{WARNING:#} Check the USB connection on this computer."
        )?;
        return Ok(());
    }
    let mut out = output::stdout();
    let tty = output::interactive(&io::stdout());
    let mut idle = None;
    for port in &ports {
        let state = match port.reader()? {
            Some(reader) => format!("{WARNING}busy{WARNING:#} ({reader})"),
            None => {
                idle.get_or_insert(&port.path);
                "idle".to_owned()
            }
        };
        writeln!(
            out,
            "{LABEL}{}{LABEL:#}  Raspberry Pi Debug Probe  {state}",
            escape(&port.path)
        )?;
        if tty && let Some(serial) = &port.serial {
            writeln!(out, "  {DIM}Serial{DIM:#}  {}", escape(serial))?;
        }
    }
    if tty {
        match idle {
            Some(_) if ports.len() == 1 => writeln!(
                out,
                "\nRecord and follow UART before booting the Pi\n  {BOLD}pctl logs -f{BOLD:#}"
            )?,
            Some(port) => writeln!(
                out,
                "\nChoose an idle port to record, for example\n  {BOLD}pctl uart capture {}{BOLD:#}",
                escape(port)
            )?,
            None => writeln!(
                out,
                "\nLeave existing readers running. For a pctl recording, use pctl logs -f."
            )?,
        }
    }
    Ok(())
}

fn print_status(status: uart::Status<'_>) {
    let mut err = output::stderr();
    let _ = match status {
        uart::Status::Opening(port) => {
            if !output::interactive(&io::stderr()) {
                return;
            }
            writeln!(err, "{LABEL}Opening Debug Probe{LABEL:#}  {}", escape(port))
        }
        uart::Status::Connected(port) => writeln!(
            err,
            "{GOOD}pctl: recording live UART on{GOOD:#} {}",
            escape(port)
        ),
        uart::Status::Disconnected { port, reason } => writeln!(
            err,
            "{WARNING}pctl: UART disconnected from{WARNING:#} {} ({})",
            escape(port),
            escape(reason)
        ),
    };
}

fn main() -> ExitCode {
    run(cli::parse()).unwrap_or_else(|error| {
        if let Some(e) = error.downcast_ref::<io::Error>()
            && e.kind() == io::ErrorKind::BrokenPipe
        {
            return ExitCode::SUCCESS;
        }
        let mut message = format!("{BAD}error{BAD:#}  {}", escape(&error.to_string()));
        if let Some(problem) = error.downcast_ref::<SshFailure>() {
            let hint = match problem {
                SshFailure::HostKey => "Verify the macOS key through a trusted channel. Linux recovery has a separate key, even at the same address.",
                SshFailure::Login => "Check the macOS login, Remote Login access and SSH identity for this Pi.",
                SshFailure::BannerTimeout => "Check that macOS is responsive and Remote Login is running. SSH did not reach authentication.",
                SshFailure::Unreachable => "Check the Pi’s network connection, address and Remote Login. With a Debug Probe, run pctl logs -f.",
            };
            message.push_str("\n\n");
            message.push_str(hint);
        }
        let _ = writeln!(output::stderr(),"{}",output::wrap(&message,io::stderr()));
        ExitCode::FAILURE
    })
}
