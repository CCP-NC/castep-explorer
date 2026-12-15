mod common;

use castep_outputs::bin_parsers::epme_bin::parse_epme_bin_bytes;
use castep_outputs::{ParseError, ParseOptions};
use common::*;
use serde_json::{json, Map, Value};

fn adapt(golden: &mut Value) {
    rename_keys_deep(golden, &[("real", "re"), ("imag", "im")], &[]);
    if let Some(Value::Array(flat)) = golden.get("real_lattice").cloned() {
        golden["real_lattice"] = json!([flat[0..3], flat[3..6], flat[6..9]]);
    }
    at_key(golden, "ions", |v| atom_map_to_list(v, Some("value")));
    at_key(golden, "kpoints", kpoints_to_list);
}

/// `{"1_1": {...}}` (k-point `(ns, nk)`) -> `[{ns, nk, ...}]`.
fn kpoints_to_list(v: &mut Value) {
    let Value::Object(map) = v else { return };
    let mut out = Vec::with_capacity(map.len());
    for (key, val) in std::mem::take(map) {
        let (ns, nk) = key
            .split_once('_')
            .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)))
            .unwrap_or_else(|| panic!("bad k-point key {key:?}"));
        let mut entry = Map::new();
        entry.insert("ns".into(), json!(ns));
        entry.insert("nk".into(), json!(nk));
        if let Value::Object(fields) = val {
            entry.extend(fields);
        }
        out.push(Value::Object(entry));
    }
    *v = Value::Array(out);
}

#[test]
fn golden_parity() {
    let out = parse_epme_bin_bytes(&input("test.epme_bin"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("epme_bin");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.epme_bin", false, parse_epme_bin_bytes);
}

#[test]
fn truncated_phonon_block_keeps_earlier_blocks() {
    let mut bytes = input("test.epme_bin");
    bytes.truncate(bytes.len() - 10);
    let out = parse_epme_bin_bytes(&bytes, &ParseOptions::default()).unwrap();
    assert!(out.data.phonons.is_empty());
    assert!(!out.warnings.is_empty());
    assert_eq!(out.data.kpoints.len(), 2);
}

#[test]
fn epcoupling_pair_count_mismatch_is_an_error() {
    let mut bytes = input("test.epme_bin");
    let tag = b"EPCOUPLING";
    let start = bytes
        .windows(tag.len())
        .position(|w| w == tag)
        .expect("EPCOUPLING block");
    // Body (10 bytes) + trailing marker (4) + next leading marker (4): the
    // n_kpoint_pairs integer's last byte sits at start + 10 + 4 + 4 + 3.
    let idx = start + 21;
    assert_eq!(bytes[idx], 1);
    bytes[idx] = 2;
    let err = parse_epme_bin_bytes(&bytes, &ParseOptions::default()).unwrap_err();
    assert!(matches!(err, ParseError::Syntax { .. }), "{err}");
}

#[test]
fn wrong_block_name_is_an_error() {
    let mut bytes = input("test.epme_bin");
    let pos = bytes
        .windows(4)
        .position(|w| w == b"ATOM")
        .expect("ATOM block");
    bytes[pos..pos + 4].copy_from_slice(b"ATOX");
    assert!(parse_epme_bin_bytes(&bytes, &ParseOptions::default()).is_err());
}
