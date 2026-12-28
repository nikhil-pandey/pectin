//! Read-only sampling over one SSH session with the installed macOS account.
use std::fmt::{Display, Write as _};
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use crate::logs::{now_ms, quote};
use crate::{Result, SshFailure, host, ssh, validate_monitor_host};

#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub time_ms: u64,
    pub host: String,
    pub model: Option<String>,
    pub os_version: Option<String>,
    pub memory_bytes: Option<u64>,
    pub cpu_percent: Option<f64>,
    pub measured_mhz: Option<f64>,
    pub residency: Vec<Residency>,
    pub temperature_c: Option<f64>,
    pub fan_route: Option<String>,
    pub fan_rpm: Option<u32>,
    pub fan_duty_percent: Option<u32>,
    pub gpu_percent: Option<u32>,
    pub gpu_mhz: Option<u32>,
    pub gpu_memory_bytes: Option<u64>,
    pub swap_used_mib: Option<f64>,
    pub swap_total_mib: Option<f64>,
    pub vdd_core_w: Option<f64>,
    pub processes: Vec<Process>,
}

#[derive(Clone, Debug)]
pub struct Residency {
    pub mhz: u32,
    /// Time at this clock since the last valid publication.
    pub seconds: f64,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    /// macOS ps reports recent usage in units of one CPU, independently of iostat.
    pub cpu_percent: f64,
}

pub fn validate_timing(interval: Duration, duration: Option<Duration>) -> Result<()> {
    let seconds = interval.as_secs();
    if !(1..=i32::MAX as u64).contains(&seconds) || interval.subsec_nanos() != 0 {
        return Err("expected a positive whole-second interval within iostat's range".into());
    }
    if let Some(limit) = duration {
        if limit < interval {
            return Err("--duration must span at least one --interval".into());
        }
        if limit.as_secs() / seconds >= i32::MAX as u64 {
            return Err("duration outside iostat's sample range".into());
        }
    }
    Ok(())
}

/// Emit the baseline immediately and each complete interval within the requested duration.
pub fn monitor(
    host: &str,
    config: Option<&Path>,
    interval: Duration,
    duration: Option<Duration>,
    mut diagnostics: impl Write + Send,
    receive: impl FnMut(&Sample) -> io::Result<()>,
) -> Result<()> {
    validate_timing(interval, duration)?;
    validate_monitor_host(host)?;
    let (user, host) = host
        .split_once('@')
        .map_or((None, host), |(user, host)| (Some(user), host));
    let mut ssh = ssh(host)?;
    if let Some(user) = user {
        ssh.arg("-l").arg(user);
    }
    if let Some(path) = config {
        ssh.arg("-F").arg(path);
    }
    let seconds = interval.as_secs();
    ssh.args([
        "-oServerAliveInterval=10",
        "-oServerAliveCountMax=3",
        host,
        "/bin/sh",
        "-s",
        "--",
        "-w",
    ])
    .arg(seconds.to_string());
    let mut expected = None;
    if let Some(limit) = duration {
        let intervals = limit.as_secs() / seconds;
        expected = Some(intervals + 1);
        ssh.arg("-c").arg((intervals + 1).to_string());
    }

    // No login shell quoting or temporary files. The remote command contains
    // only fixed arguments and decimal counts. Diagnostics stay off the journal.
    let mut child = ssh
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run {}: {error}", host::SSH))?;
    let stream = BufReader::new(child.stdout.take().unwrap());
    let errors = BufReader::new(child.stderr.take().unwrap());
    let (result, status, problem) = std::thread::scope(|scope| {
        let stderr = scope.spawn(move || {
            let mut failure = None;
            for line in errors.split(b'\n').map_while(std::result::Result::ok) {
                let _ = diagnostics.write_all(&line);
                let _ = diagnostics.write_all(b"\n");
                failure = failure.or_else(|| SshFailure::classify(&String::from_utf8_lossy(&line)));
            }
            failure
        });
        let sent = child
            .stdin
            .take()
            .unwrap()
            .write_all(include_bytes!("sample.sh"));
        let result = sent.and_then(|()| read_samples(host, stream, receive));
        if result.is_err() {
            let _ = child.kill();
        }
        (result, child.wait(), stderr.join().unwrap())
    });
    let status = status?;
    if !status.success()
        && let Some(problem) = problem
    {
        return Err(problem.into());
    }
    let count = result?;
    if !status.success() {
        return Err(format!("macOS SSH failed with {status}").into());
    }
    if expected != Some(count) {
        return Err(format!("macOS sampler ended unexpectedly after {count} samples").into());
    }
    Ok(())
}

fn read_samples(
    host: &str,
    input: impl BufRead,
    mut receive: impl FnMut(&Sample) -> io::Result<()>,
) -> io::Result<u64> {
    let mut identity = Sample {
        host: host.to_owned(),
        ..Sample::default()
    };
    let mut previous = Vec::new();
    let mut count = 0;
    let mut lines = input.lines();
    while let Some(line) = lines.next() {
        let line = line?;
        let line = line.trim();
        let Some(idle) = line.strip_prefix("idle ") else {
            if count == 0 {
                if let Some(value) = line.strip_prefix("hw.model: ") {
                    identity.model = Some(value.to_owned());
                } else if let Some(value) = line.strip_prefix("hw.memsize: ") {
                    identity.memory_bytes = value.parse().ok();
                } else if let Some(value) = line.strip_prefix("kern.osproductversion: ") {
                    identity.os_version = Some(value.to_owned());
                } else if let Some(value) = line
                    .strip_prefix(r#""product-name" = <""#)
                    .and_then(|text| text.strip_suffix(r#"">"#))
                {
                    identity.model = Some(value.to_owned());
                }
            }
            continue;
        };

        let mut sample = identity.clone();
        // iostat's first row is an uptime average. Later rows are interval
        // averages across all cores. It exposes no per-core counters.
        if count > 0 {
            sample.cpu_percent = percent(idle).map(|idle| f64::from(100 - idle));
        }
        let mut properties = String::new();
        loop {
            let line = lines.next().ok_or_else(|| {
                io::Error::new(io::ErrorKind::UnexpectedEof, "incomplete macOS sample")
            })??;
            let line = line.trim();
            if line == "end" {
                break;
            } else if let Some(swap) = line.strip_prefix("vm.swapusage: ") {
                sample.swap_used_mib = swap_mib(swap, "used");
                sample.swap_total_mib = swap_mib(swap, "total");
            } else if line.starts_with('"') {
                properties.push_str(line);
                properties.push('\n');
            } else if let Some(process) = process(line) {
                sample.processes.push(process);
            }
        }
        sample.time_ms = now_ms();
        sample.registry(&properties, &mut previous);
        receive(&sample)?;
        count += 1;
    }
    Ok(count)
}

fn percent(value: &str) -> Option<u32> {
    value.parse().ok().filter(|&n| n <= 100)
}

fn nonnegative(value: &str) -> Option<f64> {
    value
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn swap_mib(swap: &str, key: &str) -> Option<f64> {
    let (_, tail) = swap.split_once(key)?;
    let reading = tail
        .trim_start()
        .strip_prefix("= ")?
        .split_ascii_whitespace()
        .next()?;
    nonnegative(reading.strip_suffix('M')?)
}

fn process(line: &str) -> Option<Process> {
    let (pid, rest) = line.split_once(char::is_whitespace)?;
    let (cpu, name) = rest.trim_start().split_once(char::is_whitespace)?;
    Some(Process {
        pid: pid.parse().ok()?,
        cpu_percent: nonnegative(cpu)?,
        name: name.trim().to_owned(),
    })
}

impl Sample {
    fn registry(&mut self, properties: &str, previous: &mut Vec<(u32, u64)>) {
        let property = |key: &str| {
            properties.lines().find_map(|line| {
                let (name, value) = line.split_once(" = ")?;
                (name.trim_matches('"') == key).then(|| value.trim_matches('"'))
            })
        };
        let number = |key: &str| property(key)?.parse::<u32>().ok();
        self.measured_mhz = number("Pi5CPUMeasuredFrequencyHz")
            .filter(|&hz| hz != 0)
            .map(|hz| f64::from(hz) / 1e6);
        if let Some(counters) = property("Pi5CPUTimeInStateSeconds").and_then(counters) {
            self.residency = deltas(previous, &counters);
            *previous = counters;
        }
        // The drivers may retain the last numeric value when a sensor drops out.
        if property("Pi5SoCTemperatureValid") == Some("Yes") {
            self.temperature_c = number("Pi5SoCTemperatureMilliC").map(|n| f64::from(n) / 1000.);
        }
        self.fan_route = property("Pi5FanRoute").map(str::to_owned);
        self.fan_duty_percent = property("Pi5FanDutyPercent").and_then(percent);
        if property("Pi5FanTachValid") == Some("Yes") {
            self.fan_rpm = number("Pi5FanTach");
        }
        // Read one paired measurement from the published rail dictionary.
        if property("Pi5CoreRailValid") == Some("Yes")
            && let Some(rails) = property("Pi5PowerRails")
            && let Some((_, core)) = rails.split_once(r#""VDD_CORE"={"#)
            && let Some((fields, _)) = core.split_once('}')
        {
            self.vdd_core_w = field(fields, "Microwatts")
                .and_then(|v| v.parse::<u32>().ok())
                .map(|uw| f64::from(uw) / 1e6);
        }
        if let Some(stats) = property("PerformanceStatistics") {
            let stat = |key: &str| field(stats, key);
            self.gpu_percent = stat("Device Utilization %").and_then(percent);
            self.gpu_mhz = stat("Core Clock(MHz)")
                .and_then(|s| s.parse().ok())
                .filter(|&n| n > 0);
            self.gpu_memory_bytes = stat("In use system memory").and_then(|s| s.parse().ok());
        }
    }
}

fn field<'a>(fields: &'a str, key: &str) -> Option<&'a str> {
    fields
        .trim_matches(['{', '}'])
        .split(',')
        .find_map(|field| {
            let (name, value) = field.split_once('=')?;
            (name.trim_matches('"') == key).then_some(value)
        })
}

// The governor publishes MHz and cumulative tenths of a second. Work in
// integer tenths and rebaseline if the table changes or any counter resets.
fn counters(text: &str) -> Option<Vec<(u32, u64)>> {
    let mut values = Vec::new();
    for entry in text.split_ascii_whitespace() {
        let (clock, elapsed) = entry.split_once(':')?;
        let mhz = clock.parse().ok()?;
        let (seconds, fraction) = elapsed.split_once('.')?;
        if fraction.len() != 1 || mhz == 0 || values.last().is_some_and(|&(last, _)| mhz <= last) {
            return None;
        }
        let tenths = seconds
            .parse::<u64>()
            .ok()?
            .checked_mul(10)?
            .checked_add(fraction.parse().ok()?)?;
        values.push((mhz, tenths));
    }
    (!values.is_empty()).then_some(values)
}

fn deltas(previous: &[(u32, u64)], current: &[(u32, u64)]) -> Vec<Residency> {
    if previous.len() != current.len() {
        return Vec::new();
    }
    let mut levels = Vec::new();
    for (&(mhz, now), &(last_mhz, then)) in current.iter().zip(previous) {
        if mhz != last_mhz || now < then {
            return Vec::new();
        }
        levels.push(Residency {
            mhz,
            seconds: (now - then) as f64 / 10.,
        });
    }
    levels
}

impl Sample {
    pub(crate) fn summary(&self) -> String {
        let mut text = self.host.clone();
        if let Some(cpu) = self.cpu_percent {
            write!(text, "  CPU {cpu:.0}%").unwrap();
        }
        if let Some(mhz) = self.measured_mhz {
            write!(text, "  {mhz:.0} MHz").unwrap();
        }
        if let Some(temp) = self.temperature_c {
            write!(text, "  {temp:.1}°C").unwrap();
        }
        if let Some(rpm) = self.fan_rpm {
            write!(text, "  {rpm} RPM").unwrap();
        }
        if let Some(gpu) = self.gpu_percent {
            write!(text, "  GPU {gpu}%").unwrap();
        }
        if let Some(swap) = self.swap_used_mib {
            write!(text, "  swap {swap:.0} MiB").unwrap();
        }
        text
    }

    pub(crate) fn write_json(&self, row: &mut String) {
        row.push_str(r#"{"host":"#);
        quote(row, &self.host);
        for (name, value) in [
            ("model", &self.model),
            ("os_version", &self.os_version),
            ("fan_route", &self.fan_route),
        ] {
            write!(row, r#","{name}":"#).unwrap();
            match value {
                Some(text) => quote(row, text),
                None => row.push_str("null"),
            }
        }
        number(row, "memory_bytes", self.memory_bytes);
        number(row, "cpu_percent", self.cpu_percent);
        number(row, "measured_mhz", self.measured_mhz);
        number(row, "temperature_c", self.temperature_c);
        number(row, "fan_rpm", self.fan_rpm);
        number(row, "fan_duty_percent", self.fan_duty_percent);
        number(row, "gpu_percent", self.gpu_percent);
        number(row, "gpu_mhz", self.gpu_mhz);
        number(row, "gpu_memory_bytes", self.gpu_memory_bytes);
        number(row, "swap_used_mib", self.swap_used_mib);
        number(row, "swap_total_mib", self.swap_total_mib);
        number(row, "vdd_core_w", self.vdd_core_w);
        row.push_str(r#","residency":["#);
        for (index, level) in self.residency.iter().enumerate() {
            if index > 0 {
                row.push(',');
            }
            write!(
                row,
                r#"{{"mhz":{},"seconds":{}}}"#,
                level.mhz, level.seconds
            )
            .unwrap();
        }
        row.push_str(r#"],"processes":["#);
        for (index, process) in self.processes.iter().enumerate() {
            if index > 0 {
                row.push(',');
            }
            write!(
                row,
                r#"{{"pid":{},"cpu_percent":{},"name":"#,
                process.pid, process.cpu_percent
            )
            .unwrap();
            quote(row, &process.name);
            row.push('}');
        }
        row.push_str("]}");
    }
}

fn number(row: &mut String, name: &str, value: Option<impl Display>) {
    write!(row, r#","{name}":"#).unwrap();
    match value {
        Some(value) => write!(row, "{value}").unwrap(),
        None => row.push_str("null"),
    }
}
