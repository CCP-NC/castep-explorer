//! Multi-line block extraction (the Rust counterpart of upstream's `Block`).

use std::io::BufRead;

use crate::error::ParseError;
use crate::reader::LineReader;

/// An owned run of consecutive lines taken from the file.
#[derive(Debug, Clone, Default)]
pub struct Block {
    /// 1-based line number of the first line in the block.
    pub start_line: usize,
    pub lines: Vec<String>,
}

impl Block {
    pub fn new(start_line: usize, lines: Vec<String>) -> Self {
        Self { start_line, lines }
    }

    /// Read a block that began with `first` (already consumed from `r`) until
    /// `end` has matched `n_end` times (the matching line is included).
    ///
    /// Reaching EOF first yields `Ok(None)` plus a warning, unless `eof_possible`,
    /// in which case the partial block is returned.
    pub fn read_until<R: BufRead>(
        r: &mut LineReader<R>,
        first: &str,
        end: impl Fn(&str) -> bool,
        n_end: usize,
        eof_possible: bool,
    ) -> Result<Option<Block>, ParseError> {
        let start_line = r.line_number();
        let mut lines = vec![first.to_owned()];
        let mut found = 0;
        loop {
            let Some(line) = r.next_line()? else {
                if eof_possible {
                    return Ok(Some(Block::new(start_line, lines)));
                }
                r.warn_at(
                    start_line,
                    "truncated file: block starting here was not terminated; section skipped",
                );
                return Ok(None);
            };
            lines.push(line.to_owned());
            if end(line) {
                found += 1;
                if found >= n_end {
                    return Ok(Some(Block::new(start_line, lines)));
                }
            }
        }
    }

    /// Read exactly `n` further lines after `first`. EOF handling as in [`Block::read_until`].
    pub fn read_lines<R: BufRead>(
        r: &mut LineReader<R>,
        first: &str,
        n: usize,
        eof_possible: bool,
    ) -> Result<Option<Block>, ParseError> {
        let start_line = r.line_number();
        let mut lines = vec![first.to_owned()];
        for _ in 0..n {
            let Some(line) = r.next_line()? else {
                if eof_possible {
                    return Ok(Some(Block::new(start_line, lines)));
                }
                r.warn_at(
                    start_line,
                    "truncated file: block starting here is incomplete; section skipped",
                );
                return Ok(None);
            };
            lines.push(line.to_owned());
        }
        Ok(Some(Block::new(start_line, lines)))
    }

    /// Drop `fore` leading and `back` trailing lines (`remove_bounds`).
    pub fn remove_bounds(&mut self, fore: usize, back: usize) {
        let fore = fore.min(self.lines.len());
        self.lines.drain(..fore);
        self.start_line += fore;
        let keep = self.lines.len().saturating_sub(back);
        self.lines.truncate(keep);
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Line number (1-based, in the source file) of line `i` of the block.
    pub fn line_no(&self, i: usize) -> usize {
        self.start_line + i
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    /// A cursor supporting `next` / `rewind`, like iterating a Python `Block`.
    pub fn cursor(&self) -> Cursor<'_> {
        Cursor {
            block: self,
            pos: 0,
        }
    }
}

/// Sequential reader over a [`Block`] with one-line rewind.
#[derive(Debug, Clone)]
pub struct Cursor<'a> {
    block: &'a Block,
    pos: usize,
}

impl<'a> Iterator for Cursor<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let s = self.block.lines.get(self.pos)?;
        self.pos += 1;
        Some(s.as_str())
    }
}

impl Cursor<'_> {
    /// Step back one line.
    pub fn rewind(&mut self) {
        self.pos = self.pos.saturating_sub(1);
    }

    /// Source line number of the line most recently returned.
    pub fn line_no(&self) -> usize {
        self.block.start_line + self.pos.saturating_sub(1)
    }

    pub fn peek(&self) -> Option<&str> {
        self.block.lines.get(self.pos).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor as IoCursor;

    fn rdr(s: &str) -> LineReader<IoCursor<&[u8]>> {
        LineReader::new(IoCursor::new(s.as_bytes()))
    }

    #[test]
    fn until_with_count() {
        let mut r = rdr("start\na\n--\nb\n--\nafter\n");
        let first = r.next_line().unwrap().unwrap().to_owned();
        let b = Block::read_until(&mut r, &first, |l| l == "--", 2, false)
            .unwrap()
            .unwrap();
        assert_eq!(b.lines, ["start", "a", "--", "b", "--"]);
        assert_eq!(b.start_line, 1);
        assert_eq!(r.next_line().unwrap(), Some("after"));
    }

    #[test]
    fn truncated_block_warns() {
        let mut r = rdr("start\na\n");
        let first = r.next_line().unwrap().unwrap().to_owned();
        assert!(Block::read_until(&mut r, &first, |l| l == "--", 1, false)
            .unwrap()
            .is_none());
        assert_eq!(r.warnings().len(), 1);
        assert_eq!(r.warnings()[0].line, Some(1));
    }

    #[test]
    fn eof_possible_returns_partial() {
        let mut r = rdr("start\na\n");
        let first = r.next_line().unwrap().unwrap().to_owned();
        let b = Block::read_until(&mut r, &first, |l| l == "--", 1, true)
            .unwrap()
            .unwrap();
        assert_eq!(b.len(), 2);
        assert!(r.warnings().is_empty());
    }

    #[test]
    fn bounds_and_cursor() {
        let mut b = Block::new(10, vec!["h".into(), "x".into(), "y".into(), "t".into()]);
        b.remove_bounds(1, 1);
        assert_eq!(b.lines, ["x", "y"]);
        assert_eq!(b.start_line, 11);
        let mut c = b.cursor();
        assert_eq!(c.next(), Some("x"));
        assert_eq!(c.line_no(), 11);
        c.rewind();
        assert_eq!(c.next(), Some("x"));
        assert_eq!(c.next(), Some("y"));
        assert_eq!(c.next(), None);
    }
}
