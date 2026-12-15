mod common;

use castep_outputs::parsers::castep::{parse_castep_bytes, parse_castep_str, CastepFilters};
use castep_outputs::{ParseOptions, Severity};
use common::*;
use serde_json::{json, Value};

const HEADER_KEYS: &[&str] = &[
    "build_info",
    "time_started",
    "initialisation_time",
    "calculation_time",
    "finalisation_time",
    "total_time",
    "peak_memory_use",
    "parallel_efficiency",
    "continuation",
    "warning",
    "memory_estimate",
    "title",
    "options",
];

fn with_filters(filters: CastepFilters) -> ParseOptions {
    ParseOptions {
        filters: Some(filters),
        ..Default::default()
    }
}

/// Header fields of the first run of a snippet, parsed with default options.
fn header_of(text: &str) -> Value {
    let out = parse_castep_str(text, &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    let run = out.data.first().expect("one run");
    to_value(&run.header)
}

fn check_fixture(name: &str, golden_name: &str, skip: &[&str]) {
    let out = parse_castep_bytes(&input(name), &ParseOptions::default()).unwrap();
    for w in out
        .warnings
        .iter()
        .filter(|w| w.severity == Severity::Warning)
    {
        eprintln!("{name}: warning at line {:?}: {}", w.line, w.message);
    }
    let keys: Vec<&str> = HEADER_KEYS
        .iter()
        .copied()
        .filter(|k| !skip.contains(k))
        .collect();
    assert_runs_subset(&to_value(&out.data), &golden(golden_name), &keys);
}

#[test]
fn golden_parity_test_castep() {
    check_fixture("test.castep", "castep", &[]);
}

#[test]
fn golden_parity_pp_md() {
    check_fixture("pp-md.castep", "pp-md", &[]);
}

/// Upstream's MD sub-parse (geom_md, `curr_run["memory_estimate"] = ...`) replaces the
/// header's list with the MD table, so the golden holds only that table. The header
/// module itself yields both tables; that overwrite is checked by the integrator.
#[test]
fn golden_parity_si8_md() {
    check_fixture("si8-md.castep", "si8-md", &["memory_estimate"]);
}

#[test]
fn si8_first_memory_table_is_kept_by_header() {
    let out = parse_castep_bytes(&input("si8-md.castep"), &ParseOptions::default()).unwrap();
    let tables = &out.data[0].header.memory_estimate;
    assert_eq!(tables.len(), 2);
    assert_eq!(tables[0]["model_and_support_data"].memory, 12.3);
    assert_eq!(tables[1]["model_and_support_data"].memory, 22.9);
}

#[test]
fn crlf_gives_identical_data() {
    for name in ["test.castep", "pp-md.castep", "si8-md.castep"] {
        let bytes = input(name);
        let base = parse_castep_bytes(&bytes, &ParseOptions::default()).unwrap();
        let crlf_out = parse_castep_bytes(&crlf(&bytes), &ParseOptions::default()).unwrap();
        assert_eq!(base.data, crlf_out.data, "{name}: CRLF changed data");
    }
}

#[test]
fn truncated_build_banner_warns_not_panics() {
    let text = " Compiled for  GNU 12.2.1 on 14-04-2023 15:14:41\n from code version 2c6c6d262\n";
    let out = parse_castep_str(text, &ParseOptions::default()).unwrap();
    assert!(out.warnings.iter().any(|w| w.severity == Severity::Warning));
    assert!(out.data.iter().all(|run| run.header.build_info.is_none()));
}

#[test]
fn truncation_never_panics_on_header_fixture() {
    let bytes = input("test.castep");
    for cut in (0..bytes.len()).step_by(bytes.len() / 150 + 1) {
        let _ = parse_castep_bytes(&bytes[..cut], &ParseOptions::default());
    }
}

#[test]
fn sys_info_filter_controls_build_info_and_warnings() {
    let bytes = input("test.castep");
    let off = parse_castep_bytes(&bytes, &with_filters(CastepFilters::PARAMETERS)).unwrap();
    let run = off.data.first().unwrap();
    assert!(run.header.build_info.is_none());
    assert!(run.header.time_started.is_none());
    assert!(run.header.warning.is_empty());
    assert!(run.header.memory_estimate.is_empty());

    let on = parse_castep_bytes(&bytes, &with_filters(CastepFilters::SYS_INFO)).unwrap();
    let run = on.data.first().unwrap();
    assert!(run.header.build_info.is_some());
    assert!(run.header.time_started.is_some());
    assert!(!run.header.warning.is_empty());
    assert!(!run.header.memory_estimate.is_empty());
    assert!(run.header.options.is_none());
}

#[test]
fn parameters_filter_controls_title_and_options() {
    let bytes = input("test.castep");
    let off = parse_castep_bytes(&bytes, &with_filters(CastepFilters::SYS_INFO)).unwrap();
    let run = off.data.first().unwrap();
    assert!(run.header.title.is_none());
    assert!(run.header.options.is_none());

    let on = parse_castep_bytes(&bytes, &with_filters(CastepFilters::PARAMETERS)).unwrap();
    let run = on.data.first().unwrap();
    assert!(run.header.title.is_some());
    assert!(run.header.options.is_some());
    assert!(run.header.build_info.is_none());
}

#[test]
fn build_version() {
    let got = header_of(
        r#"
        Compiled for  GNU 12.2.1 on 14-04-2023 15:14:41
        from code version 2c6c6d262 update-jenkins Fri Apr 14 15:13:22 2023 +0100
        Compiler: GNU Fortran 12.2.1; Optimisation: FAST
        Comms   : Open MPI v4.1.4
        MATHLIBS: blas (LAPACK version 3.11.0)
        FFT Lib : fftw3 version fftw-3.3.10-sse2-avx
        Fundamental constants values: CODATA 2018
        "#,
    );
    assert_eq!(
        got,
        json!({"build_info": {
            "summary": "Compiled for GNU 12.2.1 on 14-04-2023 15:14:41 from code version 2c6c6d262 update-jenkins Fri Apr 14 15:13:22 2023 +0100",
            "compiler": "GNU Fortran 12.2.1; Optimisation: FAST",
            "comms": "Open MPI v4.1.4",
            "mathlibs": "blas (LAPACK version 3.11.0)",
            "fft_lib": "fftw3 version fftw-3.3.10-sse2-avx",
            "fundamental_constants_values": "CODATA 2018",
        }})
    );
}

#[test]
fn final_printout() {
    let got = header_of(
        r#"
Initialisation time =      1.07 s
Calculation time    =    135.01 s
Finalisation time   =      0.03 s
Total time          =    136.11 s
Peak Memory Use     = 149108 kB

Overall parallel efficiency rating: Satisfactory (64%)
        "#,
    );
    assert_eq!(
        got,
        json!({
            "calculation_time": 135.01,
            "finalisation_time": 0.03,
            "initialisation_time": 1.07,
            "peak_memory_use": 149108.0,
            "total_time": 136.11,
            "parallel_efficiency": 64.0,
        })
    );
}

#[test]
fn external_files_marker_rewinds() {
    let got = header_of("Initialisation time = 1.0 s\nFinalisation time = 2.0 s <-- external\n");
    assert_eq!(got, json!({"initialisation_time": 1.0}));
}

#[test]
fn title() {
    let got = header_of(
        r#"
************************************ Title ************************************
 CASTEP calculation for SSEC2016

        "#,
    );
    assert_eq!(got, json!({"title": "CASTEP calculation for SSEC2016"}));
}

#[test]
fn warnings() {
    let got = header_of(
        r#"
 WARNING - requested pressure too low to be accurately maintained
         - proceed with caution ...
 Warning - deprecated keyword PHONON_SUM_RULE found in input file
         - preferred usage is PHONON_SUM_RULE_METHOD

 Warning in parameters_validate: current value of
   ELEC_ENERGY_TOL = 0.100000E-07eV
   is too large to achieve desired level of convergence of response properties.
   This may cause convergence failures and/or inaccuracy of results
   of PHONON calculations - recommend you use a smaller value, e.g.
   ELEC_ENERGY_TOL ~ 0.221894E-09eV

 Warning in parameters_validate: current value of
   ELEC_EIGENVALUE_TOL = 0.500000E-08eV
   is too large to achieve desired level of convergence of response properties.
   This may cause convergence failures and/or inaccuracy of results
   of PHONON calculations - recommend you use a smaller value, e.g.
   ELEC_EIGENVALUE_TOL = 0.221894E-09eV

TS: Warning - a minimum between Reactant-TS was found for image   3

  **********************************************************
  *** There were at least     1 warnings during this run ***
  *** => please check the whole of this file carefully!  ***
  **********************************************************

???????????????????????????????????????????????????????????????????????
                     Warning in secondd_find_acoustics
    Failed to identify 3 eigenvectors with acoustic character
    Acoustic sum rule correction will only be applied to 2 mode(s)
????????????????????????????????????????????????????????????????????????
        "#,
    );
    assert_eq!(
        got,
        json!({"warning": [
            "WARNING - requested pressure too low to be accurately maintained - proceed with caution ...",
            "Warning - deprecated keyword PHONON_SUM_RULE found in input file - preferred usage is PHONON_SUM_RULE_METHOD",
            "Warning in parameters_validate: current value of ELEC_ENERGY_TOL = 0.100000E-07eV is too large to achieve desired level of convergence of response properties. This may cause convergence failures and/or inaccuracy of results of PHONON calculations - recommend you use a smaller value, e.g. ELEC_ENERGY_TOL ~ 0.221894E-09eV",
            "Warning in parameters_validate: current value of ELEC_EIGENVALUE_TOL = 0.500000E-08eV is too large to achieve desired level of convergence of response properties. This may cause convergence failures and/or inaccuracy of results of PHONON calculations - recommend you use a smaller value, e.g. ELEC_EIGENVALUE_TOL = 0.221894E-09eV",
            "TS: Warning - a minimum between Reactant-TS was found for image   3",
            "Warning in secondd_find_acoustics Failed to identify 3 eigenvectors with acoustic character Acoustic sum rule correction will only be applied to 2 mode(s)",
        ]})
    );
}

#[test]
fn line_after_warning_is_not_swallowed() {
    let got = header_of(" WARNING - first\n Title line\n Run started: now\n");
    assert_eq!(got["warning"], json!(["WARNING - first"]));
    assert_eq!(got["time_started"], json!("now"));
}

#[test]
fn memory_estimate() {
    let got = header_of(
        r#"
        +---------------- MEMORY AND SCRATCH DISK ESTIMATES PER PROCESS --------------+
        |                                                     Memory          Disk    |
        | Baseline code, static data and system overhead      239.0 MB         0.0 MB |
        | BLAS internal memory storage                          0.0 MB         0.0 MB |
        | Model and support data                             3780.5 MB         0.0 MB |
        | Electronic energy minimisation requirements        6100.6 MB         0.0 MB |
        | Force calculation requirements                        9.8 MB         0.0 MB |
        |                                               ----------------------------- |
        | Approx. total storage required per process        10120.1 MB         0.0 MB |
        |                                                                             |
        | Requirements will fluctuate during execution and may exceed these estimates |
        +-----------------------------------------------------------------------------+
        "#,
    );
    assert_eq!(
        got,
        json!({"memory_estimate": [{
            "blas_internal_memory_storage": {"disk": 0.0, "memory": 0.0},
            "electronic_energy_minimisation_requirements": {"disk": 0.0, "memory": 6100.6},
            "force_calculation_requirements": {"disk": 0.0, "memory": 9.8},
            "model_and_support_data": {"disk": 0.0, "memory": 3780.5},
        }]})
    );
}

#[test]
fn parameters() {
    let got = header_of(
        r#"
 ***************************** General Parameters ******************************

 output verbosity                               : normal  (1)
 write checkpoint data to                       : beta-mn.check
 output         length unit                     : A

 ************************** Density Mixing Parameters **************************

 density-mixing scheme                          : Broyden
 max. length of mixing history                  :         20

 ************************* Constrained DFT - deltaSCF **************************

 groundstate checkpoint data in                 : N2-base.check
 deltaSCF method                                : simple
 deltaSCF smearing width                        :     0.0100   eV
 deltaSCSF spin moment in channel 1             :     0.0000
 deltaSCSF spin moment in channel 2             :     0.0000

 ******************************* Developer Code ********************************

 DW_FACTOR:
 Si 0.4668
 :ENDDW_FACTOR
 CALCULATE_XRD_SF:
 0 0 0
 1 1 1
 2 2 0
 3 1 1
 2 2 2
 :ENDCALCULATE_XRD_SF

 *******************************************************************************
        "#,
    );
    assert_eq!(
        got,
        json!({"options": {
            "constrained dft - deltascf": {
                "deltaSCF method": "simple",
                "deltaSCF smearing width": [0.01, "eV"],
                "deltaSCSF spin moment in channel 1": 0.0,
                "deltaSCSF spin moment in channel 2": 0.0,
                "groundstate checkpoint data in": "N2-base.check",
            },
            "density mixing": {
                "density-mixing scheme": "Broyden",
                "max. length of mixing history": 20,
            },
            "devel_code": {
                "calculate_xrd_sf": {"data": [0, 0, 0, 1, 1, 1, 2, 2, 0, 3, 1, 1, 2, 2, 2]},
                "dw_factor": {"data": ["Si", 0.4668]},
            },
            "general": {
                "output verbosity": "normal (1)",
                "write checkpoint data to": "beta-mn.check",
            },
            "output_units": {"length": "A"},
        }})
    );
}

#[test]
fn continuation() {
    let got = header_of("\nReading continuation data from model file BN.check\n        ");
    assert_eq!(got, json!({"continuation": "BN.check"}));
}

#[test]
fn fixture_header_keys_are_present() {
    let out = parse_castep_bytes(&input("test.castep"), &ParseOptions::default()).unwrap();
    let run = out.data.first().unwrap();
    let v = to_value(&run.header);
    for key in [
        "build_info",
        "time_started",
        "title",
        "options",
        "memory_estimate",
    ] {
        assert!(v.get(key).is_some(), "missing {key}");
    }
}
