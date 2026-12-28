//! Human reports for the recovery card's existing SSH commands.
use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

use pectin_tools_lab::{
    Result, SshFailure,
    recovery::{self, Action, Failure, Outcome, Output},
};

use crate::output::{self, BAD, BOLD, DIM, GOOD, LABEL, WARNING};

pub fn run(host: &str, action: Action<'_>) -> Result<ExitCode> {
    let mut stdout = io::stdout();
    let terminal = stdout.is_terminal();
    let delivery = if terminal {
        Output::Unrecognized(&mut stdout)
    } else {
        Output::Stream(&mut stdout)
    };
    let warning = |warning: String| {
        let _ = writeln!(output::stderr(), "{WARNING}warning{WARNING:#}  {warning}");
    };
    if matches!(action, Action::Status) {
        crate::status::checking(
            "Linux recovery",
            host,
            pectin_tools_lab::inspect::RECOVERY_LIMIT,
        );
    }
    let report = if let Some(device) = crate::devices::lookup(host)? {
        recovery::run_managed(&device, action, delivery, io::stderr(), warning)?
    } else {
        recovery::run(host, action, delivery, io::stderr(), warning)?
    };

    // A broken display must never change the result of a remote operation.
    if let Err(error) = render(host, action, terminal, report.outcome) {
        let _ = writeln!(
            output::stderr(),
            "{WARNING}warning{WARNING:#}  Cannot display result ({error})"
        );
    }
    Ok(ExitCode::from(report.status.code().unwrap_or(1) as u8))
}

fn render(host: &str, action: Action<'_>, terminal: bool, outcome: Outcome) -> io::Result<()> {
    let mut out = output::stdout();
    match outcome {
        Outcome::Failed(reason) => failure(host, action, reason),
        Outcome::Unrecognized if terminal || matches!(action, Action::Boot) => {
            uncertain(host, action)
        }
        _ if !terminal => Ok(()),
        Outcome::Status { image, available } => {
            let free = match available.strip_suffix(['K', 'M', 'G', 'T']) {
                Some(number) => format!("{number} {}iB", &available[number.len()..]),
                None => format!("{available} B"),
            };
            writeln!(
                out,
                "{GOOD}✓ Recovery checks passed{GOOD:#}   {BOLD}{host}{BOLD:#}\n"
            )?;
            writeln!(out, "{LABEL}Next trial{LABEL:#}      {image}")?;
            writeln!(out, "{LABEL}Verification{LABEL:#}    SHA-256 verified")?;
            writeln!(out, "{LABEL}BOOT free{LABEL:#}       {free}")?;
            writeln!(
                out,
                "\n{DIM}The selection takes effect on the next pctl boot.{DIM:#}"
            )
        }
        Outcome::Deployed(image) => selected(host, "Kernel verified and selected", image),
        Outcome::RolledBack => selected(host, "Original kernel selected", "kernel_2712.img"),
        Outcome::BootRequested(image) => {
            writeln!(
                out,
                "{WARNING}● One-time boot requested{WARNING:#}   {BOLD}{host}{BOLD:#}\n"
            )?;
            writeln!(out, "  Watch UART for a fresh TRYBOOT and {image}.")?;
            writeln!(out, "  {BOLD}pctl logs -f{BOLD:#}")?;
            writeln!(
                out,
                "\n{DIM}The request alone cannot confirm that macOS started.{DIM:#}"
            )
        }
        Outcome::Unrecognized => Ok(()),
    }
}

fn selected(host: &str, title: &str, image: &str) -> io::Result<()> {
    let mut out = output::stdout();
    writeln!(out, "{GOOD}✓ {title}{GOOD:#}   {BOLD}{host}{BOLD:#}\n")?;
    writeln!(out, "{LABEL}Next trial{LABEL:#}      {image}")?;
    writeln!(out, "{LABEL}Pi state{LABEL:#}        Still in recovery")?;
    writeln!(out, "\n{BOLD}Check selection{BOLD:#}\n  pctl status {host}")
}

fn uncertain(host: &str, action: Action<'_>) -> io::Result<()> {
    let mut err = output::stderr();
    let (title, next) = match action {
        Action::Boot => (
            "Boot result unknown",
            "Check UART for a fresh TRYBOOT and the expected image before retrying.",
        ),
        Action::Deploy(_) | Action::Rollback => (
            "Selection unconfirmed",
            "Check the selected kernel when Linux recovery is reachable.",
        ),
        Action::Status => (
            "Recovery checks unconfirmed",
            "Check the latest recovery address on UART.",
        ),
    };
    writeln!(
        err,
        "{WARNING}● {title}{WARNING:#}   {BOLD}{host}{BOLD:#}\n\n  {next}"
    )?;
    match action {
        Action::Deploy(_) | Action::Rollback => writeln!(err, "  {BOLD}pctl status {host}{BOLD:#}"),
        _ => writeln!(err, "  {BOLD}pctl logs -f{BOLD:#}"),
    }
}

fn failure(host: &str, action: Action<'_>, reason: Failure) -> io::Result<()> {
    let (title, hint) = match reason {
        Failure::Ssh(SshFailure::HostKey) => (
            "SSH could not verify the recovery host key",
            "Confirm Linux recovery on UART. Check the saved card key with pctl hosts show, or PCTL_KNOWN_HOSTS for a direct address.",
        ),
        Failure::Ssh(SshFailure::Login) => (
            "Recovery login failed",
            "Use the controller identity authorized when this card was prepared.",
        ),
        Failure::Ssh(SshFailure::BannerTimeout) => (
            "Connected, but the SSH greeting timed out",
            "Check recovery boot progress with pctl logs -f. SSH did not reach authentication.",
        ),
        Failure::Ssh(SshFailure::Unreachable) => (
            "SSH could not reach recovery",
            "Run pctl logs -f and check the current recovery address on UART.",
        ),
        Failure::Protocol => (
            "Recovery rejected the command",
            "Check that pctl matches the card’s recovery handler.",
        ),
        Failure::Busy => (
            "Recovery is busy",
            "Wait for the other recovery command to finish.",
        ),
        Failure::BootFiles => (
            "BOOT verification failed",
            "Compare the protected files with the verified card backup before making changes.",
        ),
        Failure::Selection => (
            "Unknown trial selection",
            "Check tryboot.txt against the card’s saved configuration.",
        ),
        Failure::TooLarge => (
            "Kernel exceeds 256 MiB",
            "Use a compatible kernel no larger than 256 MiB.",
        ),
        Failure::Header => (
            "Invalid kernel header",
            "Choose an arm64 kernel image compatible with this Pi.",
        ),
        Failure::Checksum => (
            "Kernel verification failed",
            "Check the kernel image and its SHA-256 digest before booting.",
        ),
        Failure::Other => return uncertain(host, action),
    };
    writeln!(
        output::stderr(),
        "{BAD}error{BAD:#}  {title}   {BOLD}{host}{BOLD:#}\n\n  {hint}"
    )
}
