mod common;

use castep_outputs::parsers::ts::{parse_ts_bytes, parse_ts_str};
use castep_outputs::ParseOptions;
use common::*;
use serde_json::{Map, Value};

/// Python golden differences: atom blocks keyed `H_1` become an `atoms` list; the
/// alias keys `E`/`h`/`R`/`F` are dropped in favour of `energy`, `lattice_vectors`,
/// `position` and `force`.
fn adapt(golden: &mut Value) {
    for key in ["reagent", "product", "test"] {
        at_key(golden, key, |v| each(v, adapt_structure));
    }
}

fn adapt_structure(s: &mut Value) {
    let Some(map) = s.as_object_mut() else { return };
    let atom_keys: Vec<String> = map
        .keys()
        .filter(|k| parse_atom_key(k).is_some())
        .cloned()
        .collect();
    let mut atoms = Map::new();
    for key in atom_keys {
        if let Some(mut atom) = map.remove(&key) {
            drop_keys(&mut atom, &["R", "F"]);
            atoms.insert(key, atom);
        }
    }
    if !atoms.is_empty() {
        let mut list = Value::Object(atoms);
        atom_map_to_list(&mut list, None);
        map.insert("atoms".to_owned(), list);
    }
    map.remove("E");
    map.remove("h");
}

#[test]
fn golden_parity() {
    let out = parse_ts_bytes(&input("test.ts"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("ts");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.ts", true, parse_ts_bytes);
}

#[test]
fn confirmation_only() {
    let out = parse_ts_str("TSConfirmation\n", &ParseOptions::default()).unwrap();
    assert_eq!(out.data.confirmation, Some(true));
    assert!(out.data.reagent.is_empty());
}

#[test]
fn malformed_block_header_is_skipped_with_warning() {
    let text = "REA x y\n H 1 0.0 0.0 0.0 <-- R\n\nPRO 1 1.0\n";
    let out = parse_ts_str(text, &ParseOptions::default()).unwrap();
    assert!(out.data.reagent.is_empty());
    assert_eq!(out.data.product.len(), 1);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn wrong_arity_energy_warns() {
    let text = "TST 1 0.5\n 1.0 2.0 3.0 <-- E\n\n";
    let out = parse_ts_str(text, &ParseOptions::default()).unwrap();
    assert!(out.data.test[0].energy.is_empty());
    assert_eq!(out.warnings.len(), 1);
}
