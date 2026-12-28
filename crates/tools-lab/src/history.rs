//! Terminal filters and rendering for pctl logs.
use std::io::{self, Write};
use std::thread;
use std::time::Duration;

use crate::{
    cli::Logs,
    output::{self, BOLD, DIM, LABEL, WARNING},
};
use pectin_tools_lab::{
    Result,
    logs::{Batch, Cursor, Journal, Kind, Source, now_ms},
    uart,
};

pub fn time(ms: u64) -> String {
    let seconds = ms / 1000;
    format!(
        "{:02}:{:02}:{:02}.{:03}Z",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
        ms % 1000
    )
}

struct View {
    source: Option<Source>,
    since: Option<u64>,
    json: bool,
    terminal: bool,
    day: Option<u64>,
}

impl View {
    fn show(&mut self, rows: &Batch, count: Option<usize>) -> io::Result<usize> {
        let matching = rows.events().filter(|event| {
            self.source.is_none_or(|source| source == event.source)
                && self.since.is_none_or(|ms| event.time_ms >= ms)
        });
        let recent = matching
            .rev()
            .take(count.unwrap_or(usize::MAX))
            .collect::<Vec<_>>();
        let mut out = output::stdout();
        for event in recent.iter().rev() {
            if self.json {
                writeln!(io::stdout().lock(), "{}", event.json())?;
                continue;
            }
            let day = event.time_ms / 86_400_000;
            if self.terminal && self.day != Some(day) {
                let label = match (now_ms() / 86_400_000).checked_sub(day) {
                    Some(0) => "Today".to_owned(),
                    Some(1) => "Yesterday".to_owned(),
                    Some(n) => format!("{n} days ago"),
                    None => "Future timestamp".to_owned(),
                };
                writeln!(out, "{BOLD}{label} · UTC{BOLD:#}")?;
                self.day = Some(day);
            }
            if event.kind == Kind::Boot {
                writeln!(out, "{BOLD}────────── Pi boot ──────────{BOLD:#}")?;
            }
            let style = match event.source {
                Source::Uart => LABEL,
                Source::Pctl => BOLD,
                Source::Mark => WARNING,
                Source::Metrics => anstyle::Style::new(),
            };
            let source = if self.terminal {
                format!("{:<7}", event.source.as_str())
            } else {
                format!("[{}]", event.source.as_str())
            };
            writeln!(
                out,
                "{DIM}{}{DIM:#} {style}{source}{style:#} {}",
                time(event.time_ms),
                output::escape(&event.text())
            )?;
        }
        out.flush()?;
        Ok(recent.len())
    }
}

pub fn run(options: Logs) -> Result<()> {
    let mut view = View {
        source: options.source,
        since: options
            .since
            .map(|age| now_ms().saturating_sub(age.as_millis() as u64)),
        json: options.json,
        terminal: !options.json && output::interactive(&io::stdout()),
        day: None,
    };
    let journal = Journal::open()?;
    let mut cursor = Cursor::default();
    let shown = view.show(&journal.read(&mut cursor)?, options.count)?;
    if !options.follow {
        if shown == 0 && view.terminal && options.count != Some(0) {
            let hint = match options.source {
                Some(Source::Metrics) => {
                    "Start a recording with pctl monitor. See pctl monitor --help."
                }
                Some(Source::Mark) => "Add a note with pctl mark \"Display asleep\".",
                Some(Source::Pctl) => "Follow controller events with pctl logs -f --source pctl.",
                Some(Source::Uart) => "Check for a Debug Probe with pctl uart list.",
                _ => "Run pctl logs -f to follow new events.",
            };
            writeln!(
                output::stderr(),
                "No matching events.\n{}",
                output::wrap(hint, io::stderr())
            )?;
        }
        return Ok(());
    }
    if view.terminal {
        writeln!(
            output::stderr(),
            "{BOLD}Following new events{BOLD:#}  ·  Ctrl-C to stop"
        )?;
    }
    if matches!(options.source, None | Some(Source::Uart)) {
        if let Some(recorder) = uart::Recorder::claim(journal.clone())? {
            thread::spawn(move || {
                if let Err(error) = recorder.capture(None, crate::print_status) {
                    let _ = writeln!(
                        output::stderr(),
                        "{WARNING}UART unavailable{WARNING:#}  {}. Still following the journal.",
                        output::escape(&error.to_string())
                    );
                }
            });
        } else {
            writeln!(
                output::stderr(),
                "Another pctl recorder owns this journal. Check pctl uart list for the current reader."
            )?;
        }
    }
    loop {
        thread::sleep(Duration::from_millis(100));
        let rows = journal.read(&mut cursor)?;
        if !rows.is_empty() {
            view.show(&rows, None)?;
        }
    }
}
