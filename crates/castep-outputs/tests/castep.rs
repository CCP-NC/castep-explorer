//! Whole-file `.castep` golden parity: every key of the Rust output is compared against
//! the vendored Python golden JSON, plus edge cases and filter presets.

mod common;

use castep_outputs::parsers::castep::{parse_castep_bytes, CastepFilters, CastepRun};
use castep_outputs::{ParseOptions, Severity};
use common::*;
use serde_json::{json, Map, Value};

const FIXTURES: &[(&str, &str)] = &[
    ("test.castep", "castep"),
    ("pp-md.castep", "pp-md"),
    ("si8-md.castep", "si8-md"),
];

/// `Si_2_Si_5` (Python tuple-key stringified) -> `{atom_1, atom_2, ...}` list entries.
fn bonds_to_list(v: &mut Value) {
    let Value::Object(map) = v else { return };
    let mut out = Vec::new();
    for (k, val) in std::mem::take(map) {
        let parts: Vec<&str> = k.split('_').collect();
        let [sp1, i1, sp2, i2] = parts.as_slice() else {
            panic!("bad bond key {k}");
        };
        let mut entry = Map::new();
        entry.insert(
            "atom_1".into(),
            json!({"species": sp1, "index": i1.parse::<u64>().unwrap()}),
        );
        entry.insert(
            "atom_2".into(),
            json!({"species": sp2, "index": i2.parse::<u64>().unwrap()}),
        );
        if let Value::Object(fields) = val {
            entry.extend(fields);
        }
        out.push(Value::Object(entry));
    }
    *v = Value::Array(out);
}

/// Force blocks are keyed by force kind, each a per-atom map.
fn adapt_forces(v: &mut Value) {
    if let Value::Object(kinds) = v {
        for blocks in kinds.values_mut() {
            each(blocks, |b| atom_map_to_list(b, Some("value")));
        }
    }
}

/// Adaptations applied to one run object (top level or a nested MD step).
fn adapt_run(run: &mut Value) {
    rename_keys(run, &[("k-points", "k_points")]);
    for key in [
        "initial_positions",
        "initial_spins",
        "initial_velocities",
        "labels",
    ] {
        at_key(run, key, |v| atom_map_to_list(v, Some("value")));
    }
    at_key(run, "pspot_detail", |v| {
        rename_keys_deep(v, &[("Rc", "rc")], &[])
    });
    at_key(run, "mulliken_popn", |v| atom_map_to_list(v, Some("value")));
    at_key(run, "bonds", bonds_to_list);
    at_key(run, "forces", adapt_forces);
    at_key(run, "energies", |e| {
        if let Value::Object(m) = e {
            if let Some(v) = m.remove("est_0K") {
                m.insert("est_0k".to_owned(), v);
            }
        }
    });
    at_key(run, "positions", |v| atom_map_to_list(v, Some("value")));
    at_key(run, "md", |md| each(md, adapt_run));
}

/// Single normalisation applied to a whole golden file: the union of the per-module
/// adaptations, applied to every run and recursively to its nested MD steps.
///
/// Intentional schema differences only:
/// - `k-points` -> `k_points`; `Rc` -> `rc` in pseudopotential detail (Rust uses snake_case).
/// - Atom-keyed maps (`"Si_1"`) -> lists of `{species, index, value}` entries.
/// - Force blocks keyed by kind, each an atom map -> list.
/// - `bonds` keyed `"Si_1_Si_2"` -> list of `{atom_1, atom_2, ...}`.
/// - `energies.est_0K` -> `est_0k` (Python key casing).
/// - `positions` on MD steps is an atom map; the Rust side stores it as a list.
fn adapt_castep(golden: &mut Value) {
    each(golden, adapt_run);
}

/// Parse a fixture with default options, asserting no Warning-severity diagnostics.
fn parse_warnings_free(name: &str) -> Vec<CastepRun> {
    let out = parse_castep_bytes(&input(name), &ParseOptions::default())
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let warnings: Vec<_> = out
        .warnings
        .iter()
        .filter(|w| w.severity == Severity::Warning)
        .collect();
    assert!(warnings.is_empty(), "{name}: warnings {warnings:#?}");
    out.data
}

#[test]
fn whole_file_golden_parity() {
    for (name, golden_name) in FIXTURES {
        let runs = parse_warnings_free(name);
        let mut expected = golden(golden_name);
        adapt_castep(&mut expected);
        assert_close(&to_value(&runs), &expected);
    }
}

/// Top-level keys of the first run of `test.castep` for a filter preset, with the
/// Python `k-points` key renamed to Rust's `k_points`.
fn first_run_keys(filters: CastepFilters) -> Vec<String> {
    let opts = ParseOptions {
        filters: Some(filters),
        ..Default::default()
    };
    let out = parse_castep_bytes(&input("test.castep"), &opts).unwrap();
    assert_no_warnings(&out);
    let run = out.data.first().expect("test.castep has runs");
    let mut value = to_value(run);
    rename_keys(&mut value, &[("k-points", "k_points")]);
    let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    keys
}

/// Exact top-level key sets per preset on `test.castep`. Each set also contains the keys
/// upstream's `test_filters.py` requires for that preset (checked by the subset test).
#[test]
fn filter_presets_exact_keys() {
    let cases: &[(CastepFilters, &[&str])] = &[
        (CastepFilters::CELL, &["initial_cell"]),
        (
            CastepFilters::PARAMETERS,
            &[
                "title",
                "options",
                "initial_spins",
                "k_points",
                "target_stress",
            ],
        ),
        (CastepFilters::POSITION, &["initial_positions"]),
        (CastepFilters::PSPOT, &["pspot_detail"]),
        (CastepFilters::SPECIES_PROPS, &["species_properties"]),
        (CastepFilters::SYMMETRIES, &["symmetries", "constraints"]),
        (
            CastepFilters::SYS_INFO,
            &["build_info", "time_started", "warning", "memory_estimate"],
        ),
        (
            CastepFilters::LOW,
            &["species_properties", "initial_cell", "initial_positions"],
        ),
        (
            CastepFilters::MEDIUM,
            &[
                "title",
                "options",
                "species_properties",
                "initial_cell",
                "initial_positions",
                "initial_spins",
                "target_stress",
                "k_points",
            ],
        ),
        (
            CastepFilters::HIGH,
            &[
                "build_info",
                "time_started",
                "warning",
                "memory_estimate",
                "title",
                "options",
                "species_properties",
                "pspot_detail",
                "initial_cell",
                "symmetries",
                "constraints",
                "initial_positions",
                "initial_spins",
                "target_stress",
                "k_points",
            ],
        ),
        (
            CastepFilters::FULL,
            &[
                "build_info",
                "time_started",
                "warning",
                "memory_estimate",
                "title",
                "options",
                "species_properties",
                "pspot_detail",
                "initial_cell",
                "symmetries",
                "constraints",
                "initial_positions",
                "initial_spins",
                "target_stress",
                "k_points",
            ],
        ),
        (
            CastepFilters::TESTING,
            &[
                "species_properties",
                "pspot_detail",
                "initial_cell",
                "initial_positions",
            ],
        ),
    ];
    for (filters, expected) in cases {
        let mut expected: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        expected.sort();
        assert_eq!(first_run_keys(*filters), expected, "preset {filters:?}");
    }
}

/// Upstream `test_filters.py`: each preset must include at least these keys.
#[test]
fn filter_presets_include_upstream_keys() {
    let cases: &[(CastepFilters, &[&str])] = &[
        (CastepFilters::CELL, &["initial_cell"]),
        (
            CastepFilters::PARAMETERS,
            &[
                "title",
                "options",
                "initial_spins",
                "k_points",
                "target_stress",
            ],
        ),
        (CastepFilters::POSITION, &["initial_positions"]),
        (CastepFilters::PSPOT, &["pspot_detail"]),
        (CastepFilters::SPECIES_PROPS, &["species_properties"]),
        (CastepFilters::SYMMETRIES, &["symmetries", "constraints"]),
        (
            CastepFilters::SYS_INFO,
            &["build_info", "time_started", "warning", "memory_estimate"],
        ),
        (
            CastepFilters::LOW,
            &["species_properties", "initial_cell", "initial_positions"],
        ),
        (
            CastepFilters::TESTING,
            &[
                "pspot_detail",
                "species_properties",
                "initial_cell",
                "initial_positions",
            ],
        ),
    ];
    for (filters, keys) in cases {
        let have = first_run_keys(*filters);
        for k in *keys {
            assert!(have.iter().any(|h| h == k), "{filters:?} lacks {k}");
        }
    }
}

#[test]
fn filter_none_gives_no_runs() {
    let opts = ParseOptions {
        filters: Some(CastepFilters::empty()),
        ..Default::default()
    };
    let out = parse_castep_bytes(&input("test.castep"), &opts).unwrap();
    assert!(out.data.is_empty());
}

#[test]
fn empty_and_junk_input_do_not_panic() {
    let empty = parse_castep_bytes(b"", &ParseOptions::default()).unwrap();
    assert!(empty.data.is_empty());

    let junk = b"\xff\xfe\x00\x01 not a castep file\n*** *** ***\n";
    if let Ok(out) = parse_castep_bytes(junk, &ParseOptions::default()) {
        assert!(out.data.iter().all(|r| *r == CastepRun::default()));
    }
}

#[test]
fn concatenated_fixtures_add_up_runs() {
    let count = |bytes: &[u8]| {
        parse_castep_bytes(bytes, &ParseOptions::default())
            .unwrap()
            .data
            .len()
    };
    let names = ["test.castep", "pp-md.castep", "si8-md.castep"];
    let separate: usize = names.iter().map(|n| count(&input(n))).sum();
    assert_eq!(count(&input("test.castep")), 2);
    let mut joined = Vec::new();
    for n in names {
        joined.extend(input(n));
        joined.push(b'\n');
    }
    let total = count(&joined);
    assert!(total >= 4, "joined runs {total}");
    assert_eq!(total, separate);
}

#[test]
fn edge_cases_test_castep() {
    check_edge_cases("test.castep", true, parse_castep_bytes);
}

#[test]
fn edge_cases_pp_md() {
    check_edge_cases("pp-md.castep", true, parse_castep_bytes);
}

#[test]
fn edge_cases_si8_md() {
    check_edge_cases("si8-md.castep", true, parse_castep_bytes);
}
