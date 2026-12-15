mod common;

use castep_outputs::parsers::phonon_dos::{parse_phonon_dos_bytes, parse_phonon_dos_str};
use castep_outputs::ParseOptions;
use common::*;
use serde_json::Value;

/// Python golden differences: the `""` artefact key is dropped, `bins in DOS` and
/// `Grad_qf` are snake_cased, and per-species DOS columns are nested under `species`.
fn adapt(golden: &mut Value) {
    drop_keys(golden, &[""]);
    rename_keys(golden, &[("bins in DOS", "bins_in_dos")]);
    each(&mut golden["gradients"], |g| {
        rename_keys(g, &[("Grad_qf", "grad_qf")]);
    });
    each(&mut golden["dos"], |d| {
        let mut species = serde_json::Map::new();
        if let Value::Object(map) = d {
            for key in map.keys().cloned().collect::<Vec<_>>() {
                if key != "freq" && key != "g" {
                    if let Some(v) = map.remove(&key) {
                        species.insert(key, v);
                    }
                }
            }
        }
        d["species"] = Value::Object(species);
    });
}

#[test]
fn golden_parity() {
    let out = parse_phonon_dos_bytes(&input("test.phonon_dos"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("phonon_dos");
    adapt(&mut expected);
    let mut actual = to_value(&out.data);
    // Upstream's `remove_bounds(1, 2)` also drops the last real DOS row (8.0 cm^-1)
    // before END DOS. We keep it, so compare the golden prefix and check the extra row.
    let dos = &mut actual["dos"][0];
    assert_eq!(
        dos["freq"].as_array().and_then(|a| a.last()),
        Some(&serde_json::json!(8.0))
    );
    if let Some(series) = dos["freq"].as_array_mut() {
        series.pop();
    }
    if let Some(series) = dos["g"].as_array_mut() {
        series.pop();
    }
    if let Some(series) = dos["species"]["Si"].as_array_mut() {
        series.pop();
    }
    assert_close(&actual, &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.phonon_dos", true, parse_phonon_dos_bytes);
}

#[test]
fn malformed_dos_row_is_skipped_with_warning() {
    let text = " BEGIN DOS   Freq (cm-1)  g(f)   Si\n  1.0  0.5  0.5\n  2.0  ********  0.1\n  3.0  0.2  0.2\n  END DOS\n";
    let out = parse_phonon_dos_str(text, &ParseOptions::default()).unwrap();
    let dos = &out.data.dos[0];
    assert_eq!(dos.freq, vec![1.0, 3.0]);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn missing_blocks_is_an_error() {
    assert!(parse_phonon_dos_str("junk\n", &ParseOptions::default()).is_err());
}
