mod common;

use castep_outputs::bin_parsers::cst_esp::parse_cst_esp_bytes;
use castep_outputs::ParseOptions;
use common::*;
use serde_json::Value;

fn adapt(golden: &mut Value) {
    rename_keys_deep(golden, &[("real", "re"), ("imag", "im")], &[]);
}

/// One big-endian Fortran record with a 4-byte marker.
fn record(body: &[u8]) -> Vec<u8> {
    let m = (body.len() as u32).to_be_bytes();
    [&m[..], body, &m[..]].concat()
}

fn ints(vals: &[i32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn esp_record(nx: i32, ny: i32, re: f64) -> Vec<u8> {
    let mut body = ints(&[nx, ny]);
    body.extend(re.to_be_bytes());
    body.extend(0.0_f64.to_be_bytes());
    record(&body)
}

#[test]
fn golden_parity() {
    let out = parse_cst_esp_bytes(&input("test.cst_esp"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("cst_esp");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.cst_esp", false, parse_cst_esp_bytes);
}

#[test]
fn planes_beyond_grid_are_meta_gga() {
    let data = [
        record(&ints(&[1])),
        record(&ints(&[1, 1, 1])),
        esp_record(1, 1, 1.0),
        esp_record(1, 2, 2.0),
        esp_record(2, 1, 3.0),
    ]
    .concat();
    let out = parse_cst_esp_bytes(&data, &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    assert_eq!(out.data.esp.len(), 1);
    assert_eq!(out.data.esp[0].len(), 2);
    let mgga = out.data.mgga.expect("second x-plane is MGGA");
    assert_eq!(mgga.len(), 1);
    assert_eq!(mgga[0][0][0].re, 3.0);
}

#[test]
fn truncated_mid_record_keeps_complete_planes_with_warning() {
    let full = input("test.cst_esp");
    let cut = &full[..full.len() - 100];
    let out = parse_cst_esp_bytes(cut, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.esp.len(), 16);
    assert_eq!(out.data.esp[15].len(), 15);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn garbage_is_an_error() {
    assert!(parse_cst_esp_bytes(b"not a fortran file", &ParseOptions::default()).is_err());
}
