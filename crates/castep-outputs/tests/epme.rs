mod common;

use castep_outputs::parsers::epme::{parse_epme_bytes, parse_epme_str, EpmeEntry};
use castep_outputs::types::Complex;
use castep_outputs::{ParseOptions, Severity};
use common::*;
use serde_json::Value;

/// Build the row the way upstream `castep_outputs` does, from one correct row.
///
/// TEST-ONLY EMULATION. Upstream slices the raw 14 columns wrongly, so its golden
/// output is not the correct value of each field. To compare with the golden we
/// rebuild the 14 raw columns from the correct entry (0-based: `[0..3]` are the
/// indices and band numbers, `[3]` ph_freq, `[4]` E_i, `[5]` E_f, `[6..9]` band-1
/// velocity, `[9..12]` band-2 velocity, `[12..14]` matrix element), then apply
/// upstream's slices literally:
/// `e_i = data[3]`, `e_f = data[4]`, `velocity = (data[5:8], data[8:11])`,
/// `e_p_matrix = complex(data[11], data[12])`.
fn upstream_view(row: &EpmeEntry) -> Value {
    let mut raw = [0.0; 14];
    raw[3] = row.ph_freq;
    raw[4] = row.e_i;
    raw[5] = row.e_f;
    raw[6..9].copy_from_slice(&row.velocity[0]);
    raw[9..12].copy_from_slice(&row.velocity[1]);
    raw[12] = row.e_p_matrix.re;
    raw[13] = row.e_p_matrix.im;

    let e_i = raw[3];
    let e_f = raw[4];
    let velocity = [raw[5..8].to_vec(), raw[8..11].to_vec()];
    let e_p_matrix = (raw[11], raw[12]);
    serde_json::json!({
        "kpt_i": row.kpt_i,
        "kpt_f": row.kpt_f,
        "ph_index": row.ph_index,
        "band_i": row.band_i,
        "band_f": row.band_f,
        "e_i": e_i,
        "e_f": e_f,
        "velocity": velocity,
        "e_p_matrix": { "re": e_p_matrix.0, "im": e_p_matrix.1 },
    })
}

/// Golden rows use `{real, imag}`; the Rust schema uses `{re, im}`.
fn adapt(golden: &mut Value) {
    at_key(golden, "data", |rows| {
        each(rows, |row| {
            at_key(row, "e_p_matrix", |c| {
                rename_keys(c, &[("real", "re"), ("imag", "im")]);
            });
        });
    });
}

#[test]
fn golden_parity() {
    let out = parse_epme_bytes(&input("test.epme"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("epme");
    adapt(&mut expected);
    let mut actual = to_value(&out.data);
    let rows: Vec<Value> = out.data.data.iter().map(upstream_view).collect();
    at_key(&mut actual, "data", |d| *d = Value::Array(rows));
    assert_close(&actual, &expected);
}

#[test]
fn first_row_matches_file() {
    let out = parse_epme_bytes(&input("test.epme"), &ParseOptions::default()).unwrap();
    let row = &out.data.data[0];
    assert_eq!(row.ph_freq, 0.000623);
    assert_eq!(row.e_i, -0.416805);
    assert_eq!(row.e_f, -0.365335);
    assert_eq!(row.velocity[0], [0.053174, 0.053174, 0.053174]);
    assert_eq!(row.velocity[1], [0.043401, 0.140949, 0.247426]);
    assert_eq!(row.e_p_matrix, Complex::new(0.000142, -0.000604));
}

#[test]
fn edge_cases() {
    check_edge_cases("test.epme", true, parse_epme_bytes);
}

const HEADER: &str = "\
 Electron-phonon coupling file
 Version           1
 All units are atomic units
 Unit cell volume   264.5
 Fermi Energy  -0.5E-002
 Number of bands:           4
 Number of phonon branches:           6
";

const KPT: &str = "Electron-Phonon coupling matrix elements between kpoints (    0.1    0.2    0.3) and (    0.4    0.5    0.6)\n";
const COLS: &str = "Ph index  Band_i  Band_f  ph_freq  E_i  E_f  velocity  EP Matrix Element\n";
/// A 14-column row as written by CASTEP.
const GOOD: &str = "1 1 2 0.000623 -0.416805 -0.153268 0.1 0.2 0.3 0.4 0.5 0.6 0.5 -0.25\n";

/// Header, one k-point pair line, column titles, then `rows`.
fn doc(rows: &[&str]) -> String {
    let mut s = format!("{HEADER}{KPT}{COLS}");
    rows.iter().for_each(|r| s.push_str(r));
    s
}

fn parse(
    s: &str,
) -> Result<
    castep_outputs::ParseOutput<castep_outputs::parsers::epme::EpmeData>,
    castep_outputs::ParseError,
> {
    parse_epme_str(s, &ParseOptions::default())
}

#[test]
fn header_and_row_values() {
    let out = parse(&doc(&[GOOD])).unwrap();
    assert_no_warnings(&out);
    let d = &out.data;
    assert_eq!(d.version, 1);
    assert_eq!(d.volume, 264.5);
    assert_eq!(d.fermi_energy, -0.005);
    assert_eq!((d.n_bands, d.n_branches), (4, 6));
    let row = &d.data[0];
    assert_eq!(row.kpt_i, [0.1, 0.2, 0.3]);
    assert_eq!(row.kpt_f, [0.4, 0.5, 0.6]);
    assert_eq!((row.ph_index, row.band_i, row.band_f), (1, 1, 2));
    assert_eq!(row.ph_freq, 0.000623);
    assert_eq!(row.e_i, -0.416805);
    assert_eq!(row.e_f, -0.153268);
    assert_eq!(row.velocity, [[0.1, 0.2, 0.3], [0.4, 0.5, 0.6]]);
    assert_eq!(row.e_p_matrix.re, 0.5);
    assert_eq!(row.e_p_matrix.im, -0.25);
}

#[test]
fn fortran_exponents_are_accepted() {
    let row = "1 1 1 0.0 -1.0D-1 2.0d0 0 0 0 0 0 0 1.5D+00 0\n";
    let out = parse(&doc(&[row])).unwrap();
    assert_eq!(out.data.data[0].e_i, -0.1);
    assert_eq!(out.data.data[0].e_f, 2.0);
    assert_eq!(out.data.data[0].e_p_matrix.re, 1.5);
}

#[test]
fn overflow_row_is_skipped_with_warning() {
    let bad = "1 1 1 0.0 ************ -0.1 0 0 0 0 0 0 0.5 0\n";
    let out = parse(&doc(&[bad, GOOD])).unwrap();
    assert_eq!(out.data.data.len(), 1);
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].severity, Severity::Warning);
    assert!(out.warnings[0].message.contains("overflow"));
    assert_eq!(out.warnings[0].line, Some(10));
}

#[test]
fn short_row_is_skipped_with_warning() {
    let out = parse(&doc(&["1 1 1 0.0 -0.1\n", GOOD])).unwrap();
    assert_eq!(out.data.data.len(), 1);
    assert_eq!(out.warnings.len(), 1);
    assert!(out.warnings[0].message.contains("truncated"));
}

#[test]
fn row_before_kpoint_pair_is_skipped() {
    let s = format!("{HEADER}{GOOD}");
    let out = parse(&s).unwrap();
    assert!(out.data.data.is_empty());
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn blank_lines_are_ignored() {
    let out = parse(&doc(&["\n", GOOD, "\n"])).unwrap();
    assert_no_warnings(&out);
    assert_eq!(out.data.data.len(), 1);
}

#[test]
fn trailing_columns_are_ignored() {
    let row = "1 1 2 0.000623 -0.416805 -0.153268 0.1 0.2 0.3 0.4 0.5 0.6 0.5 -0.25 99 98\n";
    let out = parse(&doc(&[row])).unwrap();
    assert_no_warnings(&out);
    assert_eq!(out.data.data.len(), 1);
}

#[test]
fn malformed_kpoint_line_warns() {
    let s = format!("{HEADER}Electron-Phonon coupling between kpoints (0.1 0.2)\nx\n{GOOD}");
    let out = parse(&s).unwrap();
    assert!(out.data.data.is_empty());
    assert!(out.warnings.len() >= 2);
}

#[test]
fn truncated_header_is_an_error() {
    assert!(parse(" Electron-phonon coupling file\n Version 1\n").is_err());
    assert!(parse("").is_err());
}

#[test]
fn unreadable_header_value_is_an_error() {
    let bad = HEADER.replace("Version           1", "Version           *****");
    assert!(parse_epme_str(&bad, &ParseOptions::default()).is_err());
}

#[test]
fn strict_mode_promotes_row_warning() {
    let bad = "1 1 1 0.0 ************ -0.1 0 0 0 0 0 0 0.5 0\n";
    let strict = ParseOptions {
        strict: true,
        ..Default::default()
    };
    assert!(parse_epme_str(&doc(&[bad]), &strict).is_err());
}
