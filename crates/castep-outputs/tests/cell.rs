mod common;

use castep_outputs::parsers::cell_param::{parse_cell_bytes, parse_cell_str, PotentialSpec};
use castep_outputs::{ParseError, ParseOptions};
use common::*;
use serde_json::Value;

/// Upstream returns a list with one dict per file; the Rust output is that dict.
/// `positions_*` dicts keyed by "Mn_1" become lists of atom objects.
fn adapt(golden: &Value) -> Value {
    let mut v = golden
        .as_array()
        .and_then(|a| a.first())
        .cloned()
        .expect("golden list with one run");
    at_key(&mut v, "positions_frac", |p| atom_map_to_list(p, None));
    v
}

#[test]
fn golden_parity() {
    let out = parse_cell_bytes(&input("test.cell"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    assert_close(&to_value(&out.data), &adapt(&golden("cell")));
}

#[test]
fn edge_cases() {
    check_edge_cases("test.cell", true, parse_cell_bytes);
}

#[test]
fn unterminated_block_is_partial_with_warning() {
    let src = "%block positions_frac\nMn 0.1 0.2 0.3\nMn 0.4 0.5 0.6\n";
    let out = parse_cell_str(src, &ParseOptions::default()).unwrap();
    assert_eq!(out.data.positions_frac.as_ref().map(Vec::len), Some(2));
    assert_eq!(out.warnings.len(), 1);
    assert!(out.warnings[0].message.contains("no %endblock"));
}

#[test]
fn windows_line_endings_inside_blocks() {
    let src = "%BLOCK LATTICE_CART\r\nang\r\n1 0 0\r\n0 1 0\r\n0 0 1\r\n%ENDBLOCK LATTICE_CART\r\nkpoint_mp_spacing : 0.05\r\n";
    let out = parse_cell_str(src, &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let lattice = out.data.lattice_cart.expect("lattice");
    assert_eq!(lattice.units.as_deref(), Some("ang"));
    assert_eq!(lattice.data[2], [0.0, 0.0, 1.0]);
}

#[test]
fn species_pot_pspot_string_is_parsed() {
    let src = "%block species_pot\nMn Mn_00.usp\nFe 2|1.5|2.0|2.3|2.6|30U2.1U+1.1\n%endblock species_pot\n";
    let out = parse_cell_str(src, &strict()).unwrap();
    let pots = out.data.species_pot.expect("species_pot");
    assert_eq!(pots.len(), 2);
    assert_eq!(pots[0].potential, PotentialSpec::File("Mn_00.usp".into()));
    let PotentialSpec::PsPot(p) = &pots[1].potential else {
        panic!("expected PSPot, got {:?}", pots[1].potential);
    };
    assert_eq!(p.local_channel, 2);
    assert_eq!(p.coarse, 2.0);
    assert_eq!(p.beta_functions.len(), 1);
    let beta = &p.beta_functions[0];
    assert_eq!((beta.orbital, beta.shell.as_str()), (3, "s"));
    assert_eq!(beta.projectors[0].beta_rc, Some(2.1));
    assert_eq!(beta.projectors[1].beta_e, Some(1.1));
}

#[test]
fn positions_abs_carry_units_and_frac_do_not() {
    let src = "%block positions_abs\nBohr\nMn 0.1 0.2 0.3 Spin=5/2\n%endblock\n%block positions_frac\nMn 0.1 0.2 0.3 MIXTURE:(2 0.25)\n%endblock\n";
    let out = parse_cell_str(src, &strict()).unwrap();
    let abs = out.data.positions_abs.expect("abs");
    assert_eq!(abs[0].units.as_deref(), Some("Bohr"));
    assert_eq!(abs[0].spin, Some(2.5));
    let frac = out.data.positions_frac.expect("frac");
    assert_eq!(frac[0].units, None);
    assert_eq!((frac[0].mix_index, frac[0].weight), (Some(2), Some(0.25)));
}

#[test]
fn tagged_species_and_flag_keywords_parse_cleanly() {
    let src = "\
SYMMETRY_GENERATE
SNAP_TO_SYMMETRY
%block positions_frac
H:Mu 0.951414173623235 0.187043045561174 0.576787383098956
Fe:1 0.0 0.0 0.0
%endblock positions_frac
";
    let out = parse_cell_str(src, &strict()).unwrap();
    let frac = out.data.positions_frac.expect("positions_frac");
    assert_eq!(frac.len(), 2);
    assert_eq!(frac[0].species, "H:Mu");
    assert_eq!(frac[1].species, "Fe:1");
    assert_eq!(
        out.data.params.get("symmetry_generate"),
        Some(&castep_outputs::parsers::cell_param::ParamValue::Bool(true))
    );
    assert_eq!(
        out.data.params.get("snap_to_symmetry"),
        Some(&castep_outputs::parsers::cell_param::ParamValue::Bool(true))
    );
}

#[test]
fn overflow_field_is_a_warning_not_nan() {
    let src = "%block positions_frac\nMn ********* 0.2 0.3\n%endblock\n";
    let out = parse_cell_str(src, &ParseOptions::default()).unwrap();
    assert!(out.data.positions_frac.as_ref().is_some_and(Vec::is_empty));
    assert_eq!(out.warnings.len(), 1);
    assert!(parse_cell_str(src, &strict()).is_err());
}

#[test]
fn bad_input_never_panics() {
    assert!(matches!(
        parse_cell_str("%block\n", &strict()),
        Err(ParseError::StrictDiagnostic { .. })
    ));
    let out = parse_cell_str("%block\n", &ParseOptions::default()).unwrap();
    assert_eq!(out.warnings.len(), 1);
}
