//! Line-tracking reader: the Rust counterpart of Python's `FileWrapper`.

use std::io::BufRead;

use crate::error::{Diagnostic, ParseError, Severity};

/// Wraps a [`BufRead`], handing out one line at a time from a reused buffer.
///
/// * line numbers are 1-based and follow `unread`;
/// * trailing `\n` / `\r\n` is stripped;
/// * invalid UTF-8 is replaced rather than rejected, so odd bytes in
///   a comment never abort a parse;
/// * diagnostics raised through [`LineReader::warn`] are stamped with the line
///   most recently returned.
pub struct LineReader<R: BufRead> {
    inner: R,
    buf: String,
    raw: Vec<u8>,
    line_number: usize,
    pushed_back: bool,
    eof: bool,
    warnings: Vec<Diagnostic>,
}

impl<R: BufRead> LineReader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            buf: String::new(),
            raw: Vec::new(),
            line_number: 0,
            pushed_back: false,
            eof: false,
            warnings: Vec::new(),
        }
    }

    /// 1-based number of the line most recently returned (0 before any read).
    pub fn line_number(&self) -> usize {
        self.line_number
    }

    /// Read the next line without its terminator, or `None` at end of file.
    pub fn next_line(&mut self) -> Result<Option<&str>, ParseError> {
        if self.pushed_back {
            self.pushed_back = false;
            self.line_number += 1;
            return Ok(Some(self.buf.as_str()));
        }
        if self.eof {
            return Ok(None);
        }
        self.raw.clear();
        let n = self.inner.read_until(b'\n', &mut self.raw)?;
        if n == 0 {
            self.eof = true;
            return Ok(None);
        }
        while matches!(self.raw.last(), Some(b'\n' | b'\r')) {
            self.raw.pop();
        }
        self.buf.clear();
        match std::str::from_utf8(&self.raw) {
            Ok(s) => self.buf.push_str(s),
            Err(_) => self.buf.push_str(&String::from_utf8_lossy(&self.raw)),
        }
        self.line_number += 1;
        Ok(Some(self.buf.as_str()))
    }

    /// Push the line most recently returned back, so the next call to
    /// [`next_line`](Self::next_line) yields it again. Only one level is supported;
    /// calling it twice in a row, or before any read, is a no-op.
    pub fn unread(&mut self) {
        if !self.pushed_back && self.line_number > 0 {
            self.pushed_back = true;
            self.line_number -= 1;
        }
    }

    /// Look at the next line without consuming it.
    pub fn peek_line(&mut self) -> Result<Option<&str>, ParseError> {
        let had = self.next_line()?.is_some();
        if had {
            self.unread();
            Ok(Some(self.buf.as_str()))
        } else {
            Ok(None)
        }
    }

    /// Record a warning stamped with the current line number.
    pub fn warn(&mut self, message: impl Into<String>) {
        let line = Some(self.line_number);
        self.warnings.push(Diagnostic {
            line,
            severity: Severity::Warning,
            message: message.into(),
        });
    }

    /// Record an informational diagnostic stamped with the current line number.
    pub fn info(&mut self, message: impl Into<String>) {
        let line = Some(self.line_number);
        self.warnings.push(Diagnostic {
            line,
            severity: Severity::Info,
            message: message.into(),
        });
    }

    /// Record a warning against an explicit line.
    pub fn warn_at(&mut self, line: usize, message: impl Into<String>) {
        self.warnings.push(Diagnostic::warning(Some(line), message));
    }

    pub fn warnings(&self) -> &[Diagnostic] {
        &self.warnings
    }

    pub fn take_warnings(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.warnings)
    }

    /// Build a syntax error at the current line.
    pub fn syntax_error(&self, message: impl Into<String>) -> ParseError {
        ParseError::Syntax {
            line: self.line_number,
            message: message.into(),
        }
    }

    /// Build an unexpected-EOF error at the current line.
    pub fn eof_error(&self, message: impl Into<String>) -> ParseError {
        ParseError::UnexpectedEof {
            line: self.line_number,
            message: message.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn reader(s: &str) -> LineReader<Cursor<&[u8]>> {
        LineReader::new(Cursor::new(s.as_bytes()))
    }

    #[test]
    fn strips_crlf_and_counts() {
        let mut r = reader("a\r\nb\n\nc");
        assert_eq!(r.next_line().unwrap(), Some("a"));
        assert_eq!(r.next_line().unwrap(), Some("b"));
        assert_eq!(r.next_line().unwrap(), Some(""));
        assert_eq!(r.line_number(), 3);
        assert_eq!(r.next_line().unwrap(), Some("c"));
        assert_eq!(r.next_line().unwrap(), None);
        assert_eq!(r.next_line().unwrap(), None);
    }

    #[test]
    fn peek_and_unread() {
        let mut r = reader("a\nb\n");
        assert_eq!(r.peek_line().unwrap(), Some("a"));
        assert_eq!(r.line_number(), 0);
        assert_eq!(r.next_line().unwrap(), Some("a"));
        r.unread();
        assert_eq!(r.line_number(), 0);
        assert_eq!(r.next_line().unwrap(), Some("a"));
        assert_eq!(r.next_line().unwrap(), Some("b"));
        assert_eq!(r.peek_line().unwrap(), None);
    }

    #[test]
    fn warnings_are_stamped() {
        let mut r = reader("a\nb\n");
        r.next_line().unwrap();
        r.next_line().unwrap();
        r.warn("oops");
        assert_eq!(r.warnings()[0].line, Some(2));
    }

    #[test]
    fn invalid_utf8_is_lossy() {
        let mut r = LineReader::new(Cursor::new(&b"ab\xffcd\n"[..]));
        assert_eq!(r.next_line().unwrap(), Some("ab\u{fffd}cd"));
    }
}
