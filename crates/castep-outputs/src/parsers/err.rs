//! `.err` files: a failure message followed by the CASTEP trace stack.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::reader::LineReader;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct ErrData {
    /// Message detailing cause of failure.
    pub message: String,
    /// Backtrace at point of failure, innermost routine first.
    pub stack: Vec<String>,
}

pub fn parse_err_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<ErrData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut message = String::new();
    let mut found = false;
    while let Some(line) = r.next_line()? {
        if line.contains("Current trace stack") {
            found = true;
            break;
        }
        message.push_str(line);
        message.push('\n');
    }
    if !found {
        return Err(r.eof_error("missing 'Current trace stack' marker in .err file"));
    }
    let mut stack = Vec::new();
    while let Some(line) = r.next_line()? {
        let line = line.trim();
        if !line.is_empty() {
            stack.push(line.to_owned());
        }
    }
    let data = ErrData {
        message: message.trim().to_owned(),
        stack,
    };
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(parse_err_reader, parse_err_str, parse_err_bytes, ErrData);
