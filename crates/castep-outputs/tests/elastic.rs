mod common;

use castep_outputs::parsers::elastic::{parse_elastic_bytes, parse_elastic_str};
use castep_outputs::ParseOptions;
use common::*;
use serde_json::{json, Value};

/// Python golden differences: `internal_strain` keeps its atoms as `Al_1`-style
/// keys next to `units`; the Rust schema lists them as `{species, index, value}`.
fn adapt(golden: &mut Value) {
    at_key(golden, "internal_strain", |s| {
        let units = s.get("units").cloned();
        drop_keys(s, &["units"]);
        atom_map_to_list(s, Some("value"));
        let atoms = s.take();
        *s = json!({ "units": units, "atoms": atoms });
    });
}

#[test]
fn golden_parity() {
    let out = parse_elastic_bytes(&input("test.elastic"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("elastic");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.elastic", true, parse_elastic_bytes);
}

#[test]
fn truncated_inside_internal_strain_warns() {
    let bytes = input("test.elastic");
    let text = String::from_utf8_lossy(&bytes);
    let cut = text.find("END Internal Strain").unwrap();
    let out = parse_elastic_str(&text[..cut], &ParseOptions::default()).unwrap();
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.data.internal_strain.unwrap().atoms.len(), 4);
}
