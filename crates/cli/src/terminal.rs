//! What reaches the terminal: invoices, certificates and file names are
//! written by others and must not be able to drive it.

use std::io::{self, ErrorKind, Write};
use std::path::Path;

/// Control characters, and the bidirectional ones that disguise a text.
fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{61c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

/// Replaces each control character, and each whole ANSI `CSI` sequence, with `?`.
pub fn clean(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if !is_unsafe(c) {
            clean.push(c);
            continue;
        }
        clean.push('?');
        let csi = c == '\u{9b}' || (c == '\u{1b}' && chars.next_if_eq(&'[').is_some());
        if csi {
            while chars.next_if(|c| matches!(c, ' '..='?')).is_some() {}
            chars.next_if(|c| matches!(c, '@'..='~'));
        }
    }
    clean
}

pub fn clean_path(path: &Path) -> String {
    clean(&path.to_string_lossy())
}

/// JSON with every control character escaped: the serializer leaves those
/// above U+001F as they are. They can only be inside strings.
pub fn json(value: &serde_json::Value) -> String {
    let mut safe = String::new();
    // `{:#}` asks a `Value` for indented JSON.
    for c in format!("{value:#}").chars() {
        if c != '\n' && is_unsafe(c) {
            safe.push_str(&format!("\\u{:04x}", u32::from(c)));
        } else {
            safe.push(c);
        }
    }
    safe
}

/// A line on stderr; unlike `eprintln!` it does not panic if that is closed.
pub fn warn(line: &str) {
    let _ = writeln!(io::stderr(), "{line}");
}

/// Standard output that goes quiet when its reader leaves, as in `| head`, so
/// that the command ends with its own exit code.
pub struct Out<W> {
    inner: W,
    closed: bool,
}

impl<W: Write> Out<W> {
    pub fn new(inner: W) -> Out<W> {
        Out {
            inner,
            closed: false,
        }
    }
}

impl<W: Write> Write for Out<W> {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        if !self.closed {
            match self.inner.write(buffer) {
                Err(error) if error.kind() == ErrorKind::BrokenPipe => self.closed = true,
                other => return other,
            }
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.closed {
            match self.inner.flush() {
                Err(error) if error.kind() == ErrorKind::BrokenPipe => self.closed = true,
                other => return other,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_escape_sequences_and_control_characters() {
        assert_eq!(clean("ALFA \u{1b}[31mROSSA\n"), "ALFA ?ROSSA?");
        assert_eq!(clean("a\u{9b}1;2Hb\u{1b}]0;x\u{7}"), "a?b?]0;x?");
        assert_eq!(clean("fattura\u{202e}lmx.exe\r\t"), "fattura?lmx.exe??");
        assert_eq!(clean("Società [31m] €"), "Società [31m] €");
    }

    #[test]
    fn json_escapes_what_the_serializer_leaves() {
        let value = serde_json::json!(["a\u{9b}\u{7f}\u{1b}\n"]);
        let text = json(&value);
        assert!(text.chars().all(|c| c == '\n' || !c.is_control()));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&text).unwrap(),
            value
        );
    }

    struct Gone;

    impl Write for Gone {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_reader_that_leaves_is_not_an_error() {
        let mut out = Out::new(Gone);
        assert!(writeln!(out, "riga").is_ok());
        assert!(writeln!(out, "riga").is_ok());
        assert!(out.flush().is_ok());
    }
}
