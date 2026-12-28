//! Command-line arguments and help for the controller.
use std::env;
use std::io::Write;
use std::path::PathBuf;
use std::process;
use std::time::Duration;

use clap::builder::Styles;
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Args, CommandFactory, Parser, Subcommand};
use pectin_tools_lab::{
    Result, logs::Source, validate_monitor_host, validate_recovery_host, validate_timing,
};

use crate::output::{self, BAD, BOLD, DIM, LABEL, WARNING};

const STYLES: Styles = Styles::styled()
    .header(LABEL)
    .usage(LABEL)
    .literal(BOLD)
    .valid(LABEL)
    .invalid(WARNING)
    .error(BAD);

fn overview() -> String {
    if terminal_size::terminal_size_of(std::io::stdout()).is_some_and(|(w, _)| w.0 < 76) {
        return format!(
            r#"{BOLD}Pectin · Raspberry Pi lab{BOLD:#}
Run pctl on a Mac or Linux computer.

{LABEL}On this computer{LABEL:#}
  logs -f       Follow and record UART
  mark "TEXT"   Save a note
  uart list     Find Debug Probes
  uart capture [PORT]
  hosts         List SSH aliases

{LABEL}Pi running macOS{LABEL:#}
  monitor <MACOS_SSH>
  Try pctl monitor alex@pi.local
  Replace the login and host.

{LABEL}Pi in Linux recovery{LABEL:#}
  status <RECOVERY_HOST>
  deploy <RECOVERY_HOST> <KERNEL>
  boot <RECOVERY_HOST>
  rollback <RECOVERY_HOST>

Use pctl help COMMAND for examples."#
        );
    }
    format!(
        r#"{BOLD}Pectin · Raspberry Pi lab{BOLD:#}  Run pctl on a Mac or Linux computer.
{LABEL}Usage{LABEL:#}  pctl <COMMAND> [OPTIONS]

{LABEL}On this computer{LABEL:#}
  {BOLD}logs [-f]{BOLD:#}                         Follow UART, metrics, commands and notes
  {BOLD}mark "TEXT"{BOLD:#}                       Add a timestamped note
  {BOLD}uart list{BOLD:#}                         Find Debug Probes and current readers
  {BOLD}uart capture [PORT]{BOLD:#}               Record one probe until Ctrl-C
  {BOLD}hosts [-F FILE]{BOLD:#}                   List configured SSH hosts

{LABEL}Pi running macOS{LABEL:#}
  {BOLD}monitor <MACOS_SSH>{BOLD:#}               Watch performance over SSH

{LABEL}Pi in Linux recovery{LABEL:#}
  {BOLD}status <RECOVERY_HOST>{BOLD:#}            Check the SD card and next trial image
  {BOLD}deploy <RECOVERY_HOST> <KERNEL>{BOLD:#}   Stage and verify a trial kernel
  {BOLD}boot <RECOVERY_HOST>{BOLD:#}              Restart the Pi for one trial
  {BOLD}rollback <RECOVERY_HOST>{BOLD:#}          Select the original kernel for later

{LABEL}Try first{LABEL:#}  pctl logs -f                 Record an idle probe before boot
           pctl monitor alex@pi.local   Replace the login and host
           pctl status --help           Find the recovery address

{DIM}Use pctl help COMMAND for setup and examples, or pctl --version.{DIM:#}"#
    )
}

#[derive(Parser)]
#[command(name = "pctl", bin_name = "pctl", version, styles = STYLES, override_help = overview())]
pub enum Command {
    /// Read the controller journal in UTC, oldest first
    #[command(
        after_help = "Before booting the Pi, run pctl logs -f to record one idle Debug Probe.",
        after_long_help = LOGS_HELP
    )]
    Logs(Logs),

    /// Save a timestamped note on this computer
    #[command(
        after_help = r#"Quote the note as one argument, as in pctl mark "Display asleep"."#,
        after_long_help = r#"Use the same controller account as the recorder. This leaves the Pi alone.

  pctl mark "Display asleep"
  pctl logs --since 1m"#
    )]
    Mark {
        /// One nonempty note
        #[arg(value_parser = nonblank)]
        text: String,
    },

    /// Find or record a Raspberry Pi Debug Probe on this computer
    #[command(
        after_help = "Start with pctl uart list. With one idle probe, pctl logs -f also records.",
        after_long_help = "Connect the probe to the Pi's debug UART and this computer.
Run pctl uart list to check for other readers before starting a capture.
With one idle probe, start pctl logs -f before powering on the Pi."
    )]
    Uart {
        #[command(subcommand)]
        command: Uart,
    },

    /// List named OpenSSH hosts on this computer
    #[command(
        after_help = "Run pctl hosts to look for an alias before using pctl monitor.",
        after_long_help = r#"Read named Host entries from ~/.ssh/config and common Include files.
This list does not test reachability, verify keys or identify the running OS.

  pctl hosts
  pctl hosts -F "./Lab files/config"

If pi-macos is your Pi's macOS alias, try pctl monitor pi-macos."#
    )]
    Hosts {
        /// Read this OpenSSH configuration instead
        #[arg(short = 'F', value_name = "FILE")]
        config: Option<PathBuf>,
    },

    /// Watch CPU, GPU, temperature and memory on a Pi running macOS
    #[command(
        after_help = "Use pctl monitor alex@pi.local with your own login and host.
Or try pctl monitor pi-macos with an alias from pctl hosts.",
        long_about = MONITOR_HELP,
        after_long_help = "Use whole units such as 10s, 5m, 2h or 1d. Allow at least one interval.
The controller records a baseline, then samples until Ctrl-C or the time
limit. The Pi runs stock tools over SSH. Read saved samples with
pctl logs --source metrics."
    )]
    Monitor {
        /// OpenSSH alias, hostname or IP, optionally prefixed with user@
        #[arg(value_name = "MACOS_SSH", value_parser = monitor_host)]
        host: String,
        /// Use this OpenSSH configuration for macOS
        #[arg(short = 'F', value_name = "FILE")]
        config: Option<PathBuf>,
        /// Time between samples
        #[arg(long, value_name = "TIME", default_value = "5s", value_parser = duration)]
        interval: Duration,
        /// Stop at the last full interval within TIME
        #[arg(long, value_name = "TIME", value_parser = duration)]
        duration: Option<Duration>,
        /// Print one JSON event per sample
        #[arg(long)]
        json: bool,
    },

    /// Check the recovery SD card and trial kernel without changing them
    #[command(
        after_help = "Find the latest recovery address in pctl logs -f.
Replace the address in pctl status 192.0.2.42 with that address.",
        after_long_help = status_help()
    )]
    Status {
        /// Current recovery address or SSH alias, without a username
        #[arg(value_name = "RECOVERY_HOST", value_parser = recovery_host)]
        host: String,
    },

    /// Stage and verify a trial kernel while the Pi stays in Linux recovery
    #[command(
        after_help = "Check the recovery address with pctl status first.
Replace the address and path in pctl deploy 192.0.2.42 ./kernel_2712.img",
        after_long_help = r#"Use a kernel compatible with the installed system, drivers and firmware.
Recovery writes the inactive slot and checks the digest and arm64 header
before selecting it. The Pi stays in recovery.

  pctl status 192.0.2.42
  pctl deploy 192.0.2.42 "./Trial images/kernel_2712.img"
  pctl status 192.0.2.42

If SSH disconnects, check the selection before taking another action.
For the recovery address and card key, run pctl status --help."#
    )]
    Deploy {
        /// Current recovery address or SSH alias, without a username
        #[arg(value_name = "RECOVERY_HOST", value_parser = recovery_host)]
        host: String,
        /// Local arm64 kernel image, up to 256 MiB
        kernel: PathBuf,
    },

    /// Ask Linux recovery to restart the Pi for one trial
    #[command(
        after_help = "Check pctl status and start pctl logs -f before the restart.
Use pctl boot 192.0.2.42 with the current recovery address from UART.",
        after_long_help = "Success confirms the restart request only. If SSH drops, check UART
before retrying. Start pctl logs -f in another pane before you boot.

  pctl status 192.0.2.42
  pctl boot 192.0.2.42

Watch UART for a fresh TRYBOOT and the expected image.
For the recovery address and card key, run pctl status --help."
    )]
    Boot {
        /// Current recovery address or SSH alias, without a username
        #[arg(value_name = "RECOVERY_HOST", value_parser = recovery_host)]
        host: String,
    },

    /// Select the original kernel for a future trial without restarting the Pi
    #[command(
        after_help = "Use pctl rollback 192.0.2.42 with the recovery address from UART.
Check the selection afterward with pctl status.",
        after_long_help = "Wait for Linux recovery to return after a failed trial. This changes
the image selected for the next pctl boot and leaves the Pi in recovery.

  pctl rollback 192.0.2.42
  pctl status 192.0.2.42

Verify the selection. The original kernel may also fail to boot.
For the recovery address and card key, run pctl status --help."
    )]
    Rollback {
        /// Current recovery address or SSH alias, without a username
        #[arg(value_name = "RECOVERY_HOST", value_parser = recovery_host)]
        host: String,
    },
}

#[derive(Args)]
pub struct Logs {
    /// Follow new events. Can record one idle Debug Probe
    #[arg(short, long)]
    pub follow: bool,
    /// Show only uart, pctl, mark or metrics
    #[arg(long, value_name = "NAME", value_parser = source)]
    pub source: Option<Source>,
    /// Show a window such as 30s, 5m, 2h or 1d
    #[arg(long, value_name = "AGE", value_parser = duration)]
    pub since: Option<Duration>,
    /// Limit initial events (default 100 unless --since)
    #[arg(short = 'n')]
    pub count: Option<usize>,
    /// Print one JSON event per line
    #[arg(long)]
    pub json: bool,
}

#[derive(Subcommand)]
pub enum Uart {
    /// List local Debug Probe ports and current readers
    #[command(
        after_help = "With one idle probe, run pctl logs -f before booting the Pi.",
        after_long_help = "Connect the probe to this computer over USB, then run pctl uart list.
Listing ports leaves existing readers alone. With one idle probe, run
pctl logs -f before booting the Pi. With several, choose an idle port
and see pctl uart capture --help."
    )]
    List,

    /// Record one Debug Probe in the foreground until Ctrl-C
    #[command(
        after_help = "Choose a port from pctl uart list. View events with pctl logs -f.",
        after_long_help = capture_help()
    )]
    Capture {
        /// Device path from pctl uart list (optional with one probe)
        #[arg(value_parser = nonblank)]
        port: Option<String>,
    },
}

const LOGS_HELP: &str = "By default, read the last 100 matching events. With --since, read the full
retained window unless -n also sets a limit. Use -n 0 for new events only.

  pctl logs --source uart --since 5m
  pctl logs -f -n 0
  pctl logs --source metrics --json

Start pctl logs -f before booting the Pi. Following all sources or UART can
claim one idle Debug Probe. Other filters only read the journal. Check the
current reader with pctl uart list. Ctrl-C stops this follower and any
capture it started.";

const MONITOR_HELP: &str = r#"Watch CPU, GPU, temperature and memory on a Pi running macOS.

Enable Remote Login on the Pi and set up key-based SSH access. Verify the
macOS host key first. Linux recovery uses a separate key, even at the same IP.

Replace the login and host with those you use for macOS.
  pctl monitor alex@pi.local
  pctl monitor alex@192.0.2.15 --duration 30s

Use pctl hosts to find an OpenSSH alias such as pi-macos.
  pctl monitor pi-macos
  pctl monitor pi-macos -F "./Lab files/config""#;

fn status_help() -> String {
    format!(
        r#"{LABEL}Find the recovery address{LABEL:#}
  Start pctl logs -f before boot, or read a recorded boot with
  pctl logs --source uart --since 1h. Check the current boot. If UART shows
  "Pectin recovery address 192.0.2.42 (eth0)", use 192.0.2.42.
  The KVM has its own address. pctl supplies the recovery user.

{LABEL}Check the card{LABEL:#}
  Card preparation (prepare.py) creates a matching known_hosts file.
  Use the controller's copy and the key authorized for this card.
  Keep the macOS key separate. Replace the example path and address.

  export PCTL_KNOWN_HOSTS=~/known_hosts
  pctl status 192.0.2.42

Check the selected image and free space before requesting a trial."#
    )
}

fn capture_help() -> String {
    let port = if cfg!(target_os = "macos") {
        "/dev/cu.usbmodem101"
    } else {
        "/dev/ttyACM0"
    };
    format!(
        "Use the idle port reported by pctl uart list. With just one probe,
you can omit the path. Start recording before powering on the Pi.

  pctl uart list
  pctl uart capture {port}

Capture only reads the Pi's UART. View events in another pane with
pctl logs -f. Keep a single reader on the port to avoid losing data."
    )
}

fn nonblank(value: &str) -> Result<String> {
    if value.trim().is_empty() {
        return Err("enter a nonempty value".into());
    }
    Ok(value.to_owned())
}

fn monitor_host(value: &str) -> Result<String> {
    validate_monitor_host(value)?;
    Ok(value.to_owned())
}

fn recovery_host(value: &str) -> Result<String> {
    validate_recovery_host(value)?;
    Ok(value.to_owned())
}

fn source(value: &str) -> Result<Source> {
    Source::parse(value).ok_or_else(|| "choose uart, pctl, mark or metrics".into())
}

fn duration(value: &str) -> Result<Duration> {
    let mut digits = value.chars();
    let unit = match digits.next_back() {
        Some('s') => 1_000,
        Some('m') => 60_000,
        Some('h') => 3_600_000,
        Some('d') => 86_400_000,
        _ => return Err("use a whole duration such as 10s, 5m, 2h or 1d".into()),
    };
    let millis = digits
        .as_str()
        .parse::<u64>()
        .ok()
        .and_then(|number| number.checked_mul(unit))
        .ok_or("expected a whole duration within range, such as 5m")?;
    Ok(Duration::from_millis(millis))
}

fn exit(mut error: clap::Error) -> ! {
    if error.kind() == ErrorKind::MissingRequiredArgument
        && env::args_os().nth(1).as_deref() == Some("monitor".as_ref())
    {
        let _ = writeln!(
            output::stderr(),
            "{BAD}error{BAD:#}  Missing macOS destination.\n\nUse your Pi's login and address\n  {BOLD}pctl monitor alex@pi.local{BOLD:#}\n\nOr use a configured SSH alias\n  {BOLD}pctl hosts{BOLD:#}\n  {BOLD}pctl monitor pi-macos{BOLD:#}\n\nFor setup, run pctl monitor --help."
        );
        process::exit(error.exit_code());
    }
    // Reuse the command's short example when a required operand is missing.
    if error.kind() == ErrorKind::MissingRequiredArgument
        && let Some(name) = env::args_os().nth(1)
        && let Some(subcommand) = Command::command().find_subcommand(name)
        && let Some(hint) = subcommand.get_after_help()
    {
        let hint = hint.to_string().replace('\n', "\n       ");
        error.insert(
            ContextKind::Suggested,
            ContextValue::StyledStrs(vec![hint.into()]),
        );
    }
    let message = error.render().ansi().to_string();
    if error.use_stderr() {
        let _ = write!(
            output::stderr(),
            "{}",
            output::wrap(&message, std::io::stderr())
        );
    } else {
        let _ = write!(
            output::stdout(),
            "{}",
            output::wrap(&message, std::io::stdout())
        );
    }
    process::exit(error.exit_code());
}

pub fn parse() -> Command {
    let parsed = if env::args_os().len() == 1 {
        Command::try_parse_from(["pctl", "--help"])
    } else {
        Command::try_parse()
    };
    let mut command = parsed.unwrap_or_else(|error| exit(error));
    match &mut command {
        Command::Logs(logs) if logs.count.is_none() && logs.since.is_none() => {
            logs.count = Some(100);
        }
        Command::Monitor {
            interval, duration, ..
        } => {
            if let Err(error) = validate_timing(*interval, *duration) {
                let mut cli = Command::command();
                cli.build();
                let error = cli
                    .find_subcommand_mut("monitor")
                    .expect("monitor is a declared command")
                    .error(ErrorKind::ValueValidation, error);
                exit(error);
            }
        }
        _ => {}
    }
    command
}
