mod common;

use castep_outputs::parsers::magres::{parse_magres_bytes, parse_magres_str};
use castep_outputs::ParseOptions;
use common::*;
use serde_json::Value;

/// Pair-keyed J-coupling map (`"H_1_H_1"`) -> list of `{atom_a, atom_b, value}`.
fn pair_map_to_list(v: &mut Value) {
    let Value::Object(map) = v else { return };
    let mut out = Vec::new();
    for (k, val) in std::mem::take(map) {
        let parts: Vec<&str> = k.split('_').collect();
        let [sa, ia, sb, ib] = parts.as_slice() else {
            panic!("bad pair key {k}")
        };
        let atom = |s: &str, i: &str| serde_json::json!({ "species": s, "index": i.parse::<u64>().unwrap() });
        out.push(serde_json::json!({
            "atom_a": atom(sa, ia),
            "atom_b": atom(sb, ib),
            "value": val,
        }));
    }
    *v = Value::Array(out);
}

/// Python golden differences: atom-keyed dicts become lists, tuple-pair keys
/// become `atom_a`/`atom_b`, the raw `ms`/`efg`/`isc*` keys are dropped in favour of
/// their aliases, and `atom_info` entries are flattened with species/index.
fn adapt(golden: &mut Value) {
    at_key(golden, "atoms", |a| {
        at_key(a, "coords", |c| atom_map_to_list(c, Some("value")))
    });
    at_key(golden, "magres", |m| {
        drop_keys(
            m,
            &[
                "ms",
                "efg",
                "efg_local",
                "efg_nonlocal",
                "isc",
                "isc_fc",
                "isc_orbital_p",
                "isc_orbital_d",
                "isc_spin",
            ],
        );
        at_key(m, "magnetic_resonance_shielding", |v| {
            atom_map_to_list(v, Some("value"))
        });
        at_key(m, "j_coupling_fc", pair_map_to_list);
    });
    at_key(golden, "atom_info", |v| atom_map_to_list(v, None));
}

#[test]
fn golden_parity() {
    let out = parse_magres_bytes(&input("test.magres"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("magres");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.magres", true, parse_magres_bytes);
}

#[test]
fn no_known_blocks_is_an_error() {
    assert!(parse_magres_str("#$magres-abinitio-v1.0\n[foo]\n", &ParseOptions::default()).is_err());
}

#[test]
fn unknown_isc_key_is_reported_as_info() {
    let text = "[calculation]\ncalc_code_version 23.1\n[/calculation]\n[magres]\nisc_weird H 1 H 1 1.0\n[/magres]\n";
    let out = parse_magres_str(text, &ParseOptions::default()).unwrap();
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].severity, castep_outputs::Severity::Info);
    assert!(out.data.magres.unwrap().j_coupling_fc.is_none());
}

#[test]
fn magres_old_without_atoms_still_parses_shielding() {
    let text = "[magres_old]\nH 1 Isotropic: 15.9 (ppm)\nH 1 Coordinates 0 0 0 A\n[/magres_old]\n";
    let out = parse_magres_str(text, &ParseOptions::default()).unwrap();
    let info = out.data.atom_info.unwrap();
    assert_eq!(info.len(), 1);
    assert_eq!(info[0].isotropic, Some(15.9));
    assert!(info[0].coords.is_none());
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn version_below_22_uses_three_char_species_split() {
    let text = "[calculation]\ncalc_code_version 21.0\n[/calculation]\n[magres]\nefg C001 1.0 2.0 3.0 4.0 5.0 6.0 7.0 8.0 9.0\n[/magres]\n";
    let out = parse_magres_str(text, &ParseOptions::default()).unwrap();
    let efg = out.data.magres.unwrap().electric_field_gradient.unwrap();
    assert_eq!(efg[0].species, "C");
    assert_eq!(efg[0].index, 1);
    assert_eq!(efg[0].value.len(), 9);
}
