mod common;

use castep_outputs::parsers::tddft::{parse_tddft_bytes, parse_tddft_str};
use castep_outputs::ParseOptions;
use common::*;
use serde_json::{json, Value};

/// Python golden differences: atom-keyed `coords` become a list, overlap dicts become
/// `{pairs, total}` (pairs sorted by band index), and complex dipoles use `re`/`im`.
fn adapt(golden: &mut Value) {
    at_key(golden, "coords", |c| atom_map_to_list(c, Some("value")));
    at_key(golden, "overlap", |o| each(o, adapt_overlap));
    at_key(golden, "spectroscopic_data", |s| {
        each(s, |entry| {
            at_key(entry, "dipoles", |d| {
                each(d, |c| rename_keys(c, &[("real", "re"), ("imag", "im")]));
            });
        });
    });
}

fn adapt_overlap(o: &mut Value) {
    let Some(map) = o.as_object_mut() else { return };
    let total = map.remove("total").unwrap_or(Value::Null);
    let mut pairs: Vec<(u64, u64, Value)> = map
        .iter()
        .filter_map(|(k, v)| {
            let (occ, unocc) = k.split_once('_')?;
            Some((occ.parse().ok()?, unocc.parse().ok()?, v.clone()))
        })
        .collect();
    pairs.sort_by_key(|p| (p.0, p.1));
    let pairs: Vec<Value> = pairs
        .into_iter()
        .map(|(occ, unocc, overlap)| json!({ "occ": occ, "unocc": unocc, "overlap": overlap }))
        .collect();
    *o = json!({ "pairs": pairs, "total": total });
}

#[test]
fn golden_parity() {
    let out = parse_tddft_bytes(&input("test.tddft"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("tddft");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.tddft", true, parse_tddft_bytes);
}

#[test]
fn misspelt_highest_band_line_is_captured() {
    let out = parse_tddft_str(
        "BEGIN header\nHigest occupied band 4\nEND header\n",
        &ParseOptions::default(),
    )
    .unwrap();
    assert_eq!(out.data.highest_occupied_band, Some(vec![4.0]));
}

#[test]
fn bad_energy_warns_and_is_skipped() {
    let text = "BEGIN TDDFT Spectroscopic Data\n\
        1 ********* Singlet Yes ( 1.0 2.0) ( 1.0 2.0) ( 1.0 2.0)\n\
        END TDDFT Spectroscopic Data\n";
    let out = parse_tddft_str(text, &ParseOptions::default()).unwrap();
    assert!(out.data.spectroscopic_data.is_empty());
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn overlap_without_total_is_dropped() {
    let text = "BEGIN Characterisation of states as Kohn-Sham bands\n\
        1 3 --> 6 0.5\n\
        END Characterisation of states as Kohn-Sham bands\n";
    let out = parse_tddft_str(text, &ParseOptions::default()).unwrap();
    assert!(out.data.overlap.is_empty());
    assert_no_warnings(&out);
    let ok = parse_tddft_str(
        "BEGIN Characterisation of states as Kohn-Sham bands\n\
         1 3 --> 6 0.5\n\
         Total overlap for state 1 = 0.9\n",
        &ParseOptions::default(),
    )
    .unwrap();
    assert_eq!(ok.data.overlap[0].pairs.len(), 1);
    assert_eq!(ok.data.overlap[0].total, 0.9);
    assert_eq!(ok.warnings.len(), 1);
}
