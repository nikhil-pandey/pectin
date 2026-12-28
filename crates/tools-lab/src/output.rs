//! Presentation for human-readable reports. Machine output goes straight to its stream.
use std::env;
use std::io::{self, IsTerminal};

use anstream::{
    AutoStream,
    stream::{AsLockedWrite, RawStream},
};
use anstyle::{AnsiColor, Style};
use textwrap::core::display_width;

pub const BOLD: Style = Style::new().bold();
pub const DIM: Style = Style::new().dimmed();
pub const LABEL: Style = AnsiColor::Cyan.on_default();
pub const GOOD: Style = AnsiColor::Green.on_default();
pub const WARNING: Style = AnsiColor::Yellow.on_default();
pub const BAD: Style = AnsiColor::Red.on_default().bold();

pub fn interactive(stream: &impl IsTerminal) -> bool {
    stream.is_terminal() && env::var("TERM").as_deref() != Ok("dumb")
}

fn report(stream: impl RawStream + AsLockedWrite + IsTerminal) -> impl io::Write {
    // Even a forced color setting must keep pipes and dumb terminals plain.
    if interactive(&stream) && env::var_os("NO_COLOR").is_none() {
        AutoStream::auto(stream)
    } else {
        AutoStream::never(stream)
    }
}

pub fn stdout() -> impl io::Write {
    report(io::stdout())
}

pub fn stderr() -> impl io::Write {
    report(io::stderr())
}

// clap wraps descriptions, but usage lines and validation errors can still overflow.
pub fn wrap(text: &str, stream: impl std::os::fd::AsFd) -> String {
    let Some((width, _)) = terminal_size::terminal_size_of(stream) else {
        return text.to_owned();
    };
    let options = textwrap::Options::new(usize::from(width.0).max(1))
        .word_splitter(textwrap::WordSplitter::NoHyphenation)
        .break_words(false);
    textwrap::fill(text, options)
}

/// Keep names readable without letting a peer overwrite or reorder nearby text.
pub fn escape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_control()
            || matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            text.extend(ch.escape_debug());
        } else {
            text.push(ch);
        }
    }
    text
}

/// Truncate plain text by terminal columns before adding any styling.
pub fn fit(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    if display_width(text) <= width {
        return text.to_owned();
    }
    let mut columns = 0;
    for (index, ch) in text.char_indices() {
        columns += display_width(ch.encode_utf8(&mut [0; 4]));
        if columns >= width {
            return format!("{}…", &text[..index]);
        }
    }
    text.to_owned()
}
