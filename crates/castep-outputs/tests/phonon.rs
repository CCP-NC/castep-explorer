mod common;

use castep_outputs::parsers::phonon::parse_phonon_bytes;
use castep_outputs::ParseOptions;
use common::*;
use serde_json::Value;

/// Golden complex numbers are `{real, imag}`; the Rust schema uses `{re, im}`.
fn adapt(golden: &mut Value) {
    at_key(golden, "qpts", |qpts| {
        each(qpts, |qpt| {
            at_key(qpt, "eigenvectors", |modes| {
                each(modes, |mode| {
                    each(mode, |c| rename_keys(c, &[("real", "re"), ("imag", "im")]));
                });
            });
        });
    });
}

#[test]
fn golden_parity() {
    let out = parse_phonon_bytes(&input("test.phonon"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("phonon");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.phonon", true, parse_phonon_bytes);
}
