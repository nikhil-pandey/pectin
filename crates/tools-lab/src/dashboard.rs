//! Keep the live view in the shell. Pipes receive one plain summary per sample.
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::time::{Duration, Instant};

use pectin_tools_lab::Sample;
use terminal_size::{Height, Width, terminal_size_of};
use textwrap::core::display_width;

use crate::output::{self, BOLD, DIM, GOOD, LABEL, WARNING, escape, fit};

const MIN_COLUMN: usize = 36;
const GAP: usize = 5;
const TWO_COLUMNS: usize = MIN_COLUMN * 2 + GAP;
const CLOCK_WIDTH: usize = 19; // Two spaces and "2400 MHz measured".

pub struct Dashboard {
    interactive: bool,
    continuous: bool,
    interval: Duration,
    lines: usize,
    started: Option<Instant>,
    samples: u64,
    residency: BTreeMap<u32, f64>,
    last: Option<Sample>,
}

impl Dashboard {
    pub fn new(host: &str, continuous: bool, interval: Duration) -> io::Result<Self> {
        let interactive = output::interactive(&io::stdout());
        if interactive {
            let (width, height) = size();
            let mut notice = fit(&format!("Connecting to {}", escape(host)), width);
            let stop = "  Ctrl-C to stop";
            if !fits_dashboard(width, height)
                && display_width(&notice) + display_width(stop) <= width
            {
                notice.push_str(stop);
            }
            writeln!(output::stdout(), "{DIM}{notice}{DIM:#}")?;
        }
        Ok(Self {
            interactive,
            continuous,
            interval,
            lines: usize::from(interactive),
            started: None,
            samples: 0,
            residency: BTreeMap::new(),
            last: None,
        })
    }

    pub fn show(&mut self, sample: &Sample) -> io::Result<()> {
        if !self.interactive {
            return summary(sample);
        }
        self.samples += 1;
        self.started.get_or_insert_with(Instant::now);
        for level in &sample.residency {
            *self.residency.entry(level.mhz).or_default() += level.seconds;
        }

        let (width, height) = size();
        if !fits_dashboard(width, height) {
            self.lines = 0;
            self.last = None;
            return writeln!(
                output::stdout(),
                "{}",
                brief(sample, self.samples == 1, width)
            );
        }

        let rows = self.rows(sample, width, height, false);
        self.last = Some(sample.clone());
        self.draw(&rows)
    }

    pub fn finish(&mut self, success: bool) -> io::Result<()> {
        if !self.interactive {
            return Ok(());
        }
        let (width, height) = size();
        if success {
            if let Some(sample) = self.last.take()
                && fits_dashboard(width, height)
            {
                return self.draw(&self.rows(&sample, width, height, true));
            }
            let done = fit("✓ Complete", width);
            writeln!(output::stdout(), "{GOOD}{done}{GOOD:#}")
        } else {
            // SSH may have printed diagnostics below the frame. Leave them intact.
            let stopped = fit("Recording stopped", width);
            writeln!(output::stdout(), "{WARNING}{stopped}{WARNING:#}")
        }
    }

    fn draw(&mut self, rows: &[String]) -> io::Result<()> {
        // Cursor movement still works with NO_COLOR. Only the report goes through anstream.
        let mut cursor = io::stdout().lock();
        if self.lines > 0 {
            write!(cursor, "\x1b[{}F\x1b[J", self.lines)?;
        }
        self.lines = rows.len();
        writeln!(output::stdout(), "{}", rows.join("\n"))?;
        cursor.flush()
    }

    fn rows(&self, sample: &Sample, width: usize, height: usize, complete: bool) -> Vec<String> {
        let wide = width >= TWO_COLUMNS;
        let status = if complete {
            "✓ Complete"
        } else {
            "● Recording"
        };
        let room = width - display_width(status) - 2;
        let host = fit(&escape(&sample.host), room);
        let elapsed = self.started.unwrap().elapsed().as_secs_f64().round() as u64;
        let mut timing = clock(elapsed);
        let interval = format!("  ·  every {}s", self.interval.as_secs());
        let available = room.saturating_sub(display_width(&host) + 2);
        if wide && display_width(&timing) + display_width(&interval) <= available {
            timing.push_str(&interval);
        }
        let mut title = format!("{GOOD}{status}{GOOD:#}  {BOLD}{host}{BOLD:#}");
        if display_width(&timing) <= available {
            title = pair(&title, &format!("{DIM}{timing}{DIM:#}"), width);
        }
        let utc = if wide {
            format!("{DIM}{} UTC{DIM:#}", clock(sample.time_ms / 1000 % 86400))
        } else {
            String::new()
        };
        let info = identity(
            sample,
            width.saturating_sub(display_width(&utc) + usize::from(wide)),
        );
        let mut rows = vec![title, pair(&info, &utc, width), String::new()];

        let column = if wide { (width - GAP) / 2 } else { width };
        let primary = (column - CLOCK_WIDTH).min(22);
        let cpu = if self.samples == 1 {
            "Waiting".into()
        } else {
            number(sample.cpu_percent, 0, "%")
        };
        let cpu = busy("CPU busy", &cpu, sample.measured_mhz, "measured", primary);
        let gpu = busy(
            "GPU busy",
            &number(sample.gpu_percent, 0, "%"),
            sample.gpu_mhz,
            "reported",
            primary,
        );
        let swap = reading(
            "Swap used",
            &number(sample.swap_used_mib, 0, " MiB"),
            primary,
        );
        let sensors = if wide { column - GAP } else { primary };
        let temp = reading("SoC temp", &number(sample.temperature_c, 1, "°C"), sensors);
        let fan = reading("Fan port", &fan(sample), sensors);
        let core = reading("VDD_CORE", &number(sample.vdd_core_w, 2, " W"), sensors);
        if wide {
            columns(&mut rows, &[cpu, gpu, swap], &[temp, fan, core], column);
        } else {
            rows.extend([cpu, gpu, temp, swap, core, fan]);
        }

        let missing = rows[3..].iter().any(|line| line.contains('—'));
        rows.push(String::new());
        // Reserve a heading per table, the footer and the gaps between sections.
        let space = height.saturating_sub(rows.len() + if wide { 3 } else { 5 });
        let count = if wide {
            space
        } else {
            space.saturating_sub(3).max(2)
        };
        let states = self.states(column, count.min(5));
        let count = if wide {
            space
        } else {
            space.saturating_sub(states.len() - 1)
        };
        let processes = processes(sample, column, count.min(5));
        if wide {
            columns(&mut rows, &states, &processes, column);
        } else {
            rows.extend(states);
            rows.push(String::new());
            rows.extend(processes);
        }
        rows.push(if missing {
            format!("{DIM}— unavailable{DIM:#}")
        } else {
            String::new()
        });
        rows.push(self.footer(width, complete));
        rows
    }

    fn footer(&self, width: usize, complete: bool) -> String {
        let mut saved = if self.samples == 1 {
            "Baseline saved".into()
        } else {
            format!("{} samples saved", self.samples)
        };
        let stop = if complete {
            ""
        } else if width >= TWO_COLUMNS && !self.continuous {
            "  ·  Ctrl-C to stop early"
        } else {
            "  ·  Ctrl-C to stop"
        };
        if display_width(&saved) + display_width(stop) > width {
            saved = format!("{} saved", self.samples);
        }
        saved.push_str(stop);
        let replay = "  ·  pctl logs --source metrics";
        if display_width(&saved) + display_width(replay) <= width {
            saved.push_str(replay);
        }
        format!("{DIM}{saved}{DIM:#}")
    }

    fn states(&self, width: usize, count: usize) -> Vec<String> {
        let total: f64 = self.residency.values().sum();
        let mut rows = vec![format!("{BOLD}CPU frequency{BOLD:#}")];
        if total <= 0.0 {
            let message = if self.samples == 1 {
                "Waiting for first CPU interval…"
            } else if self.residency.is_empty() {
                "— No governor data"
            } else {
                "Waiting for reported time…"
            };
            rows.push(format!("{DIM}{message}{DIM:#}"));
            return rows;
        }
        let share = format!("share of {}s", decimal(total));
        if display_width(&share) + 15 <= width {
            rows[0].push_str(&format!("  {DIM}{share}{DIM:#}"));
        }
        let mut levels: Vec<_> = self
            .residency
            .iter()
            .filter(|(_, s)| **s > 0.0)
            .map(|(&mhz, &seconds)| (Some(mhz), seconds))
            .collect();
        // Keep the busiest states, still ordered by frequency, and account for the rest.
        if levels.len() > count {
            levels.sort_by(|a, b| b.1.total_cmp(&a.1));
            let other = levels.drain(count - 1..).map(|(_, s)| s).sum();
            levels.sort_by_key(|&(mhz, _)| mhz);
            levels.push((None, other));
        }
        for (mhz, seconds) in levels {
            let name = match mhz {
                Some(mhz) => format!("{mhz} MHz"),
                None => "Other".into(),
            };
            let fraction = (seconds / total).clamp(0., 1.);
            let span = width - name.len().max(8) - 9;
            let filled = (span as f64 * fraction).round() as usize;
            let bar = "█".repeat(filled);
            let rest = "·".repeat(span - filled);
            rows.push(format!(
                "{name:<8}  {LABEL}{bar}{LABEL:#}{DIM}{rest}{DIM:#} {:>5.1}%",
                fraction * 100.
            ));
        }
        rows
    }
}

fn processes(sample: &Sample, width: usize, count: usize) -> Vec<String> {
    let mut rows = vec![format!(
        "{BOLD}Top processes{BOLD:#}  {DIM}1 core = 100%{DIM:#}"
    )];
    if sample.processes.is_empty() {
        rows.push(format!("{DIM}— No process data{DIM:#}"));
    }
    for process in sample.processes.iter().take(count) {
        let pid = format!("{:>5}", process.pid);
        let cpu = number(Some(process.cpu_percent), 1, "%");
        let room = width.saturating_sub(pid.len() + cpu.len() + 4);
        let name = fit(&escape(&process.name), room);
        rows.push(pair(&format!("{pid}  {name}"), &cpu, width));
    }
    rows
}

fn identity(sample: &Sample, width: usize) -> String {
    let mut fields = Vec::new();
    if let Some(bytes) = sample.memory_bytes {
        fields.push(format!("{} GiB", decimal(bytes as f64 / 1073741824.)));
    }
    if let Some(version) = &sample.os_version {
        fields.push(format!("macOS {}", escape(version)));
    }
    if let Some(model) = &sample.model {
        let model = escape(model);
        if fields.is_empty() {
            return fit(&model, width);
        }
        let room = width.saturating_sub(display_width(&fields.join(" · ")) + 3);
        let short = model.strip_prefix("Raspberry ").unwrap_or(&model);
        let label = if display_width(&model) <= room {
            &model
        } else if display_width(short) <= room {
            short
        } else {
            short.strip_prefix("Pi ").unwrap_or(short)
        };
        if room > 0 {
            fields.insert(0, fit(label, room));
        }
    }
    fit(&fields.join(" · "), width)
}

fn columns(rows: &mut Vec<String>, left: &[String], right: &[String], width: usize) {
    for index in 0..left.len().max(right.len()) {
        let a = left.get(index).map_or("", String::as_str);
        let b = right.get(index).map_or("", String::as_str);
        let gap = " ".repeat(width.saturating_sub(display_width(a)) + GAP);
        rows.push(format!("{a}{gap}{b}"));
    }
}

fn pair(label: &str, value: &str, width: usize) -> String {
    if value.is_empty() {
        return label.to_owned();
    }
    let gap = " ".repeat(
        width
            .saturating_sub(display_width(label) + display_width(value))
            .max(1),
    );
    format!("{label}{gap}{value}")
}

fn reading(label: &str, value: &str, width: usize) -> String {
    pair(&format!("{LABEL}{label}{LABEL:#}"), value, width)
}

fn busy(
    label: &str,
    value: &str,
    mhz: Option<impl Into<f64>>,
    source: &str,
    width: usize,
) -> String {
    let primary = reading(label, &format!("{BOLD}{value}{BOLD:#}"), width);
    let Some(mhz) = mhz else {
        return pair(&primary, "Clock —", width + CLOCK_WIDTH);
    };
    let mut clock = format!("{:.0} MHz", mhz.into());
    if display_width(&clock) + display_width(source) + 2 <= CLOCK_WIDTH {
        clock.push_str(&format!(" {DIM}{source}{DIM:#}"));
    }
    pair(&primary, &clock, width + CLOCK_WIDTH)
}

fn fan(sample: &Sample) -> String {
    match (sample.fan_rpm, sample.fan_duty_percent) {
        _ if sample.fan_route.as_deref() == Some("disabled") => "Disabled".to_owned(),
        (Some(rpm), _) => format!("{rpm} RPM"),
        (_, Some(duty)) => format!("{duty}% PWM"),
        _ if sample.fan_route.as_deref() == Some("external") => "External".to_owned(),
        _ => "—".to_owned(),
    }
}

fn number(value: Option<impl Into<f64>>, precision: usize, unit: &str) -> String {
    value.map_or_else(
        || "—".to_owned(),
        |v| format!("{:.precision$}{unit}", v.into()),
    )
}

fn decimal(value: f64) -> String {
    format!("{value:.1}").trim_end_matches(".0").to_owned()
}

fn clock(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn summary(sample: &Sample) -> io::Result<()> {
    writeln!(
        io::stdout().lock(),
        "{}Z  {}  CPU {}  {}  GPU {}  {}  SoC {}  Fan port {}  Swap {}  VDD_CORE {}",
        clock(sample.time_ms / 1000 % 86400),
        fit(&escape(&sample.host), 128),
        number(sample.cpu_percent, 1, "%"),
        number(sample.measured_mhz, 0, " MHz"),
        number(sample.gpu_percent, 0, "%"),
        number(sample.gpu_mhz, 0, " MHz"),
        number(sample.temperature_c, 1, "°C"),
        fan(sample),
        number(sample.swap_used_mib, 0, " MiB"),
        number(sample.vdd_core_w, 2, " W"),
    )
}

fn brief(sample: &Sample, baseline: bool, width: usize) -> String {
    let mut line = fit(
        &escape(&sample.host),
        width.saturating_sub(11).max(width.min(6)),
    );
    let cpu = if baseline {
        "Baseline".into()
    } else {
        format!("CPU {}", number(sample.cpu_percent, 0, "%"))
    };
    for field in [
        cpu,
        format!("{}Z", clock(sample.time_ms / 1000 % 86400)),
        format!("GPU {}", number(sample.gpu_percent, 0, "%")),
        number(sample.temperature_c, 1, "°C"),
        number(sample.measured_mhz, 0, " MHz"),
    ] {
        if display_width(&line) + display_width(&field) + 2 <= width {
            line.push_str("  ");
            line.push_str(&field);
        }
    }
    line
}

fn fits_dashboard(width: usize, height: usize) -> bool {
    (width >= TWO_COLUMNS && height >= 12) || (width >= MIN_COLUMN && height >= 18)
}

// Leave a column against autowrap and a row for the prompt.
fn size() -> (usize, usize) {
    let (Width(columns), Height(rows)) =
        terminal_size_of(io::stdout()).unwrap_or((Width(80), Height(24)));
    (
        usize::from(columns.saturating_sub(1)).min(96),
        usize::from(rows.saturating_sub(1)),
    )
}
