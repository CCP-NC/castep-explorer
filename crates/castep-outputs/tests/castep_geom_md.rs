//! Geometry, MD, forces and stresses sections of `.castep` files.
//!
//! Golden parity covers the MD fixtures. Snippets are verbatim copies of the upstream
//! `test_castep_parser.py` inputs; the geometry-optimisation snippet and the truncation
//! cases are hand-written from the upstream regexes.

mod common;

use castep_outputs::parsers::castep::geom_md::{ConstraintType, GeomTableEntry};
use castep_outputs::parsers::castep::{parse_castep_bytes, parse_castep_str, CastepRun};
use castep_outputs::{CastepFilters, ParseOptions, Severity};
use common::*;
use serde_json::{json, Value};

const MD_KEYS: &[&str] = &[
    "time",
    "hamilt_energy",
    "kinetic_energy",
    "potential_energy",
    "total_energy",
    "temperature",
    "forces",
    "stresses",
];

const RUN_KEYS: &[&str] = &[
    "md",
    "forces",
    "stresses",
    "enthalpy",
    "minimisation",
    "geom_opt",
    "internal_constraints",
    "delocalised_internal",
];

const FORCES: &str = r##"
 ************************************** Forces **************************************
 *                                                                                  *
 *                           Cartesian components (eV/A)                            *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * Si              1     -2.27362             -0.18351             -0.11133         *
 * Si              2     -2.00300             -0.71954             -0.89066         *
 * Si              3     -1.83082             -0.17303             -0.91369         *
 *                                                                                  *
 ************************************************************************************

 ********************************* Fun Forces ***************************************
 *                                                                                  *
 *                           Cartesian components (eV/A)                            *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * Si              1      1.00000              1.00000              1.00000         *
 * Si              2      1.00000              1.00000              1.00000         *
 * Si              3      1.00000              1.00000              1.00000         *
 *                                                                                  *
 ************************************************************************************


 ************** External Efield and/or dipole ***************
 *                                                          *
 *               Cartesian components (eV/A)                *
 * -------------------------------------------------------- *
 *                         x            y            z      *
 *                                                          *
 * H               1      0.00000      0.00000      0.00000 *
 * H               2      0.00000      0.00000      0.00000 *
 *                                                          *
 ************************************************************
        "##;
const FORCES_CONSTRAINED: &str = r##"
 ******************************** Constrained Forces ********************************
 *                                                                                  *
 *                           Cartesian components (eV/A)                            *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * Si              1      1.00000(cons'd)      2.00000(cons'd)      3.00000(cons'd) *
 * Si              2      0.00818              0.26933              0.30025         *
 *                                                                                  *
 ************************************************************************************

        "##;
const FORCES_LABELLED: &str = r##"
 ************************************** Forces **************************************
 *                                                                                  *
 *                           Cartesian components (eV/A)                            *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * H [H1]          1      0.00000              0.00000             -0.06470         *
 * H [H2]          2     -0.00000             -0.00000              0.06470         *
 *                                                                                  *
 ************************************************************************************
        "##;
const FORCES_MIXED: &str = r##"
 ******************************** Symmetrised Forces ********************************
 *                                                                                  *
 *                           Cartesian components (eV/A)                            *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * Si              1      0.00000 (mixed)      0.00000 (mixed)      0.00000 (mixed) *
 * Si              2      0.00000 (mixed)      0.00000 (mixed)      0.00000 (mixed) *
 * Ge              1      0.00000 (mixed)      0.00000 (mixed)      0.00000 (mixed) *
 * Ge              2      0.00000 (mixed)      0.00000 (mixed)      0.00000 (mixed) *
 *                                                                                  *
 ************************************************************************************
        "##;
const STRESS: &str = r##"
 ***************** Stress Tensor *****************
 *                                               *
 *          Cartesian components (GPa)           *
 * --------------------------------------------- *
 *             x             y             z     *
 *                                               *
 *  x     10.491143     -1.300645     -2.326648  *
 *  y     -1.300645      3.068913     -5.026993  *
 *  z     -2.326648     -5.026993      6.215774  *
 *                                               *
 *  Pressure:   -6.5919                          *
 *                                               *
 *************************************************

 *************** Fun Stress Tensor ***************
 *                                               *
 *          Cartesian components (GPa)           *
 * --------------------------------------------- *
 *             x             y             z     *
 *                                               *
 *  x     10.882675      0.000000      0.000000  *
 *  y      0.000000     10.882675     -0.000000  *
 *  z      0.000000     -0.000000     10.882675  *
 *                                               *
 *  Pressure:  -10.8827                          *
 *                                               *
 *************************************************

        "##;
const COM_REMOVE: &str = r##"
firstd_calculate: removing force on centre of mass
 dFx:  -1.0633987424376136E-008 eV/A
 dFy:   4.9260774814424966E-008 eV/A
 dFz:  -9.5379737861699631E-004 eV/A

    "##;
const MD_DATA: &str = r##"
================================================================================
 Starting MD iteration          1 ...
================================================================================

+---------------- MEMORY AND SCRATCH DISK ESTIMATES PER PROCESS --------------+
|                                                     Memory          Disk    |
| Model and support data                               27.2 MB         0.0 MB |
| Molecular Dynamics requirements                      13.4 MB         0.0 MB |
|                                               ----------------------------- |
| Approx. total storage required per process           40.6 MB         0.0 MB |
|                                                                             |
| Requirements will fluctuate during execution and may exceed these estimates |
+-----------------------------------------------------------------------------+


                           -------------------------------
                                      Unit Cell
                           -------------------------------
        Real Lattice(A)              Reciprocal Lattice(1/A)
     5.4300000     0.0000000     0.0000000        1.157124366   0.000000000   0.000000000
     0.0000000     5.4300000     0.0000000        0.000000000   1.157124366   0.000000000
     0.0000000     0.0000000     5.4300000        0.000000000   0.000000000   1.157124366

                       Lattice parameters(A)       Cell Angles
                    a =      5.430000          alpha =   90.000000
                    b =      5.430000          beta  =   90.000000
                    c =      5.430000          gamma =   90.000000

                Current cell volume =           160.103007 A**3
                            density =             1.403372 amu/A**3
                                    =             2.330353 g/cm^3

                           -------------------------------
                                     Cell Contents
                           -------------------------------

            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            x  Element    Atom        Fractional coordinates of atoms    x
            x            Number           u          v          w        x
            x------------------------------------------------------------x
            x   Si         1          0.001291   0.000320   0.001059     x
            x   Si         2          0.000729   0.504323   0.520521     x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx

------------------------------------------------------------------------ <-- SCF
SCF loop      Energy           Fermi           Energy gain       Timer   <-- SCF
                               energy          per atom          (sec)   <-- SCF
------------------------------------------------------------------------ <-- SCF
Initial  -8.54989696E+002  0.00000000E+000                        17.06  <-- SCF
      1  -8.55716038E+002  6.32845976E+000   9.07927915E-002      17.93  <-- SCF
      2  -8.55717590E+002  6.32839049E+000   1.94010456E-004      18.95  <-- SCF
------------------------------------------------------------------------ <-- SCF

Final energy, E             =  -855.4197401755     eV
Final free energy (E-TS)    =  -855.4236056162     eV
(energies not corrected for finite basis set)

NB est. 0K energy (E-0.5TS)      =  -855.4216728959     eV


 ************************************** Forces **************************************
 *                                                                                  *
 *                           Cartesian components (eV/A)                            *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * Si              1     -0.05358             -0.04038              0.69168         *
 * Si              2      0.72539              0.35380             -1.12992         *
 *                                                                                  *
 ************************************************************************************

 ***************** Stress Tensor *****************
 *                                               *
 *          Cartesian components (GPa)           *
 * --------------------------------------------- *
 *             x             y             z     *
 *                                               *
 *  x      2.029699      1.862602      3.129082  *
 *  y      1.862602     -6.100259      5.232356  *
 *  z      3.129082      5.232356     -7.576534  *
 *                                               *
 *  Pressure:    3.8824                          *
 *                                               *
 *************************************************

            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            x                                               MD Data:     x
            x                                                            x
            x              time :      0.002000                   ps     x
            x                                                            x
            x   Potential Energy:   -855.432091                   eV     x
            x   Kinetic   Energy:      0.673458                   eV     x
            x   Total     Energy:   -854.758633                   eV     x
            x           Enthalpy:   -854.758633                   eV     x
            x   Hamilt    Energy:   -854.677308                   eV     x
            x                                                            x
            x        Temperature:    651.262915                    K     x
            x      T/=0 Pressure:      4.323390                  GPa     x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx


--------------------------------------------------------------------------------
 ... finished MD iteration          1

        "##;
const GEOM_OUTPUT: &str = r##"
 LBFGS: finished iteration     0 with enthalpy= -2.29374356E+003 eV

 +-----------+-----------------+-----------------+------------+-----+ <-- LBFGS
 | Parameter |      value      |    tolerance    |    units   | OK? | <-- LBFGS
 +-----------+-----------------+-----------------+------------+-----+ <-- LBFGS
 |  dE/ion   |   0.000000E+000 |   2.500000E-005 |         eV | No  | <-- LBFGS
 |  |F|max   |   4.266993E-001 |   5.000000E-002 |       eV/A | No  | <-- LBFGS
 |  |dR|max  |   0.000000E+000 |   1.000000E-003 |          A | No  | <-- LBFGS
 |   Smax    |   1.278436E+001 |   2.500000E-001 |        GPa | No  | <-- LBFGS
 +-----------+-----------------+-----------------+------------+-----+ <-- LBFGS


================================================================================
 Starting LBFGS iteration          1 ...
================================================================================

 +------------+-------------+-------------+-----------------+ <-- min LBFGS
 |    Step    |   lambda    |   F.delta'  |    enthalpy     | <-- min LBFGS
 +------------+-------------+-------------+-----------------+ <-- min LBFGS
 |  previous  |    0.000000 |    0.306114 |    -2293.743561 | <-- min LBFGS
 +------------+-------------+-------------+-----------------+ <-- min LBFGS


--------------------------------------------------------------------------------
 LBFGS: starting iteration         1 with trial guess (lambda=  1.000000)
--------------------------------------------------------------------------------

+---------------- MEMORY AND SCRATCH DISK ESTIMATES PER PROCESS --------------+
|                                                     Memory          Disk    |
| Model and support data                               64.3 MB         0.0 MB |
| Electronic energy minimisation requirements           4.0 MB         0.0 MB |
| Geometry minimisation requirements                    4.6 MB         0.0 MB |
|                                               ----------------------------- |
| Approx. total storage required per process           72.9 MB         0.0 MB |
|                                                                             |
| Requirements will fluctuate during execution and may exceed these estimates |
+-----------------------------------------------------------------------------+


                           -------------------------------
                                      Unit Cell
                           -------------------------------
        Real Lattice(A)              Reciprocal Lattice(1/A)
     4.6386363     0.0000000     0.0000000        1.354532869   0.000000000   0.000000000
     0.0000000     4.6386363     0.0000000        0.000000000   1.354532869   0.000000000
     0.0000000     0.0000000     2.9814282        0.000000000   0.000000000   2.107441421

                       Lattice parameters(A)       Cell Angles
                    a =      4.638636          alpha =   90.000000
                    b =      4.638636          beta  =   90.000000
                    c =      2.981428          gamma =   90.000000

                Current cell volume =            64.151231 A**3
                            density =             2.489923 amu/A**3
                                    =             4.134614 g/cm^3

                           -------------------------------
                                     Cell Contents
                           -------------------------------

            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            x  Element         Atom        Fractional coordinates of atoms  x
            x                 Number           u          v          w      x
            x---------------------------------------------------------------x
            x  O                 1         0.299872   0.299872  -0.000000   x
            x  Ti                1         0.000000   0.000000   0.000000   x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx


------------------------------------------------------------------------ <-- SCF
SCF loop      Energy                           Energy gain       Timer   <-- SCF
                                               per atom          (sec)   <-- SCF
------------------------------------------------------------------------ <-- SCF
Initial  -2.29119717E+003                                         26.80  <-- SCF
      1  -2.29452355E+003                    5.54395796E-001      27.00  <-- SCF
      2  -2.29463448E+003                    1.84884599E-002      27.57  <-- SCF
------------------------------------------------------------------------ <-- SCF

Final energy =  -2293.681052478     eV
(energy not corrected for finite basis set)


 ******************************** Symmetrised Forces ********************************
 *                                                                                  *
 *                           Cartesian components (eV/A)                            *
 * -------------------------------------------------------------------------------- *
 *                         x                    y                    z              *
 *                                                                                  *
 * O               1      0.29759              0.29759             -0.00000         *
 * Ti              1      0.00000              0.00000              0.00000         *
 *                                                                                  *
 ************************************************************************************

 *********** Symmetrised Stress Tensor ***********
 *                                               *
 *          Cartesian components (GPa)           *
 * --------------------------------------------- *
 *             x             y             z     *
 *                                               *
 *  x     -1.624594      0.000000      0.000000  *
 *  y      0.000000     -1.624594      0.000000  *
 *  z      0.000000      0.000000     -0.176493  *
 *                                               *
 *  Pressure:    1.1419                          *
 *                                               *
 *************************************************

 +------------+-------------+-------------+-----------------+ <-- min LBFGS
 |    Step    |   lambda    |   F.delta'  |    enthalpy     | <-- min LBFGS
 +------------+-------------+-------------+-----------------+ <-- min LBFGS
 |  previous  |    0.000000 |    0.306114 |    -2293.743561 | <-- min LBFGS
 | trial step |    1.000000 |   -0.064103 |    -2293.757852 | <-- min LBFGS
 +------------+-------------+-------------+-----------------+ <-- min LBFGS

 LBFGS: finished iteration     1 with enthalpy= -2.29375785E+003 eV

 +-----------+-----------------+-----------------+------------+-----+ <-- TPSD
 | Parameter |      value      |    tolerance    |    units   | OK? | <-- TPSD
 +-----------+-----------------+-----------------+------------+-----+ <-- TPSD
 |  dE/ion   |   0.000000E+000 |   2.000000E-005 |         eV | Yes | <-- TPSD
 |  |F|max   |   0.000000E+000 |   5.000000E-002 |       eV/A | Yes | <-- TPSD
 |  |dR|max  |   0.000000E+000 |   1.000000E-003 |          A | Yes | <-- TPSD
 |   Smax    |   0.000000E+000 |   1.000000E-001 |        GPa | Yes | <-- TPSD
 +-----------+-----------------+-----------------+------------+-----+ <-- TPSD

 BFGS: Geometry optimization completed successfully.

================================================================================
 BFGS: Final Configuration:
================================================================================

                           -------------------------------
                                      Unit Cell
                           -------------------------------
        Real Lattice(A)              Reciprocal Lattice(1/A)
     2.3372228     0.0000000     0.0000000        2.688312529   0.000000000   0.000000000
     0.0000000     2.3372228     0.0000000        0.000000000   2.688312529   0.000000000
     0.0000000     0.0000000     2.3372228        0.000000000   0.000000000   2.688312529

                       Lattice parameters(A)       Cell Angles
                    a =      2.337223          alpha =   90.000000
                    b =      2.337223          beta  =   90.000000
                    c =      2.337223          gamma =   90.000000

                Current cell volume =            12.767337 A**3
                            density =             8.748104 amu/A**3
                                    =            14.526569 g/cm^3

                           -------------------------------
                                     Cell Contents
                           -------------------------------

            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            x  Element         Atom        Fractional coordinates of atoms  x
            x                 Number           u          v          w      x
            x---------------------------------------------------------------x
            x  Si                1        -0.006190  -0.000628  -0.000628   x
            x  Si                2         0.246190   0.250628   0.250628   x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx


 BFGS: Final Enthalpy     = -2.17004345E+002 eV
 BFGS: Final <frequency>  unchanged from initial value
 BFGS: Final bulk modulus =     392.40598 GPa
        "##;
const DELOC_INFO: &str = r##"
  INTERNAL CONSTRAINTS
 #  Type     Target    Actual           Definition

  1 Bond       2.360 Satisfied   4 ( 0 0 0)  5 ( 0 0-1)
  2 Angle     109.47 Satisfied   2 ( 1 0 0)  5 ( 0 0 0)  3 ( 0 0 0)
  3 Torsion    3.141 99999.999   2 ( 1 0 0)  5 ( 0 0 0)  3 ( 0 0 0)  4 ( 0 0 0)


Message: Generating delocalized internals
 constraint #     1 is a primitive #    15
 constraint #     2 is a primitive #    43

Total number of primitive bonds:             16
Total number of primitive angles:            48
Total number of primitive dihedrals:        144

Total number of primitive internals:        208

Message: Generation of delocalized internals is successful
        "##;
const DELOC_STEP: &str = r##"

 Startup Hessian in Internal Coordinates

 The size of active space is :    19
 There are :     24  degrees of freedom
 There are :     67  primitive internals

        "##;

const BFGS_ITERATIONS: &str = r##"
 BFGS: finished iteration     0 with enthalpy= -1.00000000E+002 eV
 Starting BFGS iteration          1 ...
================================================================================
 BFGS: starting iteration         1 with trial guess (lambda=  0.500000)
 BFGS: finished iteration     1 with enthalpy= -1.10000000E+002 eV
================================================================================

 Starting BFGS iteration          2 ...
================================================================================
 BFGS: finished iteration     2 with enthalpy= -1.20000000E+002 eV
================================================================================

 Finished BFGS
"##;

const BFGS_SNAPSHOT: &str = r##"
------------------------------------------------------------------------ <-- SCF
SCF loop      Energy           Fermi           Energy gain       Timer   <-- SCF
                               energy          per atom          (sec)   <-- SCF
------------------------------------------------------------------------ <-- SCF
Initial  -8.43823694E+002  0.00000000E+000                         2.77  <-- SCF
      1  -8.55962165E+002  6.11993396E+000   1.51730885E+000       3.54  <-- SCF
      2  -8.55990255E+002  6.11946292E+000   3.51127330E-003       4.50  <-- SCF
------------------------------------------------------------------------ <-- SCF

                           -------------------------------
                                      Unit Cell
                           -------------------------------
        Real Lattice(A)              Reciprocal Lattice(1/A)
     4.6386363     0.0000000     0.0000000        1.354532869   0.000000000   0.000000000
     0.0000000     4.6386363     0.0000000        0.000000000   1.354532869   0.000000000
     0.0000000     0.0000000     4.6386363        0.000000000   0.000000000   1.354532869

                Current cell volume =            99.764 A**3
                            density =             8.748104 amu/A**3
                                    =            14.526569 g/cm^3




                           -------------------------------
                                     Cell Contents
                           -------------------------------

            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
            x  Element         Atom        Fractional coordinates of atoms  x
            x                 Number           u          v          w      x
            x---------------------------------------------------------------x
            x  Si                1        -0.000000  -0.000000  -0.000000   x
            x  Si                2         0.250000   0.250000   0.250000   x
            xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx

 BFGS: finished iteration     0 with enthalpy= -2.29374356E+003 eV

================================================================================
 Starting BFGS iteration          1 ...
================================================================================

 +------------+-------------+-------------+-----------------+ <-- min BFGS
 |    Step    |   lambda    |   F.delta'  |    enthalpy     | <-- min BFGS
 +------------+-------------+-------------+-----------------+ <-- min BFGS
 |  previous  |    0.000000 |    0.306114 |    -2293.743561 | <-- min BFGS
 +------------+-------------+-------------+-----------------+ <-- min BFGS

--------------------------------------------------------------------------------
 BFGS: starting iteration         1 with trial guess (lambda=  1.000000)
--------------------------------------------------------------------------------

                           -------------------------------
                                      Unit Cell
                           -------------------------------
        Real Lattice(A)              Reciprocal Lattice(1/A)
     4.6000000     0.0000000     0.0000000        1.365217391   0.000000000   0.000000000
     0.0000000     4.6000000     0.0000000        0.000000000   1.365217391   0.000000000
     0.0000000     0.0000000     4.6000000        0.000000000   0.000000000   1.365217391

                Current cell volume =            97.336 A**3
                            density =             8.748104 amu/A**3
                                    =            14.526569 g/cm^3




 BFGS: finished iteration     1 with enthalpy= -2.29375785E+003 eV
================================================================================

 Starting BFGS iteration          2 ...
================================================================================
 BFGS: finished iteration     2 with enthalpy= -2.29380000E+003 eV
================================================================================

 Finished BFGS
"##;

fn parse_one(text: &str) -> CastepRun {
    let out = parse_castep_str(text, &ParseOptions::default()).expect("parse");
    assert_no_warnings_for_geom(&out.warnings);
    out.data.into_iter().next().expect("one run")
}

fn assert_no_warnings_for_geom(warnings: &[castep_outputs::Diagnostic]) {
    assert!(
        warnings.iter().all(|d| d.severity == Severity::Info),
        "unexpected warnings: {warnings:#?}"
    );
}

fn adapt_forces(v: &mut Value) {
    if let Value::Object(kinds) = v {
        for blocks in kinds.values_mut() {
            each(blocks, |b| atom_map_to_list(b, Some("value")));
        }
    }
}

fn keep_only(v: &mut Value, keys: &[&str]) {
    if let Value::Object(map) = v {
        map.retain(|k, _| keys.contains(&k.as_str()));
    }
}

/// Golden md steps keep only the keys this module owns, with force atoms as lists.
fn adapt_golden(run: &mut Value) {
    at_key(run, "forces", adapt_forces);
    at_key(run, "md", |md| {
        each(md, |item| {
            keep_only(item, MD_KEYS);
            at_key(item, "forces", adapt_forces);
        });
    });
}

fn actual_subset(run: &mut Value) {
    at_key(run, "md", |md| {
        each(md, |item| keep_only(item, MD_KEYS));
    });
}

fn check_fixture(name: &str) {
    let out = parse_castep_bytes(&input(&format!("{name}.castep")), &ParseOptions::default())
        .expect("parse");
    let mut actual = to_value(&out.data);
    each(&mut actual, actual_subset);
    let mut expected = golden(name);
    each(&mut expected, adapt_golden);
    assert_runs_subset(&actual, &expected, RUN_KEYS);
}

#[test]
fn golden_parity_pp_md() {
    check_fixture("pp-md");
}

#[test]
fn golden_parity_si8_md() {
    check_fixture("si8-md");
}

#[test]
fn test_castep_has_no_geom_sections() {
    let out = parse_castep_bytes(&input("test.castep"), &ParseOptions::default()).expect("parse");
    let actual = to_value(&out.data);
    for run in actual.as_array().expect("runs") {
        for key in RUN_KEYS {
            assert!(run.get(*key).is_none(), "unexpected {key}");
        }
    }
}

#[test]
fn forces_plain_and_others() {
    let run = parse_one(FORCES);
    assert_eq!(
        to_value(&run.geom_md.forces),
        json!({
            "non_descript": [[
                {"species": "Si", "index": 1, "value": [-2.27362, -0.18351, -0.11133]},
                {"species": "Si", "index": 2, "value": [-2.003, -0.71954, -0.89066]},
                {"species": "Si", "index": 3, "value": [-1.83082, -0.17303, -0.91369]}
            ]],
            "fun": [[
                {"species": "Si", "index": 1, "value": [1.0, 1.0, 1.0]},
                {"species": "Si", "index": 2, "value": [1.0, 1.0, 1.0]},
                {"species": "Si", "index": 3, "value": [1.0, 1.0, 1.0]}
            ]]
        })
    );
}

#[test]
fn forces_constrained_strip_annotations() {
    let run = parse_one(FORCES_CONSTRAINED);
    assert_eq!(
        to_value(&run.geom_md.forces),
        json!({"constrained": [[
            {"species": "Si", "index": 1, "value": [1.0, 2.0, 3.0]},
            {"species": "Si", "index": 2, "value": [0.00818, 0.26933, 0.30025]}
        ]]})
    );
}

#[test]
fn forces_labelled_species() {
    let run = parse_one(FORCES_LABELLED);
    assert_eq!(
        to_value(&run.geom_md.forces),
        json!({"non_descript": [[
            {"species": "H [H1]", "index": 1, "value": [0.0, 0.0, -0.0647]},
            {"species": "H [H2]", "index": 2, "value": [-0.0, -0.0, 0.0647]}
        ]]})
    );
}

#[test]
fn forces_mixed_symmetrised() {
    let run = parse_one(FORCES_MIXED);
    assert_eq!(
        to_value(&run.geom_md.forces),
        json!({"symmetrised": [[
            {"species": "Si", "index": 1, "value": [0.0, 0.0, 0.0]},
            {"species": "Si", "index": 2, "value": [0.0, 0.0, 0.0]},
            {"species": "Ge", "index": 1, "value": [0.0, 0.0, 0.0]},
            {"species": "Ge", "index": 2, "value": [0.0, 0.0, 0.0]}
        ]]})
    );
}

#[test]
fn stresses_voigt_and_kinds() {
    let run = parse_one(STRESS);
    assert_eq!(
        to_value(&run.geom_md.stresses),
        json!({
            "non_descript": [[10.491143, -1.300645, -2.326648, 3.068913, -5.026993, 6.215774]],
            "fun": [[10.882675, 0.0, 0.0, 10.882675, -0.0, 10.882675]]
        })
    );
}

#[test]
fn centre_of_mass_force_removal() {
    let run = parse_one(COM_REMOVE);
    assert_eq!(
        to_value(&run.geom_md.forces),
        json!({"com_force_removal": [[
            -1.0633987424376136e-08, 4.9260774814424966e-08, -0.0009537973786169963
        ]]})
    );
}

#[test]
fn md_data_step() {
    let run = parse_one(MD_DATA);
    let md = &run.geom_md.md;
    assert_eq!(md.len(), 1);
    let step = &md[0];
    assert_eq!(step.geom_md.time, Some(0.002));
    assert_eq!(step.geom_md.md_enthalpy, Some(-854.758633));
    assert_eq!(step.geom_md.hamilt_energy, Some(-854.677308));
    assert_eq!(step.geom_md.kinetic_energy, Some(0.673458));
    assert_eq!(step.geom_md.potential_energy, Some(-855.432091));
    assert_eq!(step.geom_md.total_energy, Some(-854.758633));
    assert_eq!(step.geom_md.temperature, Some(651.262915));
    assert_eq!(
        to_value(&step.geom_md.forces),
        json!({"non_descript": [[
            {"species": "Si", "index": 1, "value": [-0.05358, -0.04038, 0.69168]},
            {"species": "Si", "index": 2, "value": [0.72539, 0.3538, -1.12992]}
        ]]})
    );
    assert_eq!(
        to_value(&step.geom_md.stresses),
        json!({"non_descript": [[2.029699, 1.862602, 3.129082, -6.100259, 5.232356, -7.576534]]})
    );
    assert!(run.geom_md.enthalpy.is_empty());
    assert!(run.geom_md.forces.is_none());
}

#[test]
fn geom_opt_final_configuration_and_iterations() {
    let run = parse_one(GEOM_OUTPUT);
    let opt = run.geom_md.geom_opt.as_ref().expect("geom_opt");
    let cfg = opt
        .final_configuration
        .as_ref()
        .expect("final configuration");
    assert_eq!(cfg.final_enthalpy, Some(-217.004345));
    assert_eq!(cfg.final_bulk_modulus, Some(392.40598));
    assert_eq!(
        to_value(cfg.atoms.as_ref().expect("atoms")),
        json!([
            {"species": "Si", "index": 1, "value": [-0.00619, -0.000628, -0.000628]},
            {"species": "Si", "index": 2, "value": [0.24619, 0.250628, 0.250628]}
        ])
    );
    let cell = cfg.cell.as_ref().expect("cell");
    assert_eq!(cell.volume, Some(12.767337));
    assert_eq!(cell.density_amu, Some(8.748104));
    assert_eq!(cell.density_g, Some(14.526569));
    assert_eq!(cell.lattice_parameters, [2.337223, 2.337223, 2.337223]);
    assert_eq!(cell.cell_angles, [90.0, 90.0, 90.0]);
    assert_eq!(cell.real_lattice[0], [2.3372228, 0.0, 0.0]);
    assert_eq!(cell.recip_lattice[2], [0.0, 0.0, 2.688312529]);

    assert!(run.geom_md.enthalpy.is_empty());
    assert!(run.geom_md.minimisation.is_empty());
    assert_eq!(opt.iterations.len(), 2);

    let first = &opt.iterations[0].geom_md;
    assert_eq!(first.enthalpy, [-2293.74356]);
    assert_eq!(first.minimisation.len(), 1);
    let table = &first.minimisation[0];
    assert_eq!(
        table.get("f_max"),
        Some(&GeomTableEntry::Criterion {
            value: 0.4266993,
            tolerance: 0.05,
            converged: false
        })
    );
    assert_eq!(
        table.get("de_ion").map(|e| matches!(
            e,
            GeomTableEntry::Criterion {
                converged: false,
                ..
            }
        )),
        Some(true)
    );
    assert_eq!(table.len(), 4);

    let second = &opt.iterations[1].geom_md;
    assert_eq!(second.enthalpy, [-2293.75785]);
    assert_eq!(
        opt.iterations[1]
            .geom_md
            .geom_opt
            .as_ref()
            .map(|g| g.trial.clone()),
        Some(vec![1.0])
    );
    assert_eq!(
        to_value(&second.forces),
        json!({"symmetrised": [[
            {"species": "O", "index": 1, "value": [0.29759, 0.29759, -0.0]},
            {"species": "Ti", "index": 1, "value": [0.0, 0.0, 0.0]}
        ]]})
    );
    assert_eq!(
        to_value(&second.stresses),
        json!({"symmetrised": [[-1.624594, 0.0, 0.0, -1.624594, 0.0, -0.176493]]})
    );
    assert_eq!(second.minimisation.len(), 3);
    let steps = &second.minimisation[1];
    assert_eq!(
        steps.get("trial step"),
        Some(&GeomTableEntry::Step {
            lambda: 1.0,
            fdelta: -0.064103,
            enthalpy: -2293.757852
        })
    );
    assert_eq!(
        second.minimisation[2].get("smax"),
        Some(&GeomTableEntry::Criterion {
            value: 0.0,
            tolerance: 0.1,
            converged: true
        })
    );
}

#[test]
fn bfgs_iterations_and_snapshot() {
    let run = parse_one(BFGS_ITERATIONS);
    assert!(run.geom_md.enthalpy.is_empty());
    let opt = run.geom_md.geom_opt.as_ref().expect("geom_opt");
    assert_eq!(opt.iterations.len(), 3);
    assert_eq!(opt.iterations[0].geom_md.enthalpy, [-100.0]);
    assert_eq!(opt.iterations[1].geom_md.enthalpy, [-110.0]);
    assert_eq!(opt.iterations[2].geom_md.enthalpy, [-120.0]);
    assert_eq!(
        opt.iterations[1]
            .geom_md
            .geom_opt
            .as_ref()
            .map(|g| g.trial.clone()),
        Some(vec![0.5])
    );
}

#[test]
fn bfgs_snapshot_takes_run_level_inputs() {
    let opts = ParseOptions {
        filters: Some(CastepFilters::FULL),
        ..Default::default()
    };
    let out = parse_castep_str(BFGS_SNAPSHOT, &opts).expect("parse");
    assert_no_warnings_for_geom(&out.warnings);
    let run = out.data.into_iter().next().expect("one run");
    assert!(run.scf.scf.is_empty());
    assert_eq!(
        run.cell.initial_cell.as_ref().map(|c| c.volume),
        Some(Some(99.764))
    );
    let opt = run.geom_md.geom_opt.as_ref().expect("geom_opt");
    assert_eq!(opt.iterations.len(), 3);

    let snapshot = &opt.iterations[0];
    assert_eq!(snapshot.scf.scf.len(), 1);
    assert_eq!(snapshot.scf.scf[0].len(), 3);
    assert_eq!(snapshot.geom_md.enthalpy, [-2293.74356]);
    assert_eq!(
        snapshot.geom_md.cell.as_ref().map(|c| c.real_lattice[0]),
        Some([4.6386363, 0.0, 0.0])
    );
    assert_eq!(
        to_value(&snapshot.geom_md.positions),
        json!([
            {"species": "Si", "index": 1, "value": [0.0, 0.0, 0.0]},
            {"species": "Si", "index": 2, "value": [0.25, 0.25, 0.25]}
        ])
    );

    let step = &opt.iterations[1];
    assert!(step.scf.scf.is_empty());
    assert_eq!(
        step.geom_md.cell.as_ref().map(|c| c.real_lattice[0]),
        Some([4.6, 0.0, 0.0])
    );
    assert_eq!(step.geom_md.minimisation.len(), 1);
    assert!(opt.iterations[2].geom_md.cell.is_none());
}

#[allow(clippy::approx_constant)]
#[test]
fn deloc_info_and_constraints() {
    let run = parse_one(DELOC_INFO);
    let d = run.geom_md.delocalised_internal.as_ref().expect("deloc");
    assert_eq!(
        d.constraint_mapping
            .as_ref()
            .map(|m| m.clone().into_iter().collect::<Vec<_>>()),
        Some(vec![(1, 15), (2, 43)])
    );
    assert_eq!(d.num_bonds, Some(16));
    assert_eq!(d.num_angles, Some(48));
    assert_eq!(d.num_dihedrals, Some(144));
    assert_eq!(d.num_internals, Some(208));
    assert_eq!(d.active_space_size, None);

    let c = &run.geom_md.internal_constraints;
    assert_eq!(c.len(), 3);
    assert_eq!(c[0].r#type, ConstraintType::Bond);
    assert_eq!(c[0].target, None);
    assert_eq!(c[0].current, 2.36);
    assert!(c[0].satisfied);
    assert_eq!(c[0].constraints.get(&4), Some(&vec![0, 0, 0]));
    assert_eq!(c[0].constraints.get(&5), Some(&vec![0, 0, -1]));
    assert_eq!(c[1].r#type, ConstraintType::Angle);
    assert_eq!(c[1].constraints.len(), 3);
    assert_eq!(c[2].r#type, ConstraintType::Torsion);
    assert_eq!(c[2].target, Some(3.141));
    assert_eq!(c[2].current, 99999.999);
    assert!(!c[2].satisfied);
    assert_eq!(c[2].constraints.get(&2), Some(&vec![1, 0, 0]));
}

#[test]
fn deloc_active_space() {
    let run = parse_one(DELOC_STEP);
    let d = run.geom_md.delocalised_internal.as_ref().expect("deloc");
    assert_eq!(d.active_space_size, Some(19));
    assert_eq!(d.num_dof, Some(24));
    assert_eq!(d.num_primitive_internals, Some(67));
    assert!(d.constraint_mapping.is_none());
}

#[test]
fn filters_gate_sections() {
    let opts = ParseOptions {
        filters: Some(CastepFilters::CELL),
        ..Default::default()
    };
    let out = parse_castep_str(GEOM_OUTPUT, &opts).expect("parse");
    assert!(out.data.iter().all(|run| run.geom_md.forces.is_none()
        && run.geom_md.geom_opt.is_none()
        && run.geom_md.minimisation.is_empty()));

    let opts = ParseOptions {
        filters: Some(CastepFilters::FORCE),
        ..Default::default()
    };
    let out = parse_castep_str(FORCES, &opts).expect("parse");
    let run = &out.data[0];
    assert!(run.geom_md.forces.is_some());
    assert!(run.geom_md.stresses.is_none());
    let out = parse_castep_str(GEOM_OUTPUT, &opts).expect("parse");
    assert!(out
        .data
        .iter()
        .all(|run| run.geom_md.geom_opt.is_none() && run.geom_md.forces.is_none()));

    let opts = ParseOptions {
        filters: Some(CastepFilters::FINAL_CONFIG),
        ..Default::default()
    };
    let out = parse_castep_str(GEOM_OUTPUT, &opts).expect("parse");
    let cfg = out.data[0]
        .geom_md
        .geom_opt
        .as_ref()
        .and_then(|g| g.final_configuration.as_ref());
    assert_eq!(cfg.and_then(|c| c.final_enthalpy), Some(-217.004345));
}

#[test]
fn overflow_row_warns_and_is_skipped() {
    let text = concat!(
        " ********************* Forces *********************\n",
        " *                                                *\n",
        " * Si              1     -2.27362             ************          -0.11133         *\n",
        " * Si              2     -2.00300             -0.71954             -0.89066         *\n",
        " *************************************************\n"
    );
    let out = parse_castep_str(text, &ParseOptions::default()).expect("parse");
    let run = &out.data[0];
    assert_eq!(out.warnings.len(), 1);
    assert_eq!(out.warnings[0].line, Some(3));
    assert_eq!(
        to_value(&run.geom_md.forces),
        json!({"non_descript": [[
            {"species": "Si", "index": 2, "value": [-2.003, -0.71954, -0.89066]}
        ]]})
    );
    let strict = ParseOptions {
        strict: true,
        ..Default::default()
    };
    assert!(parse_castep_str(text, &strict).is_err());
}

#[test]
fn truncated_geom_block_warns_without_panic() {
    let cut = GEOM_OUTPUT
        .find("Starting LBFGS iteration          1")
        .expect("marker");
    let out = parse_castep_str(&GEOM_OUTPUT[..cut + 40], &ParseOptions::default()).expect("parse");
    assert!(out.warnings.iter().any(|d| d.message.contains("truncated")));
}

#[test]
fn truncated_fixtures_never_panic() {
    for name in ["pp-md.castep", "si8-md.castep"] {
        let bytes = input(name);
        let step = (bytes.len() / 200).max(1);
        for cut in (0..bytes.len()).step_by(step) {
            let _ = parse_castep_bytes(&bytes[..cut], &ParseOptions::default());
        }
    }
}

#[test]
fn crlf_gives_identical_geom_data() {
    let bytes = input("pp-md.castep");
    let a = parse_castep_bytes(&bytes, &ParseOptions::default()).expect("parse");
    let b = parse_castep_bytes(&crlf(&bytes), &ParseOptions::default()).expect("parse");
    assert_eq!(a.data, b.data);
}
