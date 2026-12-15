mod common;

use castep_outputs::parsers::castep::{parse_castep_bytes, parse_castep_str, CastepFilters};
use castep_outputs::{ParseOptions, Severity};
use common::*;
use serde_json::{json, Value};

/// Keys owned by the cell module (flattened into each run).
const KEYS: &[&str] = &[
    "quantisation_axis",
    "species_properties",
    "pspot_detail",
    "pspot_debug",
    "pair_params",
    "dftd",
    "initial_cell",
    "symmetries",
    "constraints",
    "reactant",
    "product",
    "initial_positions",
    "labels",
    "supercell",
    "initial_velocities",
    "initial_spins",
    "target_stress",
    "dedlne",
    "k_points",
    "applied_field",
];

/// Cell keys to compare for `si8-md`. `initial_positions` is left out: the later
/// `Fractional coordinates` blocks sit inside `Starting MD iteration` blocks, which
/// upstream hands to the MD parser; that consumption belongs to `geom_md` and is not
/// in this worktree, so the cell module would otherwise see those blocks too.
const SI8_KEYS: &[&str] = &[
    "quantisation_axis",
    "species_properties",
    "initial_cell",
    "symmetries",
    "constraints",
    "initial_velocities",
    "k_points",
    "target_stress",
];

/// Bring the upstream golden JSON to the Rust schema for the cell keys.
fn adapt(golden: &mut Value) {
    each(golden, |run| {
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
    });
}

fn check_golden(fixture: &str, golden_name: &str, keys: &[&str]) {
    let out = parse_castep_bytes(&input(fixture), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden(golden_name);
    adapt(&mut expected);
    assert_runs_subset(&to_value(&out.data), &expected, keys);
}

#[test]
fn golden_parity_test_castep() {
    check_golden("test.castep", "castep", KEYS);
}

#[test]
fn golden_parity_pp_md() {
    check_golden("pp-md.castep", "pp-md", KEYS);
}

#[test]
fn golden_parity_si8_md() {
    check_golden("si8-md.castep", "si8-md", SI8_KEYS);
}

/// Parse a snippet and compare just the cell keys with `expected` (a JSON object).
#[track_caller]
fn check_snippet(text: &str, expected: Value) {
    let out = parse_castep_str(text, &ParseOptions::default()).unwrap();
    let run = out.data.first().map(to_value).unwrap_or(json!({}));
    assert_runs_subset(&json!([run]), &json!([expected]), KEYS);
}

fn run_of(text: &str, filters: CastepFilters) -> Value {
    let opts = ParseOptions {
        filters: Some(filters),
        ..Default::default()
    };
    let out = parse_castep_str(text, &opts).unwrap();
    out.data.first().map(to_value).unwrap_or(json!({}))
}

#[test]
fn unit_cell() {
    check_snippet(
        "
                   -------------------------------
                              Unit Cell
                   -------------------------------
 Real Lattice(A)                      Reciprocal Lattice(1/A)
 6.3145000     0.0000000     0.0000000        0.995040828   0.000000000   0.000000000
 0.0000000     6.3145000     0.0000000        0.000000000   0.995040828   0.000000000
 0.0000000     0.0000000     6.3145000        0.000000000   0.000000000   0.995040828

                Lattice parameters(A)       Cell Angles
             a =      6.314500          alpha =   90.000000
             b =      6.314500          beta  =   90.000000
             c =      6.314500          gamma =   90.000000

                Current cell volume =           251.777492       A**3
                            density =             4.364016   AMU/A**3
                                    =             7.246619     g/cm^3
 ",
        json!({"initial_cell": {
            "cell_angles": [90.0, 90.0, 90.0],
            "density_amu": 4.364016,
            "density_g": 7.246619,
            "lattice_parameters": [6.3145, 6.3145, 6.3145],
            "real_lattice": [[6.3145, 0.0, 0.0], [0.0, 6.3145, 0.0], [0.0, 0.0, 6.3145]],
            "recip_lattice": [[0.995040828, 0.0, 0.0], [0.0, 0.995040828, 0.0], [0.0, 0.0, 0.995040828]],
            "volume": 251.777492
        }}),
    );
}

#[test]
fn supercell() {
    check_snippet(
        "
    Supercell generated using matrix  [1,1,-1; 1,-1,1; -1,1,1]
        ",
        json!({"supercell": [[1.0, 1.0, -1.0], [1.0, -1.0, 1.0], [-1.0, 1.0, 1.0]]}),
    );
}

#[test]
fn atom_structure() {
    check_snippet(
        "
 xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
 x  Element    Atom        Fractional coordinates of atoms  x
 x            Number           u          v          w      x
 x----------------------------------------------------------x
 x  Mn           1         0.061000   0.061000   0.061000   x
 x  Mn           2         0.811000   0.311000   0.189000   x
 x  Mn:aTag      3         0.939000   0.561000   0.439000   x
 xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
 ",
        json!({"initial_positions": [
            {"species": "Mn", "index": 1, "value": [0.061, 0.061, 0.061]},
            {"species": "Mn", "index": 2, "value": [0.811, 0.311, 0.189]},
            {"species": "Mn:aTag", "index": 3, "value": [0.939, 0.561, 0.439]}
        ]}),
    );
}

#[test]
fn atom_struct_labelled() {
    check_snippet(
        "
  xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
  x  Element    Atom        Fractional coordinates of atoms  User-defined  x
  x            Number           u          v          w          LABEL     x
  x------------------------------------------------------------------------x
  x  H            1         0.000000   0.000000   0.000000     H1          x
  x  H            2        -0.000000  -0.000000   0.166667     H2          x
  x  H            3         1.000000  -1.000000   0.000000                 x
  xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
    ",
        json!({
            "initial_positions": [
                {"species": "H [H1]", "index": 1, "value": [0.0, 0.0, 0.0]},
                {"species": "H [H2]", "index": 2, "value": [-0.0, -0.0, 0.166667]},
                {"species": "H", "index": 3, "value": [1.0, -1.0, 0.0]}
            ],
            "labels": [
                {"species": "H", "index": 1, "value": "H1"},
                {"species": "H", "index": 2, "value": "H2"},
                {"species": "H", "index": 3, "value": "NULL"}
            ]
        }),
    );
}

#[test]
fn atom_struct_mixed() {
    check_snippet(
        "
        xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
        x  Mixture   Fractional coordinates of atoms  Components  Weights  x
        x   atoms       u          v          w                            x
        x------------------------------------------------------------------x
        x    1        0.000000   0.000000   0.000000   Si        0.750000  x
        x                                              Ge        0.250000  x
        x    2        0.250000   1.250000   0.250000   Si [A1]   0.750000  x
        x                                              Ge:MyTag  0.250000  x
        xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
        ",
        json!({"initial_positions": [
            {"species": "Si", "index": 1, "value": {"pos": [0.0, 0.0, 0.0], "weight": 0.75}},
            {"species": "Ge", "index": 1, "value": {"pos": [0.0, 0.0, 0.0], "weight": 0.25}},
            {"species": "Si [A1]", "index": 2, "value": {"pos": [0.25, 1.25, 0.25], "weight": 0.75}},
            {"species": "Ge:MyTag", "index": 2, "value": {"pos": [0.25, 1.25, 0.25], "weight": 0.25}}
        ]}),
    );
}

#[test]
fn atom_velocities() {
    check_snippet(
        "
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            x  Element    Atom        User Supplied Ionic Velocities   x
            x            Number          Vx         Vy         Vz      x
            x----------------------------------------------------------x
            x  Si           1         3.601230   0.986420   2.774470   x
            x  Si           2         1.855230   3.245360   6.707270   x
            x  Si:aTag      3         5.867920   2.404810   1.768580   x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
        ",
        json!({"initial_velocities": [
            {"species": "Si", "index": 1, "value": [3.60123, 0.98642, 2.77447]},
            {"species": "Si", "index": 2, "value": [1.85523, 3.24536, 6.70727]},
            {"species": "Si:aTag", "index": 3, "value": [5.86792, 2.40481, 1.76858]}
        ]}),
    );
}

#[test]
fn atom_spin_params() {
    check_snippet(
        "
         xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
         |  Element    Atom         Initial            Initial magnetic       |
         |            Number    spin polarization        moment (uB)     Fix? |
         |--------------------------------------------------------------------|
         | Cr             1         0.500000              3.000       F       |
         | Cr             2        -0.500000             -3.000       T       |
         xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
        ",
        json!({"initial_spins": [
            {"species": "Cr", "index": 1, "value": {"fix": false, "magmom": 3.0, "spin": 0.5}},
            {"species": "Cr", "index": 2, "value": {"fix": true, "magmom": -3.0, "spin": -0.5}}
        ]}),
    );
}

#[test]
fn pspot_report() {
    let text = "
    ============================================================
    | Pseudopotential Report - Date of generation 14-07-2023   |
    ------------------------------------------------------------
    | Element: Mn Ionic charge: 15.00 Level of theory: LDA     |
    | Atomic Solver: Koelling-Harmon                           |
    |                                                          |
    |               Reference Electronic Structure             |
    |         Orbital         Occupation         Energy        |
    |          2s               2.000           -0.501         |
    |          3s1/2            2.000           -3.132         |
    |          3p1/2            2.000           -2.001         |
    |                                                          |
    |                 Pseudopotential Definition               |
    |      Beta    l   2j     e      Rc     scheme   norm      |
    |        1     0    1   -3.132   1.803     qc     0        |
    |       loc    3    0    0.000   1.803     pn     0        |
    |        3     0        -0.501   1.395     qc     0        |
    |       loc    3         0.000   1.803     pn     0        |
    |                                                          |
    | Augmentation charge Rinner = 0.600                       |
    | Partial core correction Rc = 0.600                       |
    ------------------------------------------------------------
    | \"3|1.8|1.8|0.6|12|14|16|30U:40:31:32(qc=7)\"              |
    ------------------------------------------------------------
    |      Author: Chris J. Pickard, Cambridge University      |
    ============================================================

 Pseudo atomic calculation performed for Mn 3s2 3p6 3d5 4s2

 Converged in 38 iterations to a total energy of -2901.7207 eV

    ============================================================
    | Pseudopotential Report - Date of generation 14-07-2023   |
    ------------------------------------------------------------
    | Element: Mn Ionic charge: 15.00 Level of theory: LDA     |
    | Atomic Solver: Koelling-Harmon                           |
    |                                                          |
    |               Reference Electronic Structure             |
    |         Orbital         Occupation         Energy        |
    |          2s               2.000           -0.501         |
    |                                                          |
    |                 Pseudopotential Definition               |
    |      Beta    l   2j     e      Rc     scheme   norm      |
    |        1     0    1   -3.132   1.803     qc     0        |
    |                                                          |
    | No charge augmentation                                   |
    | No partial core correction                               |
    ------------------------------------------------------------
    | \"2|1.8|3.675|5.512|7.35|30UU:31UU:32LGG{1s1}[]\"          |
    ------------------------------------------------------------
    |      Author: Chris J. Pickard, Cambridge University      |
    ============================================================


";
    check_snippet(
        text,
        json!({
            "pspot_detail": [
                {
                    "augmentation_charge_rinner": [0.6],
                    "element": "Mn",
                    "ionic_charge": 15.0,
                    "level_of_theory": "LDA",
                    "partial_core_correction": [0.6],
                    "pseudopotential_definition": [
                        {"rc": 1.803, "beta": 1, "e": -3.132, "j": 1, "l": 0, "norm": 0, "scheme": "qc"},
                        {"rc": 1.803, "beta": "loc", "e": 0.0, "j": 0, "l": 3, "norm": 0, "scheme": "pn"},
                        {"rc": 1.395, "beta": 3, "e": -0.501, "j": null, "l": 0, "norm": 0, "scheme": "qc"},
                        {"rc": 1.803, "beta": "loc", "e": 0.0, "j": null, "l": 3, "norm": 0, "scheme": "pn"}
                    ],
                    "reference_electronic_structure": [
                        {"energy": -0.501, "occupation": 2.0, "orb": "2s"},
                        {"energy": -3.132, "occupation": 2.0, "orb": "3s1/2"},
                        {"energy": -2.001, "occupation": 2.0, "orb": "3p1/2"}
                    ],
                    "solver": "Koelling-Harmon"
                },
                {
                    "element": "Mn",
                    "ionic_charge": 15.0,
                    "level_of_theory": "LDA",
                    "pseudopotential_definition": [
                        {"rc": 1.803, "beta": 1, "e": -3.132, "j": 1, "l": 0, "norm": 0, "scheme": "qc"}
                    ],
                    "reference_electronic_structure": [
                        {"energy": -0.501, "occupation": 2.0, "orb": "2s"}
                    ],
                    "solver": "Koelling-Harmon"
                }
            ],
            "species_properties": {"Mn": {"pseudo_atomic_energy": -2901.7207}}
        }),
    );
}

#[test]
fn pspot_debug() {
    check_snippet(
        "
 ---------------------------------------
 AE eigenvalue nl 10 = -18.40702924
 AE eigenvalue nl 20 = -0.54031716
 AE eigenvalue nl 21 = -0.01836880
 ---------------------------------------
 PS eigenvalue nl 20 = -0.54026290
 PS eigenvalue nl 21 = -0.01829559
 ---------------------------------------
 Maximum eigenvalue error:   3.26E-05
        ",
        json!({"pspot_debug": [
            {"eigenvalue": -18.40702924, "nl": 10, "type": "AE"},
            {"eigenvalue": -0.54031716, "nl": 20, "type": "AE"},
            {"eigenvalue": -0.0183688, "nl": 21, "type": "AE"},
            {"eigenvalue": -0.5402629, "nl": 20, "type": "PS"},
            {"eigenvalue": -0.01829559, "nl": 21, "type": "PS"}
        ]}),
    );
}

#[test]
fn species_properties() {
    check_snippet(
        "
                           -------------------------------
                                   Details of Species
                           -------------------------------

                               Mass of species in AMU
                                    Mn   54.9380500
                                    O    15.9993815

                          Electric Quadrupole Moment (Barn)
                                    Mn    0.3300000 Isotope 55
                                    O     1.0000000 No Isotope Defined
         xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
         |  Element    Atom         Initial            Initial magnetic       |
         |            Number    spin polarization        moment (uB)     Fix? |
         |--------------------------------------------------------------------|
         | Mn             1         0.166667              2.500       F       |
         | Mn             2         0.166667              2.500       F       |
         xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx

         Quantisation axis:    1.00000   2.00000   3.00000

                                  Files used for pseudopotentials:
                                    Mn 3|1.8|1.8|0.6|12|14|16|30U:40:31:32(qc=7)
                                    O  my_pot.usp
        ",
        json!({
            "initial_spins": [
                {"species": "Mn", "index": 1, "value": {"fix": false, "magmom": 2.5, "spin": 0.166667}},
                {"species": "Mn", "index": 2, "value": {"fix": false, "magmom": 2.5, "spin": 0.166667}}
            ],
            "quantisation_axis": [1.0, 2.0, 3.0],
            "species_properties": {
                "Mn": {
                    "electric_quadrupole_moment": 0.33,
                    "mass": 54.93805,
                    "pseudopot": {
                        "beta_function_string": "30U:40:31:32",
                        "beta_functions": [
                            {"orbital": 3, "projectors": [{"type": "U"}], "shell": "s", "shell_ind": 0},
                            {"orbital": 4, "projectors": [], "shell": "s", "shell_ind": 0},
                            {"orbital": 3, "projectors": [], "shell": "p", "shell_ind": 1},
                            {"orbital": 3, "projectors": [], "shell": "d", "shell_ind": 2}
                        ],
                        "beta_radius": 1.8,
                        "coarse": 12.0,
                        "core_radius": 1.8,
                        "fine": 16.0,
                        "flags": ["qc=7"],
                        "local_channel": 3.0,
                        "medium": 14.0,
                        "poly_fit": false,
                        "print": false,
                        "r_inner": 0.6,
                        "string": "3|1.8|1.8|0.6|12|14|16|30U:40:31:32(qc=7)"
                    }
                },
                "O": {
                    "electric_quadrupole_moment": 1.0,
                    "mass": 15.9993815,
                    "pseudopot": "my_pot.usp"
                }
            }
        }),
    );
}

#[test]
fn species_props_filter_keeps_pseudopot_as_string_without_pspot() {
    let run = run_of(
        "
   Files used for pseudopotentials:
     Mn 3|1.8|1.8|0.6|12|14|16|30U:40:31:32(qc=7)

",
        CastepFilters::SPECIES_PROPS,
    );
    assert_eq!(
        run["species_properties"]["Mn"]["pseudopot"],
        json!("3|1.8|1.8|0.6|12|14|16|30U:40:31:32(qc=7)")
    );
}

#[test]
fn dftd_params() {
    check_snippet(
        "
                                --------------------
                                  DFT-D parameters
                                --------------------

                          Dispersion-correction scheme : G06
                        Parameter s6 :   0.750000 (default)
                        Parameter d  :  20.000000 (default)

        xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
        x              Atomic DFT-D parameters                             x
        x  Species      C6            R0                                   x
        x               eV A^6        Ang                                  x
        x------------------------------------------------------------------x
        x  H             1.4510       1.0010   (default)                   x
        x  N            12.7481       1.3970   (default)                   x
        xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            ",
        json!({"dftd": {
            "dispersion_correction_scheme": "G06",
            "parameter_d": 20.0,
            "parameter_s6": 0.75,
            "species": {"H": {"c6": 1.451, "r0": 1.001}, "N": {"c6": 12.7481, "r0": 1.397}}
        }}),
    );
    check_snippet(
        "
                                --------------------
                                  DFT-D parameters
                                --------------------

                          Dispersion-correction scheme : XDM
                        Parameter sc :   1.000000 (default)
                        Parameter a1 :   0.345400 (default)
                        Parameter a2 :   5.229439 (default)

        ",
        json!({"dftd": {
            "dispersion_correction_scheme": "XDM",
            "parameter_a1": 0.3454,
            "parameter_a2": 5.229439,
            "parameter_sc": 1.0,
            "species": {}
        }}),
    );
}

#[test]
fn k_points() {
    check_snippet(
        "
                           -------------------------------
                              k-Points For BZ Sampling
                           -------------------------------
                       MP grid size for SCF calculation is  4  4  4
                            with an offset of   0.000  0.000  0.000
                       Number of kpoints used =            32

        ",
        json!({"k_points": {"kpoint_mp_grid": [4, 4, 4], "kpoint_mp_offset": [0.0, 0.0, 0.0], "num_kpoints": 32}}),
    );
    check_snippet(
        "
                           -------------------------------
                              k-Points For BZ Sampling
                           -------------------------------
                       Number of kpoints used =             2

        ",
        json!({"k_points": {"num_kpoints": 2}}),
    );
    // Upstream builds qpt from (qx, qy, qx); the expected value below pins that behaviour.
    check_snippet(
        "
             +++++++++++++++++++++++++++++++++++++++++++++++++++++++
             +  Number       Fractional coordinates        Weight  +
             +-----------------------------------------------------+
             +     1   0.000000   0.000000   0.000000   1.0000000  +
             +     2   4.000000   6.000000   8.000000   5.0000000  +
             +++++++++++++++++++++++++++++++++++++++++++++++++++++++
        ",
        json!({"k_points": {
            "points": [
                {"qpt": [0.0, 0.0, 0.0], "weight": 1.0},
                {"qpt": [4.0, 6.0, 4.0], "weight": 5.0}
            ],
            "num_kpoints": 2
        }}),
    );
}

#[test]
fn applied_efield() {
    check_snippet(
        "
                          Applied Electric Field (eV/A/e)
                          0.10000   0.10000   0.10000
        ",
        json!({"applied_field": [0.1, 0.1, 0.1]}),
    );
}

#[test]
fn charge_spilling() {
    check_snippet(
        "
 Pseudo atomic calculation performed for Fe 3d6 4s2

 Converged in 29 iterations to a total energy of -490.5382 eV
Charge spilling parameter for spin component 1 = 0.09%
Charge spilling parameter for spin component 2 = 0.44%

",
        json!({"species_properties": {
            "Fe": {"charge_spilling": [0.0009, 0.0044], "pseudo_atomic_energy": -490.5382}
        }}),
    );
}

#[test]
fn symmetry_no_ops() {
    check_snippet(
        "
                           -------------------------------
                               Symmetry and Constraints
                           -------------------------------

                      Cell is a supercell containing 2 primitive cells
                      Maximum deviation from symmetry =  0.00000         ANG

                      Number of symmetry operations   =           1
                      Number of ionic constraints     =           3
                      Point group of crystal =     1: C1, 1, 1
                      Space group of crystal =     1: P1, P 1

             Set iprint > 1 for details on symmetry rotations/translations

                         Centre of mass is constrained
             Set iprint > 1 for details of linear ionic constraints

                         Number of cell constraints= 0
                         Cell constraints are:  1 2 3 4 5 6

        ",
        json!({
            "constraints": {
                "cell_constraints": [1, 2, 3, 4, 5, 6],
                "com_constrained": true,
                "num_cell_constraints": 0,
                "num_ionic_constraints": 3
            },
            "symmetries": {
                "max_deviation": 0.0,
                "n_primitives": 2,
                "num_symmetry_operations": 1,
                "point_group": {"hermann_mauguin": "1", "hermann_mauguin_full": "1", "id": 1, "schoenflies": "C1"},
                "space_group": {"hall": "P 1", "id": 1, "international": "P1"}
            }
        }),
    );
}

#[test]
fn symmetry_with_ops_and_ionic_constraints() {
    check_snippet(
        "
                           -------------------------------
                               Symmetry and Constraints
                           -------------------------------

                      Maximum deviation from symmetry =  0.00000         ANG

                      Number of symmetry operations   =           1
                      Number of ionic constraints     =           3
                      Point group of crystal =     1: C1, 1, 1
                      Space group of crystal =   213: P4_132, P 4bd 2ab 3


                    1 rotation
                 (   1.00000000000   0.00000000000   0.00000000000 )
                 (   0.00000000000   1.00000000000  -0.00000000000 )
                 (  -0.00000000000  -0.00000000000   1.00000000000 )
                    1 displacement
                 (   0.00000000000   0.00000000000  -0.00000000000 )
                      symmetry related atoms:
             Br:    1
             Rb:    1

                    1 rotation
                 (   1.00000000000   0.00000000000   0.00000000000 )
                 (   0.00000000000   1.00000000000   0.00000000000 )
                 (   0.00000000000   0.00000000000   1.00000000000 )
                    1 displacement
                 (   0.00000000000   0.00000000000   0.00000000000 )
                      symmetry related atoms:
             Se:    1    2    3

                         Centre of mass is constrained

            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx....
            x  Species       atom   co-ordinate  constraints.....
            x-------------------------------------------------------------....
            x Se                1       x       143935.2749      0.0000      0.0000
            x Se                1       y            0.0000 143935.2749      0.0000
            x Se                1       z            0.0000      0.0000 143935.2749
            x Se                2       x       143935.2749      0.0000      0.0000
            x Se                2       y            0.0000 143935.2749      0.0000
            x Se                2       z            0.0000      0.0000 143935.2749
            x Se                3       x       143935.2749      0.0000      0.0000
            x Se                3       y            0.0000 143935.2749      0.0000
            x Se                3       z            0.0000      0.0000 143935.2749
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx....

                         Number of cell constraints= 6
                         Cell constraints are:  0 0 0 0 0 0

        ",
        json!({
            "constraints": {
                "num_cell_constraints": 6,
                "num_ionic_constraints": 3,
                "cell_constraints": [0, 0, 0, 0, 0, 0],
                "com_constrained": true,
                "ionic_constraints": [
                    {"species": "Se", "index": 1, "value": [[143935.2749, 0.0, 0.0], [0.0, 143935.2749, 0.0], [0.0, 0.0, 143935.2749]]},
                    {"species": "Se", "index": 2, "value": [[143935.2749, 0.0, 0.0], [0.0, 143935.2749, 0.0], [0.0, 0.0, 143935.2749]]},
                    {"species": "Se", "index": 3, "value": [[143935.2749, 0.0, 0.0], [0.0, 143935.2749, 0.0], [0.0, 0.0, 143935.2749]]}
                ]
            },
            "symmetries": {
                "max_deviation": 0.0,
                "num_symmetry_operations": 1,
                "point_group": {"hermann_mauguin": "1", "hermann_mauguin_full": "1", "id": 1, "schoenflies": "C1"},
                "space_group": {"hall": "P 4bd 2ab 3", "id": 213, "international": "P4_132"},
                "symop": [
                    {
                        "displacement": [0.0, 0.0, -0.0],
                        "rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, -0.0], [-0.0, -0.0, 1.0]],
                        "symmetry_related": [{"species": "Br", "index": 1}, {"species": "Rb", "index": 1}]
                    },
                    {
                        "displacement": [0.0, 0.0, 0.0],
                        "rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                        "symmetry_related": [{"species": "Se", "index": 1}, {"species": "Se", "index": 2}, {"species": "Se", "index": 3}]
                    }
                ]
            }
        }),
    );
}

#[test]
fn target_stress() {
    check_snippet(
        "
                         External pressure/stress (GPa)
                          1.00000   2.00000   3.00000
                                    4.00000   5.00000
                                              6.00000
        ",
        json!({"target_stress": [[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]]}),
    );
}

#[test]
fn dedlne() {
    check_snippet(
        "
 For future reference: finite basis dEtot/dlog(Ecut) =      -3.335211eV
        ",
        json!({"dedlne": -3.335211}),
    );
}

#[test]
fn pair_params() {
    check_snippet(
        "
   ************************     PairParams     ************************
   *                                                                  *
   *                               Two Body                           *
   *         H  -H       H  -He      He -H       He -He               *
   *    r      8.51250     8.51250     8.51250     8.51250   A        * <--   LJ
   *    e      0.00009     0.00017     0.00017     0.00017   eV       * <--   LJ
   *    s      1.00000     2.00000     2.00000     2.00000   A        * <--   LJ
   ********************************************************************
   *                             Three Body                           *
   *                            H   H   H                             *
   *    l                      1.0000000000                           * <--   SW
   *    c                      0.1000000000                           * <--   SW
   *    C                      0.0000000000                           * <--   SW
   ********************************************************************
   *                               SW Units                           *
   *    e                      2.1682052121                  eV       * <--   SW
   *    s                      0.1336587852                  A        * <--   SW
   ********************************************************************
   *    A                      0.4000000000                           * <--   DZ
   *    B                      0.1000000000                           * <--   DZ
   *    C                      1.5000000000                           * <--   DZ
   *    D                      0.1000000000                           * <--   DZ
   * CUT1                      1.4000000000                           * <--   DZ
   * CUT2                      3.0000000000                           * <--   DZ
   *  EPS                      0.0002721139                  eV       * <--   DZ
   *  SIG                      4.0000000000                  A        * <--   DZ
   *    m                     18.0000000000                           * <--   DZ
   ********************************************************************

SR ************************     PairParams     ************************
SR *                                                                  *
SR *                               Two Body                           *
SR *                               H                                  *
SR *    r                      3.0000000000                  A        * <--  SHO
SR *  r_d                      3.0000000000                  A        * <--  SHO
SR *    k                      1.0000000000                  eV/A^2   * <--  SHO
SR ********************************************************************

WL ************************     PairParams     ************************
WL *                                                                  *
WL *                               Two Body                           *
WL *                               H                                  *
WL *    r                      3.0000000000                  A        * <--  SHO
WL *  r_d                      3.0000000000                  A        * <--  SHO
WL *    k                      1.0000000000                  eV/A^2   * <--  SHO
WL ********************************************************************
 VERBOSE    = T
 NL         = F

",
        json!({"pair_params": [
            {
                "DZ": {
                    "A": 0.4, "B": 0.1, "C": 1.5, "CUT1": 1.4, "CUT2": 3.0,
                    "D": 0.1, "EPS": 0.0002721139, "SIG": 4.0, "m": 18.0
                },
                "LJ": {
                    "e": {"H_H": 9e-05, "H_He": 0.00017, "He_H": 0.00017, "He_He": 0.00017},
                    "r": {"H_H": 8.5125, "H_He": 8.5125, "He_H": 8.5125, "He_He": 8.5125},
                    "s": {"H_H": 1.0, "H_He": 2.0, "He_H": 2.0, "He_He": 2.0}
                },
                "SW": {
                    "C": {"H_H_H": 0.0},
                    "c": {"H_H_H": 0.1},
                    "e": 2.1682052121,
                    "l": {"H_H_H": 1.0},
                    "s": 0.1336587852
                }
            },
            {"SR_SHO": {"k": {"H": 1.0}, "r": {"H": 3.0}, "r_d": {"H": 3.0}}},
            {"WL_SHO": {"k": {"H": 1.0}, "r": {"H": 3.0}, "r_d": {"H": 3.0}}}
        ]}),
    );
}

// ---------------------------------------------------------------------------
// Filters (mirrors upstream test_filters.py for the keys owned here)
// ---------------------------------------------------------------------------

fn has_keys(run: &Value, keys: &[&str]) -> Vec<String> {
    keys.iter()
        .filter(|k| run.get(**k).is_none())
        .map(|k| (*k).to_owned())
        .collect()
}

fn present_cell_keys(run: &Value) -> Vec<String> {
    KEYS.iter()
        .filter(|k| run.get(**k).is_some())
        .map(|k| (*k).to_owned())
        .collect()
}

#[test]
fn filter_cell() {
    let out = parse_castep_bytes(
        &input("test.castep"),
        &ParseOptions {
            filters: Some(CastepFilters::CELL),
            ..Default::default()
        },
    )
    .unwrap();
    let run = to_value(&out.data[0]);
    assert!(has_keys(&run, &["initial_cell"]).is_empty());
    assert_eq!(present_cell_keys(&run), ["initial_cell"]);
}

#[test]
fn filter_position() {
    let out = parse_castep_bytes(
        &input("test.castep"),
        &ParseOptions {
            filters: Some(CastepFilters::POSITION),
            ..Default::default()
        },
    )
    .unwrap();
    let run = to_value(&out.data[0]);
    assert!(has_keys(&run, &["initial_positions"]).is_empty());
    assert!(run.get("initial_cell").is_none());
    assert!(run.get("species_properties").is_none());
}

#[test]
fn filter_pspot_and_species() {
    let out = parse_castep_bytes(
        &input("test.castep"),
        &ParseOptions {
            filters: Some(CastepFilters::PSPOT),
            ..Default::default()
        },
    )
    .unwrap();
    let run = to_value(&out.data[0]);
    assert!(has_keys(&run, &["pspot_detail"]).is_empty());
    assert!(run.get("species_properties").is_none());

    let out = parse_castep_bytes(
        &input("test.castep"),
        &ParseOptions {
            filters: Some(CastepFilters::SPECIES_PROPS),
            ..Default::default()
        },
    )
    .unwrap();
    let run = to_value(&out.data[0]);
    assert!(has_keys(&run, &["species_properties"]).is_empty());
    assert!(run.get("pspot_detail").is_none());
}

#[test]
fn filter_symmetries() {
    let out = parse_castep_bytes(
        &input("test.castep"),
        &ParseOptions {
            filters: Some(CastepFilters::SYMMETRIES),
            ..Default::default()
        },
    )
    .unwrap();
    let run = to_value(&out.data[0]);
    assert!(has_keys(&run, &["symmetries", "constraints"]).is_empty());
    assert!(run.get("k_points").is_none());
}

#[test]
fn filter_parameters() {
    let out = parse_castep_bytes(
        &input("test.castep"),
        &ParseOptions {
            filters: Some(CastepFilters::PARAMETERS),
            ..Default::default()
        },
    )
    .unwrap();
    let run = to_value(&out.data[0]);
    assert!(has_keys(&run, &["initial_spins", "k_points", "target_stress"]).is_empty());
    assert!(run.get("initial_positions").is_none());
}

#[test]
fn filter_none_keeps_nothing_from_this_module() {
    let out = parse_castep_bytes(
        &input("test.castep"),
        &ParseOptions {
            filters: Some(CastepFilters::empty()),
            ..Default::default()
        },
    )
    .unwrap();
    for run in &out.data {
        let run = to_value(run);
        // Supercell and dE/dlog(Ecut) are not gated by any filter upstream.
        let gated: Vec<&str> = KEYS
            .iter()
            .copied()
            .filter(|k| !["supercell", "dedlne"].contains(k))
            .collect();
        assert!(
            present_cell_keys(&run)
                .iter()
                .all(|k| !gated.contains(&k.as_str())),
            "{run}"
        );
    }
}

// ---------------------------------------------------------------------------
// Robustness
// ---------------------------------------------------------------------------

#[test]
fn truncated_block_warns_and_keeps_going() {
    let text = "
                   -------------------------------
                              Unit Cell
                   -------------------------------
 Real Lattice(A)                      Reciprocal Lattice(1/A)
 6.3145000     0.0000000     0.0000000        0.995040828   0.000000000   0.000000000
";
    let out = parse_castep_str(text, &ParseOptions::default()).unwrap();
    assert!(out.warnings.iter().any(|d| d.severity == Severity::Warning));
    assert!(out
        .data
        .first()
        .is_none_or(|r| r.cell.initial_cell.is_none()));
}

#[test]
fn truncated_fixture_never_panics() {
    let bytes = input("test.castep");
    let step = (bytes.len() / 200).max(1);
    for cut in (0..bytes.len()).step_by(step) {
        let _ = parse_castep_bytes(&bytes[..cut], &ParseOptions::default());
    }
}

#[test]
fn crlf_gives_identical_data() {
    for fixture in ["test.castep", "pp-md.castep", "si8-md.castep"] {
        let bytes = input(fixture);
        let lf = parse_castep_bytes(&bytes, &ParseOptions::default()).unwrap();
        let crlf_out = parse_castep_bytes(&crlf(&bytes), &ParseOptions::default()).unwrap();
        assert_eq!(lf.data, crlf_out.data, "{fixture}");
    }
}
