mod common;

use castep_outputs::parsers::hug::{parse_hug_bytes, parse_hug_str};
use castep_outputs::ParseOptions;
use common::*;

#[test]
fn golden_parity() {
    let out = parse_hug_bytes(&input("test.hug"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    assert_close(&to_value(&out.data), &golden("hug"));
}

#[test]
fn edge_cases() {
    check_edge_cases("test.hug", true, parse_hug_bytes);
}

#[test]
fn rows_without_numbers_are_ignored() {
    let text = "Hugoniot header\n 0.99 36.3 0.41 0.15\n";
    let out = parse_hug_str(text, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.temperature, vec![36.3]);
    assert!(out.warnings.is_empty());
}
