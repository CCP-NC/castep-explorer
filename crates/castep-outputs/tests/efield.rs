mod common;

use castep_outputs::parsers::efield::{parse_efield_bytes, parse_efield_str};
use castep_outputs::{ParseError, ParseOptions};
use common::*;
use serde_json::Value;

/// Python golden differences: the `Oscillator Q` key is snake_cased.
fn adapt(golden: &mut Value) {
    rename_keys(golden, &[("Oscillator Q", "oscillator_q")]);
}

#[test]
fn golden_parity() {
    let out = parse_efield_bytes(&input("test.efield"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("efield");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.efield", true, parse_efield_bytes);
}

#[test]
fn overflow_row_warns_and_is_skipped() {
    let text = "BEGIN Oscillator Strengths\n\
        1 1.0 2.0 3.0 4.0 5.0 6.0\n\
        2 ********* 2.0 3.0 4.0 5.0 6.0\n\
        3 1.0 2.0 3.0 4.0 5.0 6.0\n\
        END Oscillator Strengths\n";
    let out = parse_efield_str(text, &ParseOptions::default()).unwrap();
    let osc = &out.data.oscillator_strengths[0];
    assert_eq!(osc.freq, vec![1.0]);
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].line, Some(3));
}

#[test]
fn truncated_header_keeps_partial_data() {
    let out = parse_efield_str(
        "BEGIN header\n Number of ions 2\n Oscillator Q 50.0\n",
        &ParseOptions::default(),
    )
    .unwrap();
    assert_eq!(out.data.ions, Some(2));
    assert_eq!(out.data.oscillator_q, vec![50.0]);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn no_blocks_is_an_error() {
    let err = parse_efield_str("nothing here\n", &ParseOptions::default()).unwrap_err();
    assert!(matches!(err, ParseError::UnexpectedEof { .. }));
}
