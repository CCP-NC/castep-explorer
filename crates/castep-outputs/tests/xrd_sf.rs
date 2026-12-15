mod common;

use castep_outputs::parsers::xrd_sf::{parse_xrd_sf_bytes, parse_xrd_sf_str};
use castep_outputs::{ParseError, ParseOptions};
use common::*;
use serde_json::Value;

/// Python golden differences: `real`/`imag` become `re`/`im` on every complex value.
fn adapt(golden: &mut Value) {
    rename_keys_deep(golden, &[("real", "re"), ("imag", "im")], &[]);
}

#[test]
fn golden_parity() {
    let out = parse_xrd_sf_bytes(&input("test.xrd_sf"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("xrd_sf");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.xrd_sf", true, parse_xrd_sf_bytes);
}

#[test]
fn overflow_row_warns_and_is_skipped() {
    let text = "   h   k   l   Re(F_PAW)   Im(F_PAW)\n\
                0 0 0 ******** 1.0\n\
                1 0 0 2.0 3.0\n";
    let out = parse_xrd_sf_str(text, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.qvec, vec![[1, 0, 0]]);
    assert_eq!(out.data.f_paw.len(), 1);
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].line, Some(2));
}

#[test]
fn unknown_columns_go_to_other() {
    let text = "h k l Re(F_XX) Im(F_XX) Re(F_PAW) Im(F_PAW)\n0 0 1 1.0 2.0 3.0 4.0\n";
    let out = parse_xrd_sf_str(text, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.other["f_xx"][0].re, 1.0);
    assert_eq!(out.data.f_paw[0].im, 4.0);
}

#[test]
fn unpaired_column_warns() {
    let text = "h k l Re(F_PAW)\n0 0 0 1.0\n";
    let out = parse_xrd_sf_str(text, &ParseOptions::default()).unwrap();
    assert!(out.data.f_paw.is_empty());
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn empty_input_is_an_error() {
    let err = parse_xrd_sf_str("", &ParseOptions::default()).unwrap_err();
    assert!(matches!(err, ParseError::UnexpectedEof { .. }));
}
