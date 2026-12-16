//! Fortran unformatted sequential record reader.
//!
//! A record is `marker | body | marker`, where `marker` holds the body length
//! as a 4- or 8-byte integer in big- or little-endian order and both markers
//! must agree. The layout is detected once per file: a candidate is accepted
//! when every record it frames is consistent (4-byte big-endian is tried first,
//! as in upstream `castep_outputs`).
//!
//! Inconsistent framing is a [`ParseError::Syntax`]. A record cut off by the end
//! of the input stops iteration with a [`Diagnostic`] warning, keeping the
//! complete records before it. For binary files the `line` of errors and
//! diagnostics is the 1-based record number.

use std::ops::Range;

use crate::error::{Diagnostic, ParseError};
use crate::types::Complex;

const LAYOUTS: [(usize, Endian); 4] = [
    (4, Endian::Big),
    (4, Endian::Little),
    (8, Endian::Big),
    (8, Endian::Little),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endian {
    Little,
    Big,
}

fn words<const N: usize, T>(rec: &[u8], f: impl Fn([u8; N]) -> T) -> Option<Vec<T>> {
    if rec.len() % N != 0 {
        return None;
    }
    rec.chunks_exact(N)
        .map(|c| <[u8; N]>::try_from(c).ok().map(&f))
        .collect()
}

fn scalar<T>(v: Vec<T>) -> Option<T> {
    let mut it = v.into_iter();
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

impl Endian {
    /// Decode a record as 4-byte signed integers.
    pub fn i32s(self, rec: &[u8]) -> Option<Vec<i32>> {
        match self {
            Endian::Big => words(rec, i32::from_be_bytes),
            Endian::Little => words(rec, i32::from_le_bytes),
        }
    }

    /// Decode a record as 8-byte signed integers.
    pub fn i64s(self, rec: &[u8]) -> Option<Vec<i64>> {
        match self {
            Endian::Big => words(rec, i64::from_be_bytes),
            Endian::Little => words(rec, i64::from_le_bytes),
        }
    }

    /// Decode a record as 4-byte reals.
    pub fn f32s(self, rec: &[u8]) -> Option<Vec<f32>> {
        match self {
            Endian::Big => words(rec, f32::from_be_bytes),
            Endian::Little => words(rec, f32::from_le_bytes),
        }
    }

    /// Decode a record as 8-byte reals.
    pub fn f64s(self, rec: &[u8]) -> Option<Vec<f64>> {
        match self {
            Endian::Big => words(rec, f64::from_be_bytes),
            Endian::Little => words(rec, f64::from_le_bytes),
        }
    }

    /// Decode a Fortran `LOGICAL` record (4-byte, non-zero is true).
    pub fn logicals(self, rec: &[u8]) -> Option<Vec<bool>> {
        self.i32s(rec)
            .map(|v| v.into_iter().map(|x| x != 0).collect())
    }

    /// Decode a `COMPLEX*16` record: interleaved `re, im` pairs of 8-byte reals.
    pub fn complexes(self, rec: &[u8]) -> Option<Vec<Complex>> {
        let vals = self.f64s(rec)?;
        if vals.len() % 2 != 0 {
            return None;
        }
        let mut it = vals.into_iter();
        let mut out = Vec::new();
        while let (Some(re), Some(im)) = (it.next(), it.next()) {
            out.push(Complex::new(re, im));
        }
        Some(out)
    }
}

enum Frame {
    Complete { body: Range<usize>, next: usize },
    Truncated,
    Mismatch { leading: u64, trailing: u64 },
}

fn marker_at(data: &[u8], pos: usize, width: usize, endian: Endian) -> Option<u64> {
    let bytes = data.get(pos..pos.checked_add(width)?)?;
    match (width, endian) {
        (4, Endian::Big) => Some(u64::from(u32::from_be_bytes(
            <[u8; 4]>::try_from(bytes).ok()?,
        ))),
        (4, Endian::Little) => Some(u64::from(u32::from_le_bytes(
            <[u8; 4]>::try_from(bytes).ok()?,
        ))),
        (_, Endian::Big) => Some(u64::from_be_bytes(<[u8; 8]>::try_from(bytes).ok()?)),
        (_, Endian::Little) => Some(u64::from_le_bytes(<[u8; 8]>::try_from(bytes).ok()?)),
    }
}

/// Classify the record starting at `pos`. The body length is checked against
/// the input before any slicing, so a bogus length never costs an allocation.
fn frame_at(data: &[u8], pos: usize, width: usize, endian: Endian) -> Frame {
    let Some(leading) = marker_at(data, pos, width, endian) else {
        return Frame::Truncated;
    };
    let Some(body_start) = pos.checked_add(width) else {
        return Frame::Truncated;
    };
    let Ok(n) = usize::try_from(leading) else {
        return Frame::Truncated;
    };
    let Some(end) = body_start.checked_add(n) else {
        return Frame::Truncated;
    };
    let Some(next) = end.checked_add(width) else {
        return Frame::Truncated;
    };
    if next > data.len() {
        return Frame::Truncated;
    }
    match marker_at(data, end, width, endian) {
        Some(trailing) if trailing == leading => Frame::Complete {
            body: body_start..end,
            next,
        },
        Some(trailing) => Frame::Mismatch { leading, trailing },
        None => Frame::Truncated,
    }
}

/// Number of complete records framed by this layout, or `None` if any marker pair disagrees.
fn walk(data: &[u8], width: usize, endian: Endian) -> Option<usize> {
    let mut pos = 0;
    let mut complete = 0_usize;
    while pos < data.len() {
        match frame_at(data, pos, width, endian) {
            Frame::Complete { next, .. } => {
                complete += 1;
                pos = next;
            }
            Frame::Truncated => break,
            Frame::Mismatch { .. } => return None,
        }
    }
    Some(complete)
}

/// The consistent layout framing the most records; earlier entries win ties.
fn detect(data: &[u8]) -> Option<(usize, Endian)> {
    let mut best: Option<(usize, (usize, Endian))> = None;
    for (width, endian) in LAYOUTS {
        if let Some(n) = walk(data, width, endian).filter(|&n| n > 0) {
            match best {
                Some((count, _)) if count >= n => {}
                _ => best = Some((n, (width, endian))),
            }
        }
    }
    best.map(|(_, layout)| layout)
}

/// Sequential reader over the records of an in-memory Fortran unformatted file.
///
/// Record bodies are borrowed from the input, so iteration does not copy them.
pub struct FortranReader<'a> {
    data: &'a [u8],
    pos: usize,
    width: usize,
    endian: Endian,
    records: usize,
    warnings: Vec<Diagnostic>,
}

impl<'a> FortranReader<'a> {
    /// Detect the record layout of `data`. Empty input has no records and is accepted.
    pub fn new(data: &'a [u8]) -> Result<Self, ParseError> {
        let (width, endian) = if data.is_empty() {
            (4, Endian::Big)
        } else {
            detect(data).ok_or_else(|| ParseError::Syntax {
                line: 1,
                message: "not a Fortran unformatted file: record markers are inconsistent \
                          for 4/8-byte big/little-endian layouts"
                    .to_owned(),
            })?
        };
        Ok(Self {
            data,
            pos: 0,
            width,
            endian,
            records: 0,
            warnings: Vec::new(),
        })
    }

    pub fn endian(&self) -> Endian {
        self.endian
    }

    /// Number of records returned so far.
    pub fn records(&self) -> usize {
        self.records
    }

    /// Next record body, `Ok(None)` at end of input (or at a truncated record).
    pub fn next_record(&mut self) -> Result<Option<&'a [u8]>, ParseError> {
        if self.pos >= self.data.len() {
            return Ok(None);
        }
        let data = self.data;
        let number = self.records + 1;
        match frame_at(data, self.pos, self.width, self.endian) {
            Frame::Complete { body, next } => match data.get(body) {
                Some(rec) => {
                    self.pos = next;
                    self.records = number;
                    Ok(Some(rec))
                }
                None => {
                    self.truncated(number);
                    Ok(None)
                }
            },
            Frame::Truncated => {
                self.truncated(number);
                Ok(None)
            }
            Frame::Mismatch { leading, trailing } => Err(ParseError::Syntax {
                line: number,
                message: format!("record markers disagree: leading {leading}, trailing {trailing}"),
            }),
        }
    }

    fn truncated(&mut self, number: usize) {
        self.warnings.push(Diagnostic::warning(
            Some(number),
            format!(
                "input ends inside record {number}; keeping the {} complete records before it",
                self.records
            ),
        ));
        self.pos = self.data.len();
    }

    /// A [`ParseError::Syntax`] located at the most recently read record.
    pub fn syntax(&self, message: impl Into<String>) -> ParseError {
        ParseError::Syntax {
            line: self.records,
            message: message.into(),
        }
    }

    /// Record a warning at the most recently read record.
    pub fn warn(&mut self, message: impl Into<String>) {
        self.warnings
            .push(Diagnostic::warning(Some(self.records), message));
    }

    pub fn take_warnings(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.warnings)
    }

    /// Next record body; end of input is a [`ParseError::UnexpectedEof`].
    pub fn expect_record(&mut self, what: &str) -> Result<&'a [u8], ParseError> {
        match self.next_record()? {
            Some(rec) => Ok(rec),
            None => Err(ParseError::UnexpectedEof {
                line: self.records,
                message: format!("missing {what} record"),
            }),
        }
    }

    fn decode<T>(
        &mut self,
        what: &str,
        f: impl FnOnce(Endian, &[u8]) -> Option<T>,
    ) -> Result<T, ParseError> {
        let rec = self.expect_record(what)?;
        let endian = self.endian;
        f(endian, rec).ok_or_else(|| {
            self.syntax(format!(
                "{what}: {} bytes do not decode as the expected type",
                rec.len()
            ))
        })
    }

    fn count(&self, value: i32, what: &str) -> Result<usize, ParseError> {
        usize::try_from(value).map_err(|_| self.syntax(format!("{what}: negative count {value}")))
    }

    pub fn read_i32(&mut self, what: &str) -> Result<i32, ParseError> {
        self.decode(what, |e, r| e.i32s(r).and_then(scalar))
    }

    pub fn read_i32s(&mut self, what: &str) -> Result<Vec<i32>, ParseError> {
        self.decode(what, Endian::i32s)
    }

    /// A non-negative 4-byte integer, such as a count or a 1-based index.
    pub fn read_usize(&mut self, what: &str) -> Result<usize, ParseError> {
        let value = self.read_i32(what)?;
        self.count(value, what)
    }

    pub fn read_usizes(&mut self, what: &str) -> Result<Vec<usize>, ParseError> {
        let values = self.read_i32s(what)?;
        values.into_iter().map(|v| self.count(v, what)).collect()
    }

    pub fn read_i64s(&mut self, what: &str) -> Result<Vec<i64>, ParseError> {
        self.decode(what, Endian::i64s)
    }

    pub fn read_f32s(&mut self, what: &str) -> Result<Vec<f32>, ParseError> {
        self.decode(what, Endian::f32s)
    }

    pub fn read_f64(&mut self, what: &str) -> Result<f64, ParseError> {
        self.decode(what, |e, r| e.f64s(r).and_then(scalar))
    }

    pub fn read_f64s(&mut self, what: &str) -> Result<Vec<f64>, ParseError> {
        self.decode(what, Endian::f64s)
    }

    pub fn read_logicals(&mut self, what: &str) -> Result<Vec<bool>, ParseError> {
        self.decode(what, Endian::logicals)
    }

    pub fn read_complexes(&mut self, what: &str) -> Result<Vec<Complex>, ParseError> {
        self.decode(what, Endian::complexes)
    }

    /// A `CHARACTER` record as ASCII. Fortran blank padding is kept; callers trim.
    pub fn read_str(&mut self, what: &str) -> Result<String, ParseError> {
        let rec = self.expect_record(what)?;
        if !rec.is_ascii() {
            return Err(self.syntax(format!("{what}: character data is not ASCII")));
        }
        std::str::from_utf8(rec)
            .map(str::to_owned)
            .map_err(|_| self.syntax(format!("{what}: character data is not ASCII")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(n: u64, width: usize, endian: Endian) -> Vec<u8> {
        match (width, endian) {
            (4, Endian::Big) => (n as u32).to_be_bytes().to_vec(),
            (4, Endian::Little) => (n as u32).to_le_bytes().to_vec(),
            (_, Endian::Big) => n.to_be_bytes().to_vec(),
            (_, Endian::Little) => n.to_le_bytes().to_vec(),
        }
    }

    fn record(body: &[u8], width: usize, endian: Endian) -> Vec<u8> {
        let m = marker(body.len() as u64, width, endian);
        [m.clone(), body.to_vec(), m].concat()
    }

    fn i32_bytes(vals: &[i32], endian: Endian) -> Vec<u8> {
        vals.iter()
            .flat_map(|v| match endian {
                Endian::Big => v.to_be_bytes(),
                Endian::Little => v.to_le_bytes(),
            })
            .collect()
    }

    fn f64_bytes(vals: &[f64], endian: Endian) -> Vec<u8> {
        vals.iter()
            .flat_map(|v| match endian {
                Endian::Big => v.to_be_bytes(),
                Endian::Little => v.to_le_bytes(),
            })
            .collect()
    }

    fn sample(width: usize, endian: Endian) -> Vec<u8> {
        [
            record(&i32_bytes(&[1, -2, 3], endian), width, endian),
            record(&f64_bytes(&[1.5], endian), width, endian),
            record(b"Hello", width, endian),
        ]
        .concat()
    }

    #[test]
    fn reads_every_layout() {
        for endian in [Endian::Big, Endian::Little] {
            for width in [4, 8] {
                let data = sample(width, endian);
                let mut r = FortranReader::new(&data).unwrap();
                assert_eq!(r.endian(), endian, "width {width}");
                assert_eq!(r.read_i32s("ints").unwrap(), vec![1, -2, 3]);
                assert_eq!(r.read_f64("real").unwrap(), 1.5);
                assert_eq!(r.read_str("text").unwrap(), "Hello");
                assert!(r.next_record().unwrap().is_none());
                assert!(r.take_warnings().is_empty());
            }
        }
    }

    #[test]
    fn mismatched_leading_and_trailing_marker_is_an_error() {
        let mut data = sample(4, Endian::Big);
        let first_trailer = 4 + 12;
        data[first_trailer + 3] = 9;
        assert!(FortranReader::new(&data).is_err());

        let mut second = record(&i32_bytes(&[1], Endian::Big), 4, Endian::Big);
        second.extend(record(&i32_bytes(&[2], Endian::Big), 4, Endian::Big));
        let idx = second.len() - 1;
        second[idx] = 7;
        assert!(matches!(
            FortranReader::new(&second),
            Err(ParseError::Syntax { .. })
        ));
    }

    #[test]
    fn giant_length_is_rejected_without_allocating() {
        let giant = [0xFF, 0xFF, 0xFF, 0xFF, 1, 2, 3, 4];
        assert!(FortranReader::new(&giant).is_err());

        let data = [
            record(&i32_bytes(&[5], Endian::Big), 4, Endian::Big),
            giant.to_vec(),
        ]
        .concat();
        let mut r = FortranReader::new(&data).unwrap();
        assert_eq!(r.read_i32s("first").unwrap(), vec![5]);
        assert!(r.next_record().unwrap().is_none());
        let warnings = r.take_warnings();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].line, Some(2));
    }

    #[test]
    fn truncated_final_record_keeps_earlier_records() {
        let mut data = sample(4, Endian::Little);
        data.truncate(data.len() - 3);
        let mut r = FortranReader::new(&data).unwrap();
        assert_eq!(r.read_i32s("ints").unwrap(), vec![1, -2, 3]);
        assert_eq!(r.read_f64("real").unwrap(), 1.5);
        assert!(r.next_record().unwrap().is_none());
        let warnings = r.take_warnings();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].line, Some(3));
        assert!(matches!(
            r.read_str("text"),
            Err(ParseError::UnexpectedEof { .. })
        ));
    }

    #[test]
    fn empty_input_has_no_records() {
        let mut r = FortranReader::new(b"").unwrap();
        assert!(r.next_record().unwrap().is_none());
        assert!(matches!(
            r.read_i32("n"),
            Err(ParseError::UnexpectedEof { .. })
        ));
    }

    #[test]
    fn non_fortran_input_is_an_error() {
        assert!(FortranReader::new(b"hello world!").is_err());
        assert!(FortranReader::new(b"\xff\xfe\x00\x01garbage").is_err());
        assert!(FortranReader::new(b"ab").is_err());
    }

    #[test]
    fn typed_decode_rejects_wrong_lengths() {
        let data = record(b"12345", 4, Endian::Big);
        let mut r = FortranReader::new(&data).unwrap();
        assert!(matches!(
            r.read_i32s("ints"),
            Err(ParseError::Syntax { .. })
        ));

        let data = record(&i32_bytes(&[1, 2], Endian::Big), 4, Endian::Big);
        let mut r = FortranReader::new(&data).unwrap();
        assert!(matches!(r.read_i32("one"), Err(ParseError::Syntax { .. })));
    }

    #[test]
    fn logicals_complexes_and_negative_counts() {
        let data = [
            record(&i32_bytes(&[0, 1, -4], Endian::Big), 4, Endian::Big),
            record(
                &f64_bytes(&[1.0, 2.0, 3.0, 4.0], Endian::Big),
                4,
                Endian::Big,
            ),
            record(&i32_bytes(&[-1], Endian::Big), 4, Endian::Big),
        ]
        .concat();
        let mut r = FortranReader::new(&data).unwrap();
        assert_eq!(r.read_logicals("flags").unwrap(), vec![false, true, true]);
        assert_eq!(
            r.read_complexes("values").unwrap(),
            vec![Complex::new(1.0, 2.0), Complex::new(3.0, 4.0)]
        );
        assert!(matches!(
            r.read_usize("count"),
            Err(ParseError::Syntax { .. })
        ));
    }

    #[test]
    fn zero_length_records_are_valid() {
        let data = [
            record(&i32_bytes(&[7], Endian::Little), 8, Endian::Little),
            record(&[], 8, Endian::Little),
        ]
        .concat();
        let mut r = FortranReader::new(&data).unwrap();
        assert_eq!(r.endian(), Endian::Little);
        assert_eq!(r.read_i32("seven").unwrap(), 7);
        assert_eq!(r.next_record().unwrap(), Some(&[][..]));
    }
}
