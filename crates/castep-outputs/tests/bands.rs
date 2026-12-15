mod common;

use castep_outputs::parsers::bands::{parse_bands_bytes, parse_bands_str};
use castep_outputs::ParseOptions;
use common::*;
use serde_json::Value;

/// Python golden differences: keys are snake_case, `coords` is always empty for
/// `.bands` files and is not modelled.
fn adapt(golden: &mut Value) {
    rename_keys(
        golden,
        &[
            ("k-points", "k_points"),
            ("spin components", "spin_components"),
            ("Fermi energy", "fermi_energy"),
        ],
    );
    drop_keys(golden, &["coords"]);
}

#[test]
fn golden_parity() {
    let out = parse_bands_bytes(&input("test.bands"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("bands");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.bands", true, parse_bands_bytes);
}

#[test]
fn truncated_file_warns_about_missing_kpoints() {
    let bytes = input("test.bands");
    let cut = String::from_utf8_lossy(&bytes);
    let k2 = cut.find("K-point     2").unwrap();
    let out = parse_bands_str(&cut[..k2], &ParseOptions::default()).unwrap();
    assert_eq!(out.data.bands.len(), 1);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn spin_polarised_channels() {
    let bytes = input("test.bands");
    let out = parse_bands_bytes(&bytes, &ParseOptions::default()).unwrap();
    let k2 = &out.data.bands[1];
    assert!(k2.spin_comp);
    assert!(k2.band.is_none());
    assert_eq!(k2.band_up.as_ref().map(Vec::len), Some(3));
    assert_eq!(k2.band_down.as_ref().map(Vec::len), Some(3));
}

#[test]
fn overflow_eigenvalue_warns() {
    let text = "K-point 1 0.0 0.0 0.0 0.5\nSpin component 1\n   *********\n   -1.0\n";
    let out = parse_bands_str(text, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.bands[0].band, Some(vec![-1.0]));
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn no_kpoints_is_an_error() {
    assert!(parse_bands_str("Number of k-points 2\n", &ParseOptions::default()).is_err());
}
