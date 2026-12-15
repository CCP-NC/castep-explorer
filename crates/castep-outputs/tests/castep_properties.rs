mod common;

use castep_outputs::parsers::castep::properties::{
    BerryPhase, ElasticSection, MagresBlock, MullikenInfo,
};
use castep_outputs::parsers::castep::{parse_castep_bytes, parse_castep_str, CastepRun};
use castep_outputs::{CastepFilters, ParseOptions, ParseOutput};
use common::*;
use serde_json::Value;

fn one_run(text: &str) -> CastepRun {
    let out = parse_castep_str(text, &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    out.data.into_iter().next().unwrap()
}

fn parse_fixture(name: &str) -> ParseOutput<Vec<CastepRun>> {
    parse_castep_bytes(&input(name), &ParseOptions::default()).unwrap()
}

/// `Si_2_Si_5` (Python tuple-key stringified) -> `{atom_1, atom_2, ...}` list entries.
fn bonds_to_list(v: &mut Value) {
    let Value::Object(map) = v else { return };
    let mut out = Vec::new();
    for (k, val) in std::mem::take(map) {
        let parts: Vec<&str> = k.split('_').collect();
        let [sp1, i1, sp2, i2] = parts.as_slice() else {
            panic!("bad bond key {k}");
        };
        let mut entry = serde_json::Map::new();
        entry.insert(
            "atom_1".into(),
            serde_json::json!({"species": sp1, "index": i1.parse::<u64>().unwrap()}),
        );
        entry.insert(
            "atom_2".into(),
            serde_json::json!({"species": sp2, "index": i2.parse::<u64>().unwrap()}),
        );
        if let Value::Object(fields) = val {
            entry.extend(fields);
        }
        out.push(Value::Object(entry));
    }
    *v = Value::Array(out);
}

fn adapt_si8(golden: &mut Value) {
    let Value::Array(runs) = golden else {
        panic!("golden must be an array")
    };
    for run in runs {
        at_key(run, "mulliken_popn", |v| atom_map_to_list(v, Some("value")));
        at_key(run, "bonds", bonds_to_list);
    }
}

fn find<'a, T>(
    list: &'a [castep_outputs::types::AtomEntry<T>],
    species: &str,
    index: usize,
) -> &'a T {
    &list
        .iter()
        .find(|e| e.species == species && e.index == index)
        .unwrap_or_else(|| panic!("no entry {species} {index}"))
        .value
}

// ---------------------------------------------------------------------------
// Fixture parity
// ---------------------------------------------------------------------------

#[test]
fn si8_golden_parity() {
    let out = parse_fixture("si8-md.castep");
    assert_no_warnings(&out);
    let mut expected = golden("si8-md");
    adapt_si8(&mut expected);
    assert_runs_subset(&to_value(&out.data), &expected, &["mulliken_popn", "bonds"]);
}

#[test]
fn fixtures_without_population_sections_have_none() {
    for name in ["test.castep", "pp-md.castep"] {
        let out = parse_fixture(name);
        for run in &out.data {
            assert!(run.properties.mulliken_popn.is_none());
            assert!(run.properties.bonds.is_none());
            assert!(run.properties.elastic.is_none());
            assert!(run.properties.berry_phase.is_none());
        }
    }
}

#[test]
fn edge_cases_si8() {
    check_edge_cases("si8-md.castep", true, |bytes, opts| {
        parse_castep_bytes(bytes, opts)
    });
}

// ---------------------------------------------------------------------------
// Population analysis
// ---------------------------------------------------------------------------

#[test]
fn mulliken_spin_separated() {
    let run = one_run(
        "
     Atomic Populations (Mulliken)
     -----------------------------
Species          Ion Spin      s       p       d       f      Total   Charge(e)   Spin(hbar/2)
==============================================================================================
  Cr              1   up:     0.398   0.037   3.391   0.000   3.826    -0.000        1.653
                  1   dn:     0.341   0.097   1.735   0.000   2.174
  Cr              2   up:     0.341   0.097   1.735   0.000   2.174     0.000       -1.653
                  2   dn:     0.398   0.037   3.391   0.000   3.826
==============================================================================================
",
    );
    let popn = run.properties.mulliken_popn.unwrap();
    let cr1: &MullikenInfo = find(&popn, "Cr", 1);
    assert!(cr1.spin_sep);
    assert_eq!(cr1.s, None);
    assert_eq!(cr1.up_total, Some(3.826));
    assert_eq!(cr1.dn_d, Some(1.735));
    assert_eq!(cr1.total, 6.0);
    assert_eq!(cr1.spin, Some(1.653));
    let cr2 = find(&popn, "Cr", 2);
    assert_eq!(cr2.spin, Some(-1.653));
    assert_eq!(cr2.up_d, Some(1.735));
}

#[test]
fn mulliken_unpolarised_and_missing_charge() {
    let run = one_run(
        "
     Atomic Populations (Mulliken)
     -----------------------------
Species          Ion     s       p       d       f      Total   Charge (e)
==========================================================================
  Si              1     1.319   2.681   0.000   7.000   4.000     0.000
  Si              2     1.319   2.681   3.000   0.000   4.000     2.000
==========================================================================
",
    );
    let popn = run.properties.mulliken_popn.unwrap();
    let si2 = find(&popn, "Si", 2);
    assert!(!si2.spin_sep);
    assert_eq!(
        (si2.s, si2.d, si2.total, si2.charge, si2.spin),
        (Some(1.319), Some(3.0), 4.0, 2.0, None)
    );
    assert_eq!(si2.up_s, None);
}

#[test]
fn mulliken_missing_down_line_warns_and_skips() {
    let out = parse_castep_str(
        "
     Atomic Populations (Mulliken)
Species          Ion Spin      s       p       d       f      Total   Charge(e)   Spin(hbar/2)
==============================================================================================
  Cr              1   up:     0.398   0.037   3.391   0.000   3.826    -0.000        1.653
==============================================================================================
",
        &ParseOptions::default(),
    )
    .unwrap();
    assert!(out.warnings.iter().any(|w| w.message.contains("down-spin")));
    assert!(out.data[0]
        .properties
        .mulliken_popn
        .as_ref()
        .unwrap()
        .is_empty());
}

#[test]
fn orbital_populations() {
    let run = one_run(
        "
            Orbital Populations
     Ion    Atom   Orbital             Charge
  -------------------------------------------
      N     1      S                    1.390
      N     1      Px                   1.329
      C     2      S                    3.000
  -------------------------------------------
                           Total:      19.999
  -------------------------------------------
The total projected population is   19.999   0.000
",
    );
    let orb = run.properties.orbital_popn.unwrap();
    let n1 = find(&orb.atoms, "N", 1);
    assert_eq!(n1["S"], 1.39);
    assert_eq!(n1["Px"], 1.329);
    assert_eq!(find(&orb.atoms, "C", 2).len(), 1);
    assert_eq!(orb.total, Some(19.999));
    // The "total projected" line follows the third dash rule, outside the block (as upstream).
    assert_eq!(orb.total_projected, None);
}

#[test]
fn bonds_with_and_without_spin() {
    let run = one_run(
        "
                 Bond                   Population      Length (A)
======================================================================
              Si 1 -- Si 2                   3.06        2.33434
              C  1 -- Si 1                  99.10        3.14159
======================================================================
",
    );
    let bonds = run.properties.bonds.unwrap();
    assert_eq!(bonds.len(), 2);
    assert_eq!(
        bonds[0].atom_1,
        castep_outputs::types::AtomIndex::new("Si", 1)
    );
    assert_eq!(
        bonds[0].atom_2,
        castep_outputs::types::AtomIndex::new("Si", 2)
    );
    assert_eq!(
        (bonds[0].population, bonds[0].length, bonds[0].spin),
        (3.06, 2.33434, None)
    );
    assert_eq!(
        bonds[1].atom_1,
        castep_outputs::types::AtomIndex::new("C", 1)
    );
    assert_eq!(bonds[1].population, 99.1);

    let spin = one_run(
        "
                 Bond                   Population        Spin       Length (A)
================================================================================
              Cr 1 -- Cr 2                   1.66        -0.15          2.48636
================================================================================
",
    );
    let b = &spin.properties.bonds.unwrap()[0];
    assert_eq!(
        (b.population, b.spin, b.length),
        (1.66, Some(-0.15), 2.48636)
    );
}

#[test]
fn born_charges_with_label() {
    let run = one_run(
        "
 ===================================================
                   Born Effective Charges
                   ----------------------
   Si      1        -2.01676     0.00000    -0.00000 ID=geoff
                     0.00000    -3.01676    -0.00000
                     0.00000    -0.00000    -4.01676
   Si      2        -5.01676     0.00000    -0.00000
                     0.00000    -6.01676    -0.00000
                     0.00000    -0.00000    -7.01676
 ===================================================
",
    );
    assert_eq!(run.properties.born.len(), 1);
    let born = &run.properties.born[0];
    assert_eq!(find(born, "Si [geoff]", 1)[1], [0.0, -3.01676, -0.0]);
    assert_eq!(find(born, "Si", 2)[2], [0.0, -0.0, -7.01676]);
}

#[test]
fn born_truncated_warns() {
    let out = parse_castep_str(
        "
                   Born Effective Charges
   Si      1        -2.01676     0.00000    -0.00000
                     0.00000    -3.01676    -0.00000
",
        &ParseOptions::default(),
    )
    .unwrap();
    assert!(!out.warnings.is_empty());
}

#[test]
fn hirshfeld_and_elf() {
    let run = one_run(
        "
     Hirshfeld Analysis
     ------------------
Species   Ion     Hirshfeld Charge (e)
======================================
  H        1                -1.00
  F        1                17.00
======================================
",
    );
    let h = run.properties.hirshfeld.unwrap();
    assert_eq!(find(&h, "H", 1), &-1.0);
    assert_eq!(find(&h, "F", 1), &17.0);

    let run = one_run(
        "
      ELF grid sample
-----------------------
 ELF        1 0.506189
 ELF        2 0.506191
 ELF        3 0.506194
-----------------------
",
    );
    assert_eq!(run.properties.elf, Some(vec![0.506189, 0.506191, 0.506194]));
}

// ---------------------------------------------------------------------------
// NMR / magres
// ---------------------------------------------------------------------------

fn magres_of(run: &CastepRun) -> &[MagresBlock] {
    &run.properties.magres
}

#[test]
fn magres_tables() {
    let run = one_run(
        "
  ===============================================================================
  |                Chemical Shielding and Electric Field Gradient Tensors       |
  |-----------------------------------------------------------------------------|
  |     Nucleus                       Shielding tensor             EFG Tensor   |
  |    Species            Ion    Iso(ppm)   Aniso(ppm)  Asym    Cq(MHz)    Eta  |
  |    H                  1       28.24       8.55      0.11   1.968E-01   0.02 |
  |    H:T                3       28.71       7.26      N/A    1.996E-01   0.01 |
  ===============================================================================
",
    );
    let b = &magres_of(&run)[0];
    assert_eq!(b.task, "Chemical Shielding and Electric Field Gradient");
    let h1 = find(&b.atoms, "H", 1);
    assert_eq!(
        (h1.cs_iso, h1.cs_aniso, h1.asym, h1.cq, h1.eta),
        (
            Some(28.24),
            Some(8.55),
            Some(Some(0.11)),
            Some(0.1968),
            Some(0.02)
        )
    );
    let ht = find(&b.atoms, "H:T", 3);
    assert_eq!(ht.asym, Some(None));
    assert_eq!(ht.cq, Some(0.1996));

    let run = one_run(
        "
  ==============================================================================
  |                            Isotropic J-coupling                                |
  |--------------------------------------------------------------------------------|
  |     Nucleus                               J-coupling values                    |
  |  Species          Ion     FC           SD         PARA       DIA       TOT(Hz) |
  |** C                 1     --.--       --.--       --.--      --.--       --.-- |
  |   C                 2    128.25        3.20       -1.22      -0.48      129.75 |
  |                                                                                |
  ==============================================================================
",
    );
    let b = &magres_of(&run)[0];
    assert_eq!(b.task, "(An)Isotropic J-coupling");
    assert_eq!(b.atoms.len(), 1);
    let c2 = find(&b.atoms, "C", 2);
    assert_eq!(
        (
            c2.fermi_contact,
            c2.spin_dipolar,
            c2.paramagnetic,
            c2.diamagnetic,
            c2.total
        ),
        (
            Some(128.25),
            Some(3.2),
            Some(-1.22),
            Some(-0.48),
            Some(129.75)
        )
    );

    let run = one_run(
        "
  ==============================================================
  |                        Hyperfine Tensor                    |
  |------------------------------------------------------------|
  |     Nucleus                         Hyperfine tensor       |
  |    Species          Ion                 Iso(MHz)           |
  |    H                  1                  -1.227E+03        |
  ==============================================================
",
    );
    let b = &magres_of(&run)[0];
    assert_eq!(b.task, "Hyperfine");
    assert_eq!(find(&b.atoms, "H", 1).hf_iso, Some(-1227.0));
}

#[test]
fn magres_shielding_and_efg_tables() {
    let run = one_run(
        "
  ====================================================================
  |                      Chemical Shielding Tensor                   |
  |------------------------------------------------------------------|
  |     Nucleus                            Shielding tensor          |
  |  Species            Ion            Iso(ppm)   Aniso(ppm)  Asym   |
  |    C                1              162.01     175.31      0.00   |
  |    C                2              162.00     175.31      N/A    |
  |    C:tag            2              162.00     175.31      1.00   |
  ====================================================================
",
    );
    let b = &magres_of(&run)[0];
    assert_eq!(b.task, "Chemical Shielding");
    assert_eq!(find(&b.atoms, "C", 1).asym, Some(Some(0.0)));
    assert_eq!(find(&b.atoms, "C", 2).asym, Some(None));
    assert_eq!(find(&b.atoms, "C:tag", 2).cs_iso, Some(162.0));

    let run = one_run(
        "
  ===============================================================
  |                Electric Field Gradient Tensor               |
  |-------------------------------------------------------------|
  |     Nucleus                              EFG tensor         |
  |    Species            Ion             Cq(MHz)        Asym   |
  |    H                  1             1.968E-01        0.02   |
  |    H:T                3             1.996E-01        N/A    |
  ===============================================================
",
    );
    let b = &magres_of(&run)[0];
    assert_eq!(b.task, "Electric Field Gradient");
    let h1 = find(&b.atoms, "H", 1);
    assert_eq!(
        (h1.cq, h1.asym, h1.cs_iso),
        (Some(0.1968), Some(Some(0.02)), None)
    );
    assert_eq!(find(&b.atoms, "H:T", 3).asym, Some(None));
}

// ---------------------------------------------------------------------------
// Elastic
// ---------------------------------------------------------------------------

fn elastic_of(run: &CastepRun) -> &ElasticSection {
    run.properties.elastic.as_ref().unwrap()
}

#[test]
fn elastic_tensors() {
    let run = one_run(
        "
 ===============================================================================
                          Elastic Constants Tensor (GPa)
 -------------------------------------------------------------------------------
    167.397133    58.771201    58.771201     0.000000     0.000000    -0.000000
     58.771201   167.397133    58.771201     0.000000     0.000000    -0.000000
     58.771201    58.771201   167.397133     0.000000    -0.000000    -0.000000
      0.000000     0.000000     0.000000   102.034195    -0.000000     0.000000
      0.000000     0.000000    -0.000000    -0.000000   102.034195     0.000000
     -0.000000    -0.000000    -0.000000     0.000000     0.000000   102.034195
 ===============================================================================
",
    );
    let c = elastic_of(&run).elastic_constants.unwrap();
    assert_eq!(c[0], [167.397133, 58.771201, 58.771201, 0.0, 0.0, -0.0]);
    assert_eq!(c[5][5], 102.034195);

    let run = one_run(
        "
 ===============================================================================
                           Compliance Matrix (GPa^-1)
 -------------------------------------------------------------------------------
   0.007307109 -0.001898796 -0.001898796  0.000000000 -0.000000000  0.000000000
  -0.001898796  0.007307109 -0.001898796 -0.000000000  0.000000000  0.000000000
  -0.001898796 -0.001898796  0.007307109 -0.000000000  0.000000000 -0.000000000
   0.000000000 -0.000000000 -0.000000000  0.009800636  0.000000000 -0.000000000
  -0.000000000  0.000000000  0.000000000  0.000000000  0.009800636 -0.000000000
   0.000000000  0.000000000 -0.000000000 -0.000000000 -0.000000000  0.009800636
 ===============================================================================
",
    );
    let m = elastic_of(&run).compliance_matrix.unwrap();
    assert_eq!(m[3][3], 0.009800636);
    assert!(elastic_of(&run).elastic_constants.is_none());
}

#[test]
fn elastic_contributions() {
    let run = one_run(
        "
Ewald Contribution ::
      -0.01327650       0.00132942       0.00132942       0.00000000      -0.00000000       0.00000000
       0.00132942      -0.01327650       0.00132942      -0.00000000      -0.00000000      -0.00000000
       0.00132942       0.00132942      -0.01327650      -0.00000000      -0.00000000       0.00000000
       0.00000000      -0.00000000      -0.00000000       0.01194708       0.00000000      -0.00000000
      -0.00000000      -0.00000000      -0.00000000       0.00000000       0.01194708       0.00000000
       0.00000000      -0.00000000       0.00000000      -0.00000000       0.00000000       0.01194708

<psi^1|H^(1)|psi^0> Contribution ::
      -0.01546697      -0.00212167      -0.00212167       0.00000000       0.00000000       0.00000000
      -0.00212167      -0.01546697      -0.00212167       0.00000000       0.00000000       0.00000000
      -0.00212167      -0.00212167      -0.01546697       0.00000000       0.00000000       0.00000000
       0.00000000       0.00000000       0.00000000      -0.01407441       0.00000000       0.00000000
       0.00000000       0.00000000       0.00000000       0.00000000      -0.01407441       0.00000000
       0.00000000       0.00000000       0.00000000       0.00000000       0.00000000      -0.01407441

",
    );
    let e = elastic_of(&run);
    assert_eq!(e.contributions.len(), 2);
    assert_eq!(e.contributions["Ewald Contribution"][0][0], -0.0132765);
    assert_eq!(
        e.contributions["<psi^1|H^(1)|psi^0> Contribution"][3][3],
        -0.01407441
    );
}

#[test]
fn elastic_properties_table() {
    let run = one_run(
        "
 ===============================================================================
                               Elastic Properties
 -------------------------------------------------------------------------------
                            x              y              z
 -------------------------------------------------------------------------------
  Young's Modulus ::     136.853034     136.853034     136.853034     (GPa)

 -------------------------------------------------------------------------------
                        xy        xz        yx        yz        zx        zy
 -------------------------------------------------------------------------------
  Poisson Ratios  :: 0.259856  0.259856  0.259856  0.259856  0.259856  0.259856

 -------------------------------------------------------------------------------
                          Voigt          Reuss          Hill
 -------------------------------------------------------------------------------
   Bulk Modulus   ::      94.979845      94.979845      94.979845     (GPa)
  Shear Modulus   ::      82.945704      75.499588      79.222646     (GPa)

 -------------------------------------------------------------------------------
                                 Speed of Sound
 -------------------------------------------------------------------------------
                            x              y              z
 -------------------------------------------------------------------------------
                  x       83.994377      49.768951      49.768951     (A/ps)
  (Anisotropic)   y       49.768951      83.994377      49.768951     (A/ps)
                  z       49.768951      49.768951      83.994377     (A/ps)

 Assuming Isotropic material
  Longitudinal waves ::     91.950170   (A/ps)
   Transverse waves  ::     57.783105   (A/ps)
 ===============================================================================
",
    );
    let p = &elastic_of(&run).properties;
    assert_eq!(p.young_s_modulus, Some([136.853034; 3]));
    assert_eq!(p.poisson_ratios, Some([0.259856; 6]));
    assert_eq!(p.bulk_modulus, Some([94.979845; 3]));
    assert_eq!(p.shear_modulus, Some([82.945704, 75.499588, 79.222646]));
    assert_eq!(
        p.speed_of_sound.unwrap()[2],
        [49.768951, 49.768951, 83.994377]
    );
    assert_eq!(p.longitudinal_waves, Some(91.95017));
    assert_eq!(p.transverse_waves, Some(57.783105));
}

// ---------------------------------------------------------------------------
// Berry phase
// ---------------------------------------------------------------------------

fn berry_of(run: &CastepRun) -> &BerryPhase {
    run.properties.berry_phase.as_ref().unwrap()
}

#[test]
fn berry_phase_normal() {
    let run = one_run(
        "
         ------------------------------------
         Berry phase polarisation calculation
         ------------------------------------
=====================================================================================
 Polarisation (C/m^2) in Recip Lattice Basis defined on range [-Quantum/2:Quantum/2]
              Direction                   Electronic   Ionic    Total    (Quantum)
=====================================================================================
 G_1:  (  1.0000,  0.0000,  0.0000   )      0.0000    0.0000    0.0000 (    1.9803 )
 G_2:  (  0.0000,  1.0000,  0.0000   )      0.0000    0.0000    0.0000 (    1.9803 )
 G_3:  (  0.0000,  0.0000,  1.0000   )     -0.5925    0.8173    0.2248 (    2.1052 )
=====================================================================================

=====================================================================================
 Ionic Polarisation (Cartesian Basis):    0.000000    0.000000    0.014284 (e/bohr^2)
 Elec  Polarisation (Cartesian Basis):    0.000000    0.000000   -0.010355 (e/bohr^2)
 Total Polarisation (Cartesian Basis):    0.000000    0.000000    0.003929 (e/bohr^2)
=====================================================================================

=====================================================================================
 Ionic Polarisation (Cartesian Basis):    0.000000    0.000000    0.817250 (C/m^2)
 Elec  Polarisation (Cartesian Basis):    0.000000    0.000000   -0.592465 (C/m^2)
 Total Polarisation (Cartesian Basis):    0.000000    0.000000    0.224785 (C/m^2)
=====================================================================================
",
    );
    let b = berry_of(&run);
    assert_eq!(b.elec.as_ref().unwrap().val, [0.0, 0.0, -0.592465]);
    assert_eq!(b.ionic.as_ref().unwrap().units, "C/m^2");
    assert_eq!(b.total.as_ref().unwrap().val, [0.0, 0.0, 0.224785]);
    let pol = b.polarisation.as_ref().unwrap();
    assert_eq!(pol.directions.len(), 3);
    let d = pol
        .directions
        .iter()
        .find(|d| d.direction == [0.0, 0.0, 1.0])
        .unwrap();
    assert_eq!(
        (d.elec, d.ionic, d.total, d.quantum),
        (-0.5925, 0.8173, 0.2248, 2.1052)
    );
    assert_eq!(d.units, "C/m^2");
}

#[test]
fn berry_phase_verbose_ionic_contribution() {
    let mut text = String::from(
        "
=====================================================================================
             Ionic contribution to polarisation (phase) [-1:1]
=====================================================================================
ni nsp  Zion     frac_a1     frac_a2     frac_a3      pol_G1      pol_G2     pol_G3
  1 1   6.00    0.500000    0.500000   -0.135200    1.000000    1.000000   -0.811200
  2 1   6.00    0.500000    0.000000    0.603000    1.000000    0.000000   -0.382000
  1 2  12.00    0.500000    0.500000    0.529300    0.000000    0.000000    0.351600
 Total ionic polarisation (phase [-1:1])            0.000000    0.000000    0.776400
=====================================================================================

=====================================================================================
             Polarisation (phase) [-1:1] in Recip Lattice Basis (G_1, G_2, G_3)
=====================================================================================
Electronic polarisation     0.000000    0.000000   -0.562849
Ionic polarisation          0.000000    0.000000    0.776400
Total polarisation          0.000000    0.000000    0.213551
=====================================================================================

=====================================================================================
      Volume Polarisation (e /bohr^2)    in Recip Lattice Basis (G_1, G_2, G_3)
=====================================================================================
Electronic polarisation     0.000000    0.000000   -0.010355
Ionic polarisation          0.000000    0.000000    0.014284
Total polarisation          0.000000    0.000000    0.003929
=====================================================================================
",
    );
    text.push_str(&"=====\n".repeat(14));
    let run = one_run(&text);
    let b = berry_of(&run);
    let ic = b.ionic_contribution_to_polarisation.as_ref().unwrap();
    assert_eq!(ic.units, "phase");
    assert_eq!(ic.total, [0.0, 0.0, 0.7764]);
    assert_eq!(ic.ions.len(), 3);
    let first = &ic.ions[0];
    assert_eq!((first.species, first.ion), (1, 1));
    assert_eq!(first.coords, [0.5, 0.5, -0.1352]);
    assert_eq!(first.polarisation, [1.0, 1.0, -0.8112]);
    assert_eq!((ic.ions[2].species, ic.ions[2].ion), (2, 1));

    let pol = b.polarisation.as_ref().unwrap();
    assert_eq!(pol.phase.as_ref().unwrap()["Ionic"], vec![0.0, 0.0, 0.7764]);
    assert!(pol.val.is_none());
    let vol = b.volume_polarisation.as_ref().unwrap();
    assert_eq!(vol.units, "e /bohr^2");
    assert_eq!(vol.electronic, Some([0.0, 0.0, -0.010355]));
    assert_eq!(vol.total, Some([0.0, 0.0, 0.003929]));
}

#[test]
fn berry_phase_truncated_warns_without_panic() {
    let out = parse_castep_str(
        "
=====================================================================================
             Ionic contribution to polarisation (phase) [-1:1]
=====================================================================================
ni nsp  Zion     frac_a1     frac_a2     frac_a3      pol_G1      pol_G2     pol_G3
  1 1   6.00    0.500000    0.500000   -0.135200    1.000000    1.000000   -0.811200
",
        &ParseOptions::default(),
    )
    .unwrap();
    assert!(!out.warnings.is_empty());
    assert!(out
        .data
        .iter()
        .all(|run| run.properties.berry_phase.is_none()));
}

// ---------------------------------------------------------------------------
// Filters, CRLF, truncation
// ---------------------------------------------------------------------------

const POPN_SNIPPET: &str = "
     Atomic Populations (Mulliken)
     -----------------------------
Species          Ion     s       p       d       f      Total   Charge (e)
==========================================================================
  Si              1     1.319   2.681   0.000   7.000   4.000     0.000
==========================================================================

                 Bond                   Population      Length (A)
======================================================================
              Si 2 -- Si 5                   0.69        2.26159
======================================================================
";

#[test]
fn popn_filter_skips_sections_but_consumes_them() {
    let opts = ParseOptions {
        filters: Some(CastepFilters::HIGH & !CastepFilters::POPN_ANALYSIS),
        ..Default::default()
    };
    let out = parse_castep_str(POPN_SNIPPET, &opts).unwrap();
    assert!(out
        .data
        .iter()
        .all(|run| run.properties.mulliken_popn.is_none()));
    assert!(out.data.iter().all(|run| run.properties.bonds.is_none()));

    let out = parse_castep_str(POPN_SNIPPET, &ParseOptions::default()).unwrap();
    assert!(out.data[0].properties.mulliken_popn.is_some());
    assert_eq!(out.data[0].properties.bonds.as_ref().unwrap().len(), 1);
}

#[test]
fn elastic_filter_skips_tensor() {
    let text = "
 ===============================================================================
                          Elastic Constants Tensor (GPa)
 -------------------------------------------------------------------------------
    167.397133    58.771201    58.771201     0.000000     0.000000    -0.000000
 ===============================================================================
";
    let opts = ParseOptions {
        filters: Some(CastepFilters::HIGH & !CastepFilters::ELASTIC),
        ..Default::default()
    };
    let out = parse_castep_str(text, &opts).unwrap();
    assert!(out.data.iter().all(|run| run.properties.elastic.is_none()));
}

#[test]
fn crlf_gives_identical_data() {
    let text = format!("{POPN_SNIPPET}{}", "=====\n".repeat(2));
    let lf = parse_castep_str(&text, &ParseOptions::default()).unwrap();
    let crlf_bytes = crlf(text.as_bytes());
    let cr = parse_castep_bytes(&crlf_bytes, &ParseOptions::default()).unwrap();
    assert_eq!(lf.data, cr.data);
}

#[test]
fn truncated_sections_never_panic() {
    let full = "
     Atomic Populations (Mulliken)
Species          Ion Spin      s       p       d       f      Total   Charge(e)   Spin(hbar/2)
==============================================================================================
  Cr              1   up:     0.398   0.037   3.391   0.000   3.826    -0.000        1.653
                  1   dn:     0.341   0.097   1.735   0.000   2.174
==============================================================================================
                 Bond                   Population        Spin       Length (A)
================================================================================
              Cr 1 -- Cr 2                   1.66        -0.15          2.48636
================================================================================
  ===============================================================================
  |                Chemical Shielding and Electric Field Gradient Tensors       |
  |-----------------------------------------------------------------------------|
  |    H                  1       28.24       8.55      0.11   1.968E-01   0.02 |
  ===============================================================================
Ewald Contribution ::
      -0.01327650       0.00132942       0.00132942       0.00000000      -0.00000000       0.00000000
";
    for cut in 0..full.len() {
        let Some(slice) = full.get(..cut) else {
            continue;
        };
        let _ = parse_castep_str(slice, &ParseOptions::default());
    }
}
