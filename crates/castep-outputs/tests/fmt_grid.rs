mod common;

use castep_outputs::parsers::fmt_grid::{
    parse_chdiff_fmt_bytes, parse_den_fmt_bytes, parse_den_fmt_str, parse_elf_fmt_bytes,
    parse_pot_fmt_bytes, parse_pot_fmt_str, GridData, GridKind,
};
use castep_outputs::{ParseOptions, ParseOutput, Severity};
use common::*;
use serde_json::{json, Value};

/// Golden columns (`{name: [...]}`) become `[{name, values}]`, matching `GridData::columns`.
/// The `q` triples are checked separately against `flat_index`.
fn expected_columns(golden: &Value, names: &[&str]) -> Value {
    Value::Array(
        names
            .iter()
            .map(|n| json!({ "name": n, "values": golden[*n] }))
            .collect(),
    )
}

/// Golden `q` triples (1-based) must sit at their file position under `flat_index`.
fn check_positions(data: &GridData, golden: &Value) {
    let q = golden["q"].as_array().expect("golden q");
    let n_values = data.columns.first().map_or(0, |c| c.values.len());
    assert_eq!(q.len(), n_values, "golden q count vs flat values");
    for (n, triple) in q.iter().enumerate() {
        let t: Vec<usize> = triple
            .as_array()
            .expect("triple")
            .iter()
            .map(|v| v.as_u64().expect("index") as usize - 1)
            .collect();
        assert_eq!(
            data.flat_index([t[0], t[1], t[2]]),
            Some(n),
            "golden point {triple} not at flat position {n}"
        );
    }
}

fn check_golden(
    out: &ParseOutput<GridData>,
    name: &str,
    kind: GridKind,
    names: &[&str],
    grid: [usize; 3],
) {
    assert!(out.warnings.iter().all(|d| d.severity == Severity::Info));
    assert_eq!(out.data.kind, kind);
    assert_eq!(out.data.grid, grid);
    assert_eq!(out.data.header.nspins, 1);
    let golden = golden(name);
    assert_close(
        &to_value(&out.data.columns),
        &expected_columns(&golden, names),
    );
    check_positions(&out.data, &golden);
}

#[test]
fn den_fmt_golden_parity() {
    let out = parse_den_fmt_bytes(&input("test.den_fmt"), &ParseOptions::default()).unwrap();
    check_golden(&out, "den_fmt", GridKind::DenFmt, &["charge"], [24, 24, 24]);
    assert_eq!(out.data.header.data_description, "<a b c> charge");
    let cell = out.data.header.unit_cell.unwrap();
    assert_eq!(cell[0], [2.6954645, 2.6954645, 0.0]);
    assert_eq!(
        out.data.header.lattice_parameters,
        Some([3.811962, 3.811962, 3.811962, 60.0, 60.0, 60.0])
    );
}

#[test]
fn pot_fmt_golden_parity() {
    let out = parse_pot_fmt_bytes(&input("test.pot_fmt"), &ParseOptions::default()).unwrap();
    check_golden(&out, "pot_fmt", GridKind::PotFmt, &["pot"], [24, 24, 24]);
}

#[test]
fn elf_fmt_golden_parity() {
    let out = parse_elf_fmt_bytes(&input("test.elf_fmt"), &ParseOptions::default()).unwrap();
    check_golden(
        &out,
        "elf_fmt",
        GridKind::ElfFmt,
        &["chi_alpha", "chi_beta"],
        [15, 15, 15],
    );
    assert_eq!(out.data.column("chi_beta").map(|c| c.values.len()), Some(8));
}

#[test]
fn chdiff_fmt_golden_parity() {
    let out = parse_chdiff_fmt_bytes(&input("test.chdiff_fmt"), &ParseOptions::default()).unwrap();
    check_golden(
        &out,
        "chdiff_fmt",
        GridKind::ChdiffFmt,
        &["charge"],
        [24, 24, 24],
    );
}

#[test]
fn fixtures_are_sampled_so_only_info() {
    let out = parse_den_fmt_bytes(&input("test.den_fmt"), &ParseOptions::default()).unwrap();
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].severity, Severity::Info);
    assert!(parse_den_fmt_bytes(&input("test.den_fmt"), &strict()).is_ok());
}

#[test]
fn edge_cases_den() {
    check_edge_cases("test.den_fmt", true, parse_den_fmt_bytes);
}

#[test]
fn edge_cases_pot() {
    check_edge_cases("test.pot_fmt", true, parse_pot_fmt_bytes);
}

#[test]
fn edge_cases_elf() {
    check_edge_cases("test.elf_fmt", true, parse_elf_fmt_bytes);
}

#[test]
fn edge_cases_chdiff() {
    check_edge_cases("test.chdiff_fmt", true, parse_chdiff_fmt_bytes);
}

/// A minimal valid header with a 2x1x1 grid.
fn snippet(nspins: u32, desc: &str, body: &str) -> String {
    format!(
        " BEGIN header\n\n           Real Lattice(A)               Lattice parameters(A)    Cell Angles\n\
         1.0 0.0 0.0     a =    1.000000  alpha =   90.000000\n\
         0.0 1.0 0.0     b =    1.000000  beta  =   90.000000\n\
         0.0 0.0 1.0     c =    1.000000  gamma =   90.000000\n\n\
         {nspins}                            ! nspins\n\
         2    1    1                ! fine FFT grid along <a,b,c>\n\
         END header: data is \"{desc}\" in units\n{body}"
    )
}

#[test]
fn spin_polarised_has_one_column_per_channel() {
    let text = snippet(
        2,
        "<a b c> chi_alpha chi_beta",
        "1 1 1 0.5 0.25\n2 1 1 0.75 0.125\n",
    );
    let out = parse_elf_fmt_bytes(text.as_bytes(), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    assert_eq!(out.data.header.nspins, 2);
    assert_eq!(out.data.columns.len(), 2);
    assert_eq!(
        out.data.column("chi_alpha").unwrap().values,
        vec![0.5, 0.75]
    );
    assert_eq!(
        out.data.column("chi_beta").unwrap().values,
        vec![0.25, 0.125]
    );
    assert_eq!(out.data.flat_index([1, 0, 0]), Some(1));
}

#[test]
fn overflow_value_truncates_with_warning_and_no_nan() {
    let text = snippet(1, "<a b c> charge", "1 1 1 0.5\n2 1 1   ********\n");
    let out = parse_den_fmt_str(&text, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.columns[0].values, vec![0.5]);
    assert_eq!(out.warnings.len(), 2);
    assert_eq!(out.warnings[0].severity, Severity::Warning);
    assert!(out.data.columns[0].values.iter().all(|v| v.is_finite()));
    assert!(parse_den_fmt_str(&text, &strict()).is_err());
}

#[test]
fn out_of_order_index_warns_and_keeps_file_order() {
    let text = snippet(1, "<a b c> charge", "1 1 1 1.0\n1 1 2 2.0\n");
    let out = parse_den_fmt_str(&text, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.columns[0].values, vec![1.0, 2.0]);
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].severity, Severity::Warning);
}

#[test]
fn missing_header_is_an_error() {
    assert!(parse_den_fmt_str("1 1 1 2.0\n", &ParseOptions::default()).is_err());
    assert!(parse_pot_fmt_str("", &ParseOptions::default()).is_err());
    let no_grid = " BEGIN header\n1 ! nspins\nEND header: data is \"<a b c> charge\"\n1 1 1 2.0\n";
    assert!(parse_den_fmt_str(no_grid, &ParseOptions::default()).is_err());
}

#[test]
fn flat_index_is_x_fastest() {
    let data = GridData {
        kind: GridKind::DenFmt,
        header: castep_outputs::parsers::fmt_grid::GridHeader {
            nspins: 1,
            unit_cell: None,
            lattice_parameters: None,
            data_description: String::new(),
        },
        grid: [2, 3, 4],
        columns: Vec::new(),
    };
    assert_eq!(data.flat_index([0, 0, 0]), Some(0));
    assert_eq!(data.flat_index([1, 0, 0]), Some(1));
    assert_eq!(data.flat_index([0, 1, 0]), Some(2));
    assert_eq!(data.flat_index([1, 2, 3]), Some(23));
    assert_eq!(data.flat_index([2, 0, 0]), None);
    assert_eq!(data.num_points(), 24);
}
