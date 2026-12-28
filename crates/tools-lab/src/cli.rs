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

use crate::output::{self, BAD, BOLD, LABEL, WARNING};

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

{LABEL}Set up this controller{LABEL:#}
  init [PI]     Add or resume a Pi
  hosts         List saved devices
  discover      Find local SSH hints
  config        Show local paths
  doctor [PI]   Check setup

{LABEL}Watch a Pi{LABEL:#}
  status [PI]   Identify the OS
  monitor [PI]  Watch macOS metrics
  ssh [PI]      Open macOS shell
  logs -f       Follow logs and UART
  mark "TEXT"   Add a note
  uart list | capture [PORT]

{LABEL}Recovery{LABEL:#}
  prepare       Stage files on a Mac
  deploy PI KERNEL
  boot PI       Restart for one trial
  rollback PI   Select original image

Run pctl help COMMAND for examples."#
        );
    }
    format!(
        r#"{BOLD}Pectin · Raspberry Pi lab{BOLD:#}  Run on a Mac or Linux controller.

{LABEL}Get started{LABEL:#}
  {BOLD}init [PI]{BOLD:#}                Connect, prepare or resume a Pi
  {BOLD}hosts{BOLD:#}                    List saved Pis · add, edit, show, remove or refresh
  {BOLD}discover{BOLD:#}                 Find SSH aliases, probes and recorded addresses
  {BOLD}config{BOLD:#}                   Show controller paths
  {BOLD}doctor [PI]{BOLD:#}              Check setup and device access

{LABEL}Watch a Pi{LABEL:#}
  {BOLD}status [PI]{BOLD:#}              Identify macOS or Linux recovery
  {BOLD}monitor [PI]{BOLD:#}             Watch live macOS performance
  {BOLD}ssh [PI]{BOLD:#}                 Open a shell on macOS
  {BOLD}logs [-f]{BOLD:#}                Read events · -f can record an idle Debug Probe
  {BOLD}mark "TEXT"{BOLD:#}              Add a timestamped note
  {BOLD}uart list | capture{BOLD:#}      Find or record a Debug Probe

{LABEL}Linux recovery{LABEL:#}
  {BOLD}prepare{BOLD:#}                  Stage recovery files and optional Wi-Fi on a Mac
  {BOLD}deploy PI KERNEL{BOLD:#}         Stage and verify a trial kernel
  {BOLD}boot PI{BOLD:#}                  Restart the Pi for one trial
  {BOLD}rollback PI{BOLD:#}              Select original kernel for next trial · no restart

Start with {BOLD}pctl init{BOLD:#}. With one saved Pi, try {BOLD}pctl status{BOLD:#} or {BOLD}pctl monitor{BOLD:#}."#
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

    /// Connect a Pi, prepare a recovery card or resume setup by name
    Init(crate::setup::Init),

    /// Stage recovery files on a Mac with optional Wi-Fi, leaving the SD card alone
    #[command(
        after_help = "Run from the checkout root with the Alpine archive and a verified BOOT backup.
Wi-Fi is optional and applies only to Linux recovery. The builder prompts privately."
    )]
    Prepare,

    /// Show the local configuration, journal and key locations
    Config,

    /// Check local tools, saved SSH settings and the Pi's current status
    #[command(after_help = "With one saved Pi, pctl doctor checks it automatically.
Use pctl doctor --local to skip all SSH connections.")]
    Doctor {
        /// A name from pctl hosts
        #[arg(value_name = "PI")]
        name: Option<String>,
        /// Only check this computer
        #[arg(long, conflicts_with = "name")]
        local: bool,
    },

    /// Show local hints and optionally browse Bonjour for SSH hosts
    #[command(
        after_help = "Review the last recorded boot before using any address. SSH aliases
and recorded leases can be unrelated or stale. Use pctl init to save a Pi."
    )]
    Discover {
        /// Also browse local SSH advertisements without connecting
        #[arg(long)]
        bonjour: bool,
        /// Read aliases from this OpenSSH configuration
        #[arg(short = 'F', value_name = "FILE")]
        config: Option<PathBuf>,
    },

    /// Open an interactive SSH shell using a saved Pi's macOS login
    #[command(after_help = "Enable Remote Login and verify the macOS host key first.
With one saved Pi, use pctl ssh. Linux recovery has no interactive shell.")]
    Ssh {
        /// A name from pctl hosts
        #[arg(value_name = "PI")]
        name: Option<String>,
    },

    /// Manage Pis saved on this controller
    #[command(
        args_conflicts_with_subcommands = true,
        after_help = "With no arguments, list saved devices without connecting.
  pctl hosts add bench --macos alex@pi.local
  pctl hosts show bench
  pctl hosts edit bench
  pctl hosts --refresh
  pctl hosts remove bench

Use pctl hosts --ssh to list OpenSSH aliases, including other computers."
    )]
    Hosts {
        #[command(subcommand)]
        command: Option<HostAction>,
        /// Contact saved devices and update last seen
        #[arg(long,conflicts_with_all=["ssh","config"])]
        refresh: bool,
        /// List OpenSSH aliases instead of saved Pis
        #[arg(long)]
        ssh: bool,
        /// List aliases from a separate OpenSSH configuration
        #[arg(short = 'F', value_name = "FILE")]
        config: Option<PathBuf>,
    },

    /// Watch CPU, GPU, temperature and memory on a Pi running macOS
    #[command(
        after_help = "Try pctl monitor with one saved Pi, pctl monitor bench for a named Pi,
or pctl monitor alex@pi.local with your own macOS login and host.",
        long_about = MONITOR_HELP,
        after_long_help = "Use whole units such as 10s, 5m, 2h or 1d. Allow at least one interval.
The controller records a baseline, then samples until Ctrl-C or the time
limit. The Pi runs stock tools over SSH. Read saved samples with
pctl logs --source metrics."
    )]
    Monitor {
        /// Saved Pi, SSH alias, or macOS login such as alex@pi.local
        #[arg(value_name = "PI", value_parser = monitor_host)]
        host: Option<String>,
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

    /// Identify a saved Pi or check an explicit Linux recovery address
    #[command(after_help = "Try pctl status with one saved device, or pctl status bench.",
        after_long_help = status_help())]
    Status {
        /// Saved name or direct recovery address, e.g. 192.0.2.42
        #[arg(value_name = "PI", value_parser = recovery_host)]
        host: Option<String>,
    },

    /// Stage and verify a trial kernel while the Pi stays in Linux recovery
    #[command(
        after_help = "Check the recovery address with pctl status first.
Replace the address and path in pctl deploy 192.0.2.42 ./kernel_2712.img",
        after_long_help = r#"Use a kernel compatible with the installed system, drivers and firmware.
Recovery writes the inactive slot and checks the digest and arm64 header
before selecting it. The Pi stays in recovery.

Use a saved name or the current address from UART. Confirm Linux recovery.
  pctl status bench
  pctl deploy bench "./Trial images/kernel_2712.img"
  pctl status bench

If SSH disconnects, check the selection before taking another action.
For the recovery address and card key, run pctl status --help."#
    )]
    Deploy {
        /// Saved Pi name or current recovery address, without a username
        #[arg(value_name = "PI", value_parser = recovery_host)]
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

Use a saved name or the current address from UART. Confirm Linux recovery.
  pctl status bench
  pctl boot bench

Watch UART for a fresh TRYBOOT and the expected image.
For the recovery address and card key, run pctl status --help."
    )]
    Boot {
        /// Saved Pi name or current recovery address, without a username
        #[arg(value_name = "PI", value_parser = recovery_host)]
        host: String,
    },

    /// Select the original kernel for a future trial without restarting the Pi
    #[command(
        after_help = "Use pctl rollback 192.0.2.42 with the recovery address from UART.
Check the selection afterward with pctl status.",
        after_long_help = "Wait for Linux recovery to return after a failed trial. This changes
the image selected for the next pctl boot and leaves the Pi in recovery.

Use a saved name or the current address from UART.
  pctl rollback bench
  pctl status bench

Verify the selection. The original kernel may also fail to boot.
For the recovery address and card key, run pctl status --help."
    )]
    Rollback {
        /// Saved Pi name or current recovery address, without a username
        #[arg(value_name = "PI", value_parser = recovery_host)]
        host: String,
    },
}

#[derive(Subcommand)]
pub enum HostAction {
    /// Register a Pi or update its settings without connecting
    Add(crate::setup::Add),
    /// Edit a saved Pi's connections in the setup wizard
    Edit { name: String },
    /// Show settings and the last verified observation
    Show { name: String },
    /// Forget the local entry, keeping key files and the Pi unchanged
    Remove { name: String },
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
        /// Pi name with a saved probe or device path from pctl uart list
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

Use a saved name from pctl hosts, or an alias from pctl hosts --ssh.
With one saved Pi, omit the name. An explicit -F selects a direct SSH target.
  pctl monitor pi-macos
  pctl monitor pi-macos -F "./Lab files/config""#;

fn status_help() -> String {
    format!(
        r#"{LABEL}Saved devices{LABEL:#}
  Run pctl hosts for saved names. With one device, run pctl status.
  Use a name to check the configured systems on a specific Pi.
    pctl status bench

  Allow up to 8 seconds for macOS and 30 seconds for Linux recovery
  while it verifies the boot images. Watch UART with pctl logs -f.

  To save a recovery card, use its known_hosts file from pctl prepare.
  Add --identity FILE if the card uses a custom SSH key.
    pctl hosts add test --recovery 192.0.2.42 --known-hosts ./known_hosts
    pctl status test

{LABEL}Find the recovery address{LABEL:#}
  Start pctl logs -f before boot, or read a recorded boot with
  pctl logs --source uart --since 1h. Check the current boot. If UART shows
  "Pectin recovery address 192.0.2.42 (eth0)", use 192.0.2.42.
  The KVM has its own address. pctl supplies the recovery user.

{LABEL}Without saving a Pi{LABEL:#}
  A direct address checks Linux recovery. Supply this card's trusted
  known_hosts file. OpenSSH chooses the identity from its configuration.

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

With a saved probe serial, use the Pi name even if the port changes.
  pctl hosts add bench --update --probe SERIAL
  pctl uart capture bench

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
