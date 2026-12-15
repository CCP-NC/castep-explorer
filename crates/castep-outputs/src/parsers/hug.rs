//! `.hug` files: points on the Hugoniot curve, one row per compression.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use crate::error::{ParseError, ParseOptions, ParseOutput};
use crate::num::{is_overflow, parse_f64};
use crate::reader::LineReader;

/// Contents of a `.hug` file, one entry per row in file order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]
pub struct HugData {
    /// Compression at each point, as written. The value is a ratio, although
    /// upstream documents it as a percentage change in lattice parameters.
    pub compression: Vec<f64>,
    /// Temperature at each point, as written in the file.
    pub temperature: Vec<f64>,
    /// Pressure at each point, as written in the file.
    pub pressure: Vec<f64>,
    /// Total energy at each point, as written in the file.
    pub energy: Vec<f64>,
}

/// The first four whitespace-separated numbers on a line, as upstream's
/// `re.search` over `labelled_floats` finds them. The first number must be
/// preceded by whitespace, and trailing text is ignored.
fn find_row(line: &str) -> Option<[f64; 4]> {
    let leading_ws = line.starts_with(char::is_whitespace);
    let toks: Vec<&str> = line.split_whitespace().collect();
    toks.windows(4).enumerate().find_map(|(i, w)| match w {
        _ if i == 0 && !leading_ws => None,
        [a, b, c, d] => Some([parse_f64(a)?, parse_f64(b)?, parse_f64(c)?, parse_f64(d)?]),
        _ => None,
    })
}

pub fn parse_hug_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<HugData>, ParseError> {
    let mut r = LineReader::new(reader);
    let mut data = HugData::default();
    while let Some(line) = r.next_line()? {
        match find_row(line) {
            Some([compression, temperature, pressure, energy]) => {
                data.compression.push(compression);
                data.temperature.push(temperature);
                data.pressure.push(pressure);
                data.energy.push(energy);
            }
            None => {
                if line.split_whitespace().any(is_overflow) {
                    r.warn("overflow ('*') in Hugoniot row; row skipped");
                }
            }
        }
    }
    if data.compression.is_empty() {
        return Err(r.syntax_error("no Hugoniot rows found in .hug file"));
    }
    ParseOutput::finish(data, r.take_warnings(), options)
}

super::text_entry_points!(parse_hug_reader, parse_hug_str, parse_hug_bytes, HugData);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_need_leading_whitespace() {
        assert_eq!(
            find_row(" 0.5 1.0 2.0 3.0 <-- tag"),
            Some([0.5, 1.0, 2.0, 3.0])
        );
        assert_eq!(find_row("0.5 1.0 2.0 3.0"), None);
        assert_eq!(find_row("a 0.5 1.0 2.0 3.0"), Some([0.5, 1.0, 2.0, 3.0]));
        assert_eq!(find_row(" 0.5 1.0 2.0"), None);
    }

    #[test]
    fn overflow_row_is_skipped_with_warning() {
        let out = parse_hug_str(
            " 0.5 ******** 2.0 3.0\n 0.6 1.0 2.0 3.0\n",
            &ParseOptions::default(),
        )
        .unwrap();
        assert_eq!(out.data.compression, vec![0.6]);
        assert_eq!(out.warnings.len(), 1);
    }

    #[test]
    fn empty_file_is_an_error() {
        assert!(parse_hug_str("\n", &ParseOptions::default()).is_err());
    }
}
