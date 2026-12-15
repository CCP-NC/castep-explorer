mod common;

use castep_outputs::parsers::castep::{parse_castep_bytes, parse_castep_str};
use castep_outputs::{CastepFilters, ParseOptions, Severity};
use common::*;
use serde_json::{json, Value};

fn opts(filters: Option<CastepFilters>) -> ParseOptions {
    ParseOptions {
        filters,
        ..Default::default()
    }
}

/// Parse `text` and check that the single run contains every key of `expected`
/// with an equal value (other keys are not inspected).
#[track_caller]
fn expect_run(text: &str, filters: Option<CastepFilters>, expected: Value) {
    let out = parse_castep_str(text, &opts(filters)).unwrap();
    assert_no_warnings(&out);
    let runs = to_value(&out.data);
    let names: Vec<String> = expected.as_object().unwrap().keys().cloned().collect();
    let keys: Vec<&str> = names.iter().map(String::as_str).collect();
    assert_runs_subset(&runs, &json!([expected]), &keys);
}

const SCF_HEADER: &str = "\
------------------------------------------------------------------------ <-- SCF
SCF loop      Energy           Fermi           Energy gain       Timer   <-- SCF
                               energy          per atom          (sec)   <-- SCF
------------------------------------------------------------------------ <-- SCF
";

#[test]
fn scf_cycles_basic() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -8.43823694E+002  0.00000000E+000                         2.77  <-- SCF
      1  -8.55962165E+002  6.11993396E+000   1.51730885E+000       3.54  <-- SCF
      2  -8.55990255E+002  6.11946292E+000   3.51127330E-003       4.50  <-- SCF
------------------------------------------------------------------------ <-- SCF
        "
    );
    expect_run(
        &text,
        Some(CastepFilters::FULL),
        json!({"scf": [[
            {"energy": -843.823694, "energy_gain": null, "fermi_energy": 0.0, "time": 2.77},
            {"energy": -855.962165, "energy_gain": 1.51730885, "fermi_energy": 6.11993396, "time": 3.54},
            {"energy": -855.990255, "energy_gain": 0.0035112733, "fermi_energy": 6.11946292, "time": 4.5},
        ]]}),
    );
}

#[test]
fn scf_density_residual_and_fermi_sign() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -2.37153226E+001  0.00000000E+000                         0.17  <-- SCF
      1  -3.23437859E+001 -1.29587284E+000   4.31423163E+000       0.17  <-- SCF
 Density was not mixed in this cycle
      2  -3.23439432E+001 -1.29587691E+000   7.86354909E-005       0.18  <-- SCF
 Norm of density residual is    9.1451037234902971E-002
      3  -3.20352173E+001 -1.10248324E+000  -1.54362953E-001       0.18  <-- SCF
------------------------------------------------------------------------ <-- SCF
Total energy has converged after 11 SCF iterations.
        "
    );
    expect_run(
        &text,
        Some(CastepFilters::FULL),
        json!({"scf": [[
            {"energy": -23.7153226, "energy_gain": null, "fermi_energy": 0.0, "time": 0.17},
            {"density_residual": null, "energy": -32.3437859, "energy_gain": 4.31423163, "fermi_energy": -1.29587284, "time": 0.17},
            {"density_residual": 0.09145103723490297, "energy": -32.3439432, "energy_gain": 7.86354909e-05, "fermi_energy": -1.29587691, "time": 0.18},
            {"energy": -32.0352173, "energy_gain": -0.154362953, "fermi_energy": -1.10248324, "time": 0.18},
        ]]}),
    );
}

#[test]
fn scf_debug_info_and_contributions() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -8.45018104E+002  0.00000000E+000                         3.81  <-- SCF
Starting SCF cycle     1 of up to    30
 no. bands in each block=           7
Kinetic eigenvalue #   1 =     0.19929544E+02
Kinetic eigenvalue #   2 =     0.12921903E+02
 Calculating the R matrix for the precon Sinv operator
 Diagonalising expanded subspace
 Copying updated data back
eigenvalue    1 init= -27.89     fin= -28.57     change= 0.6761
eigenvalue    2 init= -19.95     fin= -20.19     change= 0.2477
 Checking convergence criteria
 Diagonalising expanded subspace
 Copying updated data back
eigenvalue    1 init= -27.89     fin= -28.61     change= 0.7169
eigenvalue    2 init= -19.95     fin= -20.22     change= 0.2696
 Checking convergence criteria
(Entering electronic_find_fermi_free)
Fermi energy = -1.0921E+000 eV [lower bound; range =  1.43E-014 eV]
(Leaving electronic_find_fermi_free)
Calculating KE and non-local eigenvalues to find total energy

End of SCF cycle energies
Exchange-correlation energy      =      -232.32975595141911640 eV
+Hartree energy                  =       555.19121174858389622 eV
+Local pseudopotential energy    =     -1615.37738857285035010 eV
----------------------------------
Potential energy (total)         =     -1446.35569943465020515 eV

+Kinetic energy                  =       539.68227753812016090 eV
+Non-local energy                =       126.65142841537570462 eV
+Electronic entropy term (-TS)   =        -0.00000000000000212 eV
+Ewald energy (const)            =       -74.10820452501279476 eV
+non-Coulombic energy (const)    =         6.36149657571428406 eV
----------------------------------
Total free energy (E-TS)         =      -847.76870143045277928 eV

NB est. 0K energy (E-0.5TS)      =      -847.76870143045277928 eV

(XC correction to eigenvalue sum =        65.01253419559009217 eV)
(Apolar corr to eigenvalue sum   =         0.00000000000000000 eV)
(Hubbard U correction to eigenvalu         0.00000000000000000 eV)

      1  -8.47768701E+002 -1.09214177E+000   3.05621978E-001       3.84  <-- SCF
------------------------------------------------------------------------ <-- SCF
        "
    );
    expect_run(
        &text,
        Some(CastepFilters::FULL),
        json!({"scf": [[
            {"energy": -845.018104, "energy_gain": null, "fermi_energy": 0.0, "time": 3.81},
            {
                "debug_info": {
                    "contributions": {
                        "apolar_correction": 0.0,
                        "electronic_entropy_term_ts": -2.12e-15,
                        "ewald_energy_const": -74.1082045250128,
                        "exchange_correlation_energy": -232.32975595141912,
                        "fermi_energy": -1.0921,
                        "hartree_energy": 555.1912117485839,
                        "hubbard_u_correction": 0.0,
                        "kinetic_energy": 539.6822775381202,
                        "local_pseudopotential_energy": -1615.3773885728504,
                        "non_coulombic_energy_const": 6.361496575714284,
                        "non_local_energy": 126.6514284153757,
                        "potential_energy_total": -1446.3556994346502,
                        "total_free_energy_e_ts": -847.7687014304528,
                        "xc_correction": 65.01253419559009
                    },
                    "eigenvalue": [
                        [
                            {"change": 0.6761, "final": -28.57, "initial": -27.89},
                            {"change": 0.2477, "final": -20.19, "initial": -19.95}
                        ],
                        [
                            {"change": 0.7169, "final": -28.61, "initial": -27.89},
                            {"change": 0.2696, "final": -20.22, "initial": -19.95}
                        ]
                    ],
                    "kinetic_eigenvalue": [19.929544, 12.921903],
                    "no_bands": 7
                },
                "energy": -847.768701, "energy_gain": 0.305621978, "fermi_energy": -1.09214177, "time": 3.84
            }
        ]]}),
    );
}

#[test]
fn scf_constraint_energy() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -8.74382993E+002 -9.34072274E+000                         3.41  <-- SCF
      1  -8.74894712E+002 -9.12958602E+000   5.11719101E-001      12.16  <-- SCF
 Total constraint energy:   1.0839687043738317E-005 eV
      2  -8.74898726E+002 -9.14432144E+000   4.01413122E-003      23.10  <-- SCF
 Total constraint energy:   2.4886530082978212E-008 eV
------------------------------------------------------------------------ <-- SCF
        "
    );
    expect_run(
        &text,
        Some(CastepFilters::FULL),
        json!({"scf": [[
            {"energy": -874.382993, "energy_gain": null, "fermi_energy": -9.34072274, "time": 3.41},
            {"constraint_energy": 1.0839687043738317e-05, "energy": -874.894712, "energy_gain": 0.511719101, "fermi_energy": -9.12958602, "time": 12.16},
            {"constraint_energy": 2.4886530082978212e-08, "energy": -874.898726, "energy_gain": 0.00401413122, "fermi_energy": -9.14432144, "time": 23.1},
        ]]}),
    );
}

#[test]
fn scf_dipole_correction() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -3.02130061E+002  0.00000000E+000                         3.32  <-- SCF
      1  -3.43042177E+002 -7.89452039E+000   2.04560579E+001       3.39  <-- SCF
      2  -3.43046622E+002 -7.89536400E+000   2.22269514E-003       3.44  <-- SCF
 Correcting PBC dipole-dipole with self-consistent method: dE =       0.11814 eV
------------------------------------------------------------------------ <-- SCF
        "
    );
    expect_run(
        &text,
        Some(CastepFilters::FULL),
        json!({"scf": [[
            {"energy": -302.130061, "energy_gain": null, "fermi_energy": 0.0, "time": 3.32},
            {"energy": -343.042177, "energy_gain": 20.4560579, "fermi_energy": -7.89452039, "time": 3.39},
            {"dipole_corr_energy": 0.11814, "energy": -343.046622, "energy_gain": 0.00222269514, "fermi_energy": -7.895364, "time": 3.44},
        ]]}),
    );
}

#[test]
fn bsc_scf_and_energies() {
    let text = r#"
Calculating finite basis set correction with  3 cut-off energies.
Calculating total energy with cut-off of  150.000 eV.
Calculating approximate eigenstates for fixed initial Hamiltonian
Cut-off for approx. calculation is   80.000 eV
Resetting cut-off to  149.802 eV
------------------------------------------------------------------------ <-- SCF
SCF loop      Energy           Fermi           Energy gain       Timer   <-- SCF
                               energy          per atom          (sec)   <-- SCF
------------------------------------------------------------------------ <-- SCF
Initial  -2.16330992E+002  0.00000000E+000                         1.21  <-- SCF
      1  -2.16495167E+002  4.14887478E+000   8.20874626E-002       1.33  <-- SCF
------------------------------------------------------------------------ <-- SCF

Final energy, E             =  -216.4191364770     eV
Final free energy (E-TS)    =  -216.4201784468     eV
(energies not corrected for finite basis set)

NB est. 0K energy (E-0.5TS)      =  -216.4196574619     eV

Calculating total energy with cut-off of  155.000 eV.
------------------------------------------------------------------------ <-- SCF
SCF loop      Energy           Fermi           Energy gain       Timer   <-- SCF
                               energy          per atom          (sec)   <-- SCF
------------------------------------------------------------------------ <-- SCF
Initial  -2.16419103E+002  0.00000000E+000                         2.75  <-- SCF
      1  -2.16446853E+002  4.35498760E+000   1.38746578E-002       2.86  <-- SCF
------------------------------------------------------------------------ <-- SCF

Final energy, E             =  -216.4458405943     eV
Final free energy (E-TS)    =  -216.4469466955     eV
(energies not corrected for finite basis set)

NB est. 0K energy (E-0.5TS)      =  -216.4463936449     eV

Calculating total energy with cut-off of  160.000 eV.
------------------------------------------------------------------------ <-- SCF
SCF loop      Energy           Fermi           Energy gain       Timer   <-- SCF
                               energy          per atom          (sec)   <-- SCF
------------------------------------------------------------------------ <-- SCF
Initial  -2.16445805E+002  0.00000000E+000                         3.63  <-- SCF
      1  -2.16468756E+002  4.35489704E+000   1.14756678E-002       3.77  <-- SCF
------------------------------------------------------------------------ <-- SCF

Final energy, E             =  -216.4677199357     eV
Final free energy (E-TS)    =  -216.4688283736     eV
(energies not corrected for finite basis set)

NB est. 0K energy (E-0.5TS)      =  -216.4682741546     eV

 For future reference: finite basis dEtot/dlog(Ecut) =      -0.749584eV
 Total energy corrected for finite basis set =    -216.469505 eV

"#;
    // The final table and energies are the top-level values; the earlier tables and
    // their energies are kept under `bsc_*`. Unlike upstream (which emits a flat list
    // for the final table) `scf` stays a list of tables.
    expect_run(
        text,
        Some(CastepFilters::FULL),
        json!({
            "bsc_scf": [
                [
                    {"energy": -216.330992, "energy_gain": null, "fermi_energy": 0.0, "time": 1.21},
                    {"energy": -216.495167, "energy_gain": 0.0820874626, "fermi_energy": 4.14887478, "time": 1.33},
                ],
                [
                    {"energy": -216.419103, "energy_gain": null, "fermi_energy": 0.0, "time": 2.75},
                    {"energy": -216.446853, "energy_gain": 0.0138746578, "fermi_energy": 4.3549876, "time": 2.86},
                ],
            ],
            "bsc_energies": {
                "est_0k": [-216.4196574619, -216.4463936449],
                "final_energy": [-216.419136477, -216.4458405943],
                "free_energy": [-216.4201784468, -216.4469466955],
            },
            "dedlne": -0.749584,
            "energies": {
                "est_0k": [-216.4682741546],
                "final_basis_set_corrected": [-216.469505],
                "final_energy": [-216.4677199357],
                "free_energy": [-216.4688283736],
            },
            "scf": [[
                {"energy": -216.445805, "energy_gain": null, "fermi_energy": 0.0, "time": 3.63},
                {"energy": -216.468756, "energy_gain": 0.0114756678, "fermi_energy": 4.35489704, "time": 3.77},
            ]],
        }),
    );
}

#[test]
fn energies_and_dedlne() {
    let text = r#"
Final energy =  -1267.604578357     eV
Final energy, E             =  -855.4591023999     eV
Final free energy (E-TS)    =  -855.4625664830     eV
(energies not corrected for finite basis set)

(SEDC) Total Energy Correction : -0.702746E+00 eV

Dispersion corrected final energy* =  -1268.307324500     eV
NB est. 0K energy (E-0.5TS)      =  -855.4608344414     eV

 For future reference: finite basis dEtot/dlog(Ecut) =      -3.335211eV
 Total energy corrected for finite basis set =    -855.471052 eV
        "#;
    expect_run(
        text,
        None,
        json!({
            "dedlne": -3.335211,
            "energies": {
                "disperson_corrected": [-1268.3073245],
                "est_0k": [-855.4608344414],
                "final_basis_set_corrected": [-855.471052],
                "final_energy": [-1267.604578357, -855.4591023999],
                "free_energy": [-855.462566483],
                "sedc_correction": [-0.702746],
            },
        }),
    );
}

#[test]
fn spin_density() {
    let text = "
Integrated Spin Density     =    0.177099E-07 hbar/2
Integrated |Spin Density|   =     3.07611     hbar/2
            ";
    expect_run(
        text,
        None,
        json!({"spin": [1.77099e-08], "modspin": [3.07611]}),
    );

    let text = "
2*Integrated Spin Density (Sx,Sy,Sz) =            -2.30995        2.30855        2.30970     hbar/2
2*Integrated |Spin Density| (|Sx|,|Sy|,|Sz|) =     2.31007        2.30867        2.30982     hbar/2
            ";
    expect_run(
        text,
        None,
        json!({
            "spin": [[-2.30995, 2.30855, 2.30970]],
            "modspin": [[2.31007, 2.30867, 2.30982]],
        }),
    );
}

#[test]
fn spin_density_filtered_without_scf_or_spin() {
    let text = "Integrated Spin Density     =    0.177099E-07 hbar/2\n";
    let out = parse_castep_str(text, &opts(Some(CastepFilters::empty()))).unwrap();
    assert!(to_value(&out.data)
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r.get("spin").is_none()));
}

#[test]
fn molecular_dipole() {
    let text = "
  =====================================================================
  +                                                                   +
  +   D I P O L E   O F   M O L E C U L E   I N   S U P E R C E L L   +
  +      Cite: S. J. Clark, et al. Europhys Lett 44, 578 (1998)       +
  +                                                                   +
  +      WARNING: This is only correct for isolated molecules         +
  +                                                                   +
  +    Total  ionic  charge in supercell:       8.0000 electrons      +
  +    Total valence charge in supercell:       8.0000 electrons      +
  +                                                                   +
  +   Centre of electronic charge for system:                         +
  +        3.0848      3.0848      3.0848       ANG                   +
  +   Centre of positive ionic charges:                               +
  +        3.0448      3.0448      3.0448       ANG                   +
  +                                                                   +
  +  Magnitude of Dipole =   2.66023  DEBYE                           +
  +  Direction of Dipole =     0.577350    0.577350    0.577350       +
  +                                                                   +
  =====================================================================
        ";
    expect_run(
        text,
        None,
        json!({
            "molecular_dipole": {
                "centre_electronic": [3.0848, 3.0848, 3.0848],
                "centre_positive": [3.0448, 3.0448, 3.0448],
                "dipole_direction": [0.57735, 0.57735, 0.57735],
                "dipole_magnitude": 2.66023,
                "total_ionic": 8.0,
                "total_valence": 8.0,
            }
        }),
    );
}

#[test]
fn delta_scf() {
    let text = "
               Calculating MODOS weights
 +-------------------INPUT PARAMETERS-------------------+
Taking band from model   N2-base.check
  MODOS state               1
  MODOS band  nr.           5
  MODOS band has spin       1
  MODOS state               2
  MODOS band  nr.           6
  MODOS band has spin       1
|DeltaSCF| Population of state:     5     1   1.000000
|DeltaSCF| Population of state:     6     1   0.000000
 Writing file   N2-modos.modos_state_5_1
 Writing file   N2-modos.modos_state_6_1

    ";
    expect_run(
        text,
        None,
        json!({
            "delta_scf": {
                "file": "N2-base.check",
                "states": [
                    {"band": 5, "file": "N2-modos.modos_state_5_1", "pop": 1.0, "spin": 1},
                    {"band": 6, "file": "N2-modos.modos_state_6_1", "pop": 0.0, "spin": 1},
                ],
            }
        }),
    );
}

#[test]
fn autosolvation() {
    let text = "
 ********************** AUTOSOLVATION CALCULATION RESULTS **********************
 Calculation succeeded:
  - Vacuum calculation converged to a ground state
  - Solvent calculation converged to a ground state

 Total energy in solvent          =       -30.70199010998910794 eV
 -Total energy in vacuum          =       -30.72034046140072405 eV
 ----------------------------------
 Free energy of solvation         =         0.01835035141161526 eV

  (Apolar cavitation energy       =         0.23174076832973722 eV)
  (Apolar dis-rep energy          =        -0.16660423187145634 eV)
  (Total apolar solvation energy  =         0.06513653645828089 eV)
  (Total polar solvation energy   =        -0.04678618504666563 eV)
 *******************************************************************************
        ";
    expect_run(
        text,
        None,
        json!({
            "autosolvation": {
                "apolar_cavitation_energy": 0.23174076832973722,
                "apolar_dis_rep_energy": -0.16660423187145634,
                "free_energy_of_solvation": 0.01835035141161526,
                "total_apolar_solvation_energy": 0.0651365364582809,
                "total_energy_in_solvent": -30.701990109989108,
                "total_energy_in_vacuum": -30.720340461400724,
                "total_polar_solvation_energy": -0.04678618504666563,
            }
        }),
    );
}

#[test]
fn solvation_energy_filtered_out() {
    let text = " Free energy of solvation         =         0.01835035141161526 eV\n";
    let out = parse_castep_str(
        text,
        &opts(Some(CastepFilters::HIGH & !CastepFilters::SOLVATION)),
    )
    .unwrap();
    assert!(to_value(&out.data)
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r.get("energies").is_none()));
}

#[test]
fn occupancies() {
    let text = "
Bands above band 2 are completely empty                           <- occ
Band energies and occupancies for bands close to Fermi energy     <- occ
Smearing width is  0.200 eV                                       <- occ
Spin 1, kpoint ( 0.000000  0.000000  0.000000 ) weight = 1.000000
+--------+-------------------+----------------+
|  Band  |   Eigenvalue      |    Occupancy   |                   <- occ
+--------+-------------------+----------------+                   <- occ
|     1  |   -.103844E+02    |   1.00000      |                   <- occ
|     2  |   0.326330E+00    |  0.111022E-15  |                   <- occ
+--------+-------------------+----------------+                   <- occ
Have a nice day.
        ";
    expect_run(
        text,
        Some(CastepFilters::FULL),
        json!({"occupancies": [[
            {"band": 1, "eigenvalue": -10.3844, "occupancy": 1.0},
            {"band": 2, "eigenvalue": 0.32633, "occupancy": 1.11022e-16},
        ]]}),
    );
}

#[test]
fn wvfn_line_minimisation() {
    let text = "
+------------------- WAVEFUNCTION LINE MINIMISATION --------------------+<- line
| Initial energy = -1.031551E+003 eV; initial dE/dstep = -2.376E-001 eV |<- line
|                                                                       |<- line
|            1st step    2nd step    3rd step    4th step    5th step   |<- line
+--------+--------------------------------------------------------------+<- line
| step   |  1.500E+00   1.276E+00* unnecessary unnecessary unnecessary  |<- line
| gain   |  1.469E-01   1.518E-01* unnecessary unnecessary unnecessary  |<- line
+--------+--------------------------------------------------------------+<- line
 * indicates the final, accepted state (should have the lowest energy)
            ";
    expect_run(
        text,
        Some(CastepFilters::FULL),
        json!({"wvfn_line_min": [{
            "gain": [0.1469, 0.1518],
            "init_de_dstep": -0.2376,
            "init_energy": -1031.551,
            "steps": [1.5, 1.276],
        }]}),
    );
}

#[test]
fn scf_sections_respect_filters() {
    let text = "Integrated Spin Density     =    0.177099E-07 hbar/2\n";
    let out = parse_castep_str(text, &opts(Some(CastepFilters::SCF))).unwrap();
    assert_eq!(to_value(&out.data), json!([{"spin": [1.77099e-08]}]));
}

#[test]
fn scf_block_excluded_by_default_and_kept_with_full() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -8.43823694E+002  0.00000000E+000                         2.77  <-- SCF
------------------------------------------------------------------------ <-- SCF
"
    );
    let default = parse_castep_str(&text, &ParseOptions::default()).unwrap();
    assert!(to_value(&default.data)
        .get(0)
        .is_none_or(|r| r.get("scf").is_none()));

    let full = parse_castep_str(&text, &opts(Some(CastepFilters::FULL))).unwrap();
    assert_eq!(
        to_value(&full.data)[0]["scf"][0][0]["energy"],
        json!(-843.823694)
    );
}

#[test]
fn truncated_scf_block_warns_and_never_panics() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -8.43823694E+002  0.00000000E+000                         2.77  <-- SCF
      1  -8.55962165E+002  6.11993396E+000   1.51730885E+000       3.54  <-- SCF
"
    );
    let out = parse_castep_str(&text, &opts(Some(CastepFilters::FULL))).unwrap();
    assert!(out
        .warnings
        .iter()
        .any(|d| d.severity == Severity::Warning && d.message.contains("truncated")));
    assert!(to_value(&out.data)
        .get(0)
        .is_none_or(|r| r.get("scf").is_none()));
    assert!(parse_castep_str(&text, &strict()).is_err());
}

#[test]
fn bsc_block_truncated_warns() {
    let text = "
Calculating finite basis set correction with  3 cut-off energies.
Calculating total energy with cut-off of  150.000 eV.
------------------------------------------------------------------------ <-- SCF
Initial  -2.16330992E+002  0.00000000E+000                         1.21  <-- SCF
";
    let out = parse_castep_str(text, &opts(Some(CastepFilters::FULL))).unwrap();
    assert!(!out.warnings.is_empty());
}

#[test]
fn crlf_gives_identical_data() {
    let text = format!(
        "{SCF_HEADER}\
Initial  -2.37153226E+001  0.00000000E+000                         0.17  <-- SCF
      1  -3.23437859E+001 -1.29587284E+000   4.31423163E+000       0.17  <-- SCF
 Density was not mixed in this cycle
------------------------------------------------------------------------ <-- SCF
Final energy =  -1267.604578357     eV
"
    );
    let lf = parse_castep_bytes(text.as_bytes(), &opts(Some(CastepFilters::FULL))).unwrap();
    let crlf =
        parse_castep_bytes(&crlf(text.as_bytes()), &opts(Some(CastepFilters::FULL))).unwrap();
    assert_eq!(lf.data.len(), crlf.data.len());
    assert_eq!(to_value(&lf.data), to_value(&crlf.data));
}

#[test]
fn golden_energies_and_spin() {
    for (name, file) in [
        ("castep", "test.castep"),
        ("pp-md", "pp-md.castep"),
        ("si8-md", "si8-md.castep"),
    ] {
        let bytes = input(file);
        let out = parse_castep_bytes(&bytes, &ParseOptions::default()).unwrap();
        let mut expected = golden(name);
        adapt_energies(&mut expected);
        let mut actual = to_value(&out.data);
        if name == "si8-md" {
            // The later `Final energy` lines sit inside MD-step blocks that geom_md
            // consumes upstream, so only the first entry is comparable in this module.
            first_energy_only(&mut actual);
        }
        assert_runs_subset(&actual, &expected, &["energies", "spin", "modspin"]);
    }
}

fn first_energy_only(v: &mut Value) {
    if let Value::Array(runs) = v {
        for run in runs {
            if let Some(energies) = run.get_mut("energies").and_then(Value::as_object_mut) {
                for list in energies.values_mut() {
                    if let Value::Array(items) = list {
                        items.truncate(1);
                    }
                }
            }
        }
    }
}

/// Golden keys are upstream spellings; the Rust schema uses `est_0k`.
fn adapt_energies(golden: &mut Value) {
    if let Value::Array(runs) = golden {
        for run in runs {
            if let Some(energies) = run.get_mut("energies").and_then(Value::as_object_mut) {
                if let Some(v) = energies.remove("est_0K") {
                    energies.insert("est_0k".to_owned(), v);
                }
            }
        }
    }
}

#[test]
fn fixture_scf_structure_full() {
    let text = String::from_utf8(input("si8-md.castep")).unwrap();
    let out = parse_castep_str(&text, &opts(Some(CastepFilters::FULL))).unwrap();
    let run = &out.data[0];
    let tables = text.lines().filter(|l| l.contains("SCF loop")).count();
    // MD steps are re-parsed as nested runs (HIGH filters, like upstream), so only the
    // SCF loops outside MD steps appear at the top level.
    assert!(!run.scf.scf.is_empty() && run.scf.scf.len() <= tables);
    for table in &run.scf.scf {
        assert!(table.first().is_some_and(|c| c.energy_gain.is_none()));
    }
    let first_table_last = run.scf.scf.first().and_then(|t| t.last()).unwrap();
    let first_final = text
        .lines()
        .find(|l| l.starts_with("Final free energy (E-TS)"))
        .and_then(|l| l.split_whitespace().rev().nth(1))
        .and_then(|t| t.parse::<f64>().ok())
        .unwrap();
    assert!((first_table_last.energy - first_final).abs() < 1e-5);
}

#[test]
fn fixture_scf_excluded_by_default() {
    let text = String::from_utf8(input("si8-md.castep")).unwrap();
    let out = parse_castep_str(&text, &ParseOptions::default()).unwrap();
    assert!(out.data.iter().all(|r| r.scf.scf.is_empty()));
}

#[test]
fn fixture_edge_cases() {
    check_edge_cases("si8-md.castep", true, |b, o| {
        parse_castep_bytes(
            b,
            &ParseOptions {
                filters: Some(CastepFilters::FULL),
                ..o.clone()
            },
        )
    });
}
