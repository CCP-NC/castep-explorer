mod common;

use castep_outputs::parsers::err::parse_err_bytes;
use castep_outputs::ParseOptions;
use common::*;

#[test]
fn golden_parity() {
    let out = parse_err_bytes(&input("test.err"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    assert_close(&to_value(&out.data), &golden("err"));
}

#[test]
fn edge_cases() {
    check_edge_cases("test.err", true, parse_err_bytes);
}

#[test]
fn missing_marker_is_an_error() {
    assert!(parse_err_bytes(b"just a message\n", &ParseOptions::default()).is_err());
}
