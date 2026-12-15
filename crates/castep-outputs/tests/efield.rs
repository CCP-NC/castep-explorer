mod common;

use castep_outputs::parsers::efield::{parse_efield_bytes, parse_efield_str, EfieldTensor};
use castep_outputs::{ParseError, ParseOptions};
use common::*;
use serde_json::{json, Value};

const BLOCKS: [&str; 2] = ["oscillator_strengths", "permittivity"];

/// Test-only emulation of upstream's column mapping for the oscillator block.
///
/// Upstream reads the mode index as `freq` and the six numbers after it as
/// `xx, yy, zz, yz, xz, xy`, so the cm^-1 frequency lands in `xx` and every
/// component shifts one name to the right. Rebuilt here from the correct data
/// so the golden file can still be compared row by row.
fn upstream_oscillator_view(t: &EfieldTensor) -> Value {
    json!({
        "freq": t.n,
        "xx": t.freq,
        "yy": t.xx,
        "zz": t.yy,
        "yz": t.zz,
        "xz": t.yz,
        "xy": t.zx,
    })
}

/// Upstream's permittivity labels match the data; only the name `xz` is used
/// where this crate says `zx`.
fn upstream_permittivity_view(t: &EfieldTensor) -> Value {
    json!({
        "freq": t.freq,
        "xx": t.xx,
        "yy": t.yy,
        "zz": t.zz,
        "yz": t.yz,
        "xz": t.zx,
        "xy": t.xy,
    })
}

/// Keep only the first `n` rows of every array in a flat object of columns.
fn truncate_rows(view: &mut Value, n: usize) {
    if let Value::Object(map) = view {
        for col in map.values_mut() {
            if let Value::Array(a) = col {
                a.truncate(n);
            }
        }
    }
}

fn golden_rows(block: &Value) -> usize {
    block["freq"].as_array().map_or(0, Vec::len)
}

#[test]
fn golden_parity() {
    let out = parse_efield_bytes(&input("test.efield"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let raw = golden("efield");

    let mut expected = raw.clone();
    rename_keys(&mut expected, &[("Oscillator Q", "oscillator_q")]);
    drop_keys(&mut expected, &BLOCKS);
    let mut actual = to_value(&out.data);
    drop_keys(&mut actual, &BLOCKS);
    assert_close(&actual, &expected);

    // Oscillator strengths: the golden file has one row fewer than the file, because
    // upstream dropped the last data row. Every golden row must match the prefix of ours.
    let g_osc = &raw["oscillator_strengths"][0];
    let osc = &out.data.oscillator_strengths[0];
    let mut view = upstream_oscillator_view(osc);
    truncate_rows(&mut view, golden_rows(g_osc));
    assert_close(&view, g_osc);
    assert_eq!(osc.n.len(), golden_rows(g_osc) + 1);
    assert_eq!(osc.n.last(), Some(&6));
    // Row 6 of test.efield, read by hand:
    // `6  1371.811893  12.535760  17.325141  0.000000  -0.000000  0.000000  -14.737157`
    assert!(floats_close(*osc.freq.last().unwrap(), 1371.811893));
    assert!(floats_close(*osc.xx.last().unwrap(), 12.535760));
    assert!(floats_close(*osc.yy.last().unwrap(), 17.325141));
    assert!(floats_close(*osc.zz.last().unwrap(), 0.0));
    assert!(floats_close(*osc.yz.last().unwrap(), 0.0));
    assert!(floats_close(*osc.zx.last().unwrap(), 0.0));
    assert!(floats_close(*osc.xy.last().unwrap(), -14.737157));

    // Permittivity: the golden file has one row fewer than the file (last row dropped upstream).
    let g_perm = &raw["permittivity"][0];
    let perm = &out.data.permittivity[0];
    let mut view = upstream_permittivity_view(perm);
    truncate_rows(&mut view, golden_rows(g_perm));
    assert_close(&view, g_perm);
    assert_eq!(perm.freq.len(), golden_rows(g_perm) + 1);
    // Row 8 of test.efield, read by hand:
    // `8.000000  8.523264  8.523264  4.755913  0.000000  0.000000  0.000000`
    assert!(floats_close(*perm.freq.last().unwrap(), 8.0));
    assert!(floats_close(*perm.xx.last().unwrap(), 8.523264));
    assert!(floats_close(*perm.yy.last().unwrap(), 8.523264));
    assert!(floats_close(*perm.zz.last().unwrap(), 4.755913));
    assert!(floats_close(*perm.xy.last().unwrap(), 0.0));
}

#[test]
fn edge_cases() {
    check_edge_cases("test.efield", true, parse_efield_bytes);
}

#[test]
fn oscillator_row_keeps_mode_index_and_frequency() {
    let text = "BEGIN Oscillator Strengths\n\
        1 0.5 1.0 2.0 3.0 4.0 5.0 6.0\n\
        END Oscillator Strengths\n";
    let out = parse_efield_str(text, &ParseOptions::default()).unwrap();
    let osc = &out.data.oscillator_strengths[0];
    assert_eq!(osc.n, vec![1]);
    assert_eq!(osc.freq, vec![0.5]);
    assert_eq!(osc.xx, vec![1.0]);
    assert_eq!(osc.zx, vec![5.0]);
    assert_eq!(osc.xy, vec![6.0]);
}

#[test]
fn overflow_row_warns_and_is_skipped() {
    let text = "BEGIN Oscillator Strengths\n\
        1 0.5 1.0 2.0 3.0 4.0 5.0 6.0\n\
        2 ********* 2.0 3.0 4.0 5.0 6.0 7.0\n\
        3 0.5 1.0 2.0 3.0 4.0 5.0 6.0\n\
        END Oscillator Strengths\n";
    let out = parse_efield_str(text, &ParseOptions::default()).unwrap();
    let osc = &out.data.oscillator_strengths[0];
    assert_eq!(osc.n, vec![1, 3]);
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].line, Some(3));
}

#[test]
fn truncated_header_keeps_partial_data() {
    let out = parse_efield_str(
        "BEGIN header\n Number of ions 2\n Oscillator Q 50.0\n",
        &ParseOptions::default(),
    )
    .unwrap();
    assert_eq!(out.data.ions, Some(2));
    assert_eq!(out.data.oscillator_q, vec![50.0]);
    assert_eq!(out.warnings.len(), 1);
}

#[test]
fn no_blocks_is_an_error() {
    let err = parse_efield_str("nothing here\n", &ParseOptions::default()).unwrap_err();
    assert!(matches!(err, ParseError::UnexpectedEof { .. }));
}
