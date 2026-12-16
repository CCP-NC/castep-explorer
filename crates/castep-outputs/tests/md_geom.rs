mod common;

use std::cell::Cell;
use std::io::{BufReader, Read};

use castep_outputs::parsers::md_geom::{parse_md_geom_bytes, parse_md_geom_reader, MdGeomIter};
use castep_outputs::{ParseError, ParseOptions, Severity};
use common::*;
use serde_json::Value;

const HEADER: &str = "BEGIN header\n\n  Fakest file ever.\n\nEND header\n\n";
const FAKE_DATA: &str = "                  0.0000000000000000E+000
                 -3.1438056609022318E+001   -3.1376043990507860E+001    2.5277616819407205E-002  <-- E
                  2.1064680682839339E-003                                                        <-- T
                  1.4675541909861883E-004                                                        <-- P
                  1.0261212863294524E+001    0.0000000000000000E+000    0.0000000000000000E+000  <-- h
                  0.0000000000000000E+000    1.0261212863294524E+001    0.0000000000000000E+000  <-- h
                  0.0000000000000000E+000    0.0000000000000000E+000    1.0261212863294524E+001  <-- h
                  0.0000000000000000E+000    0.0000000000000000E+000    0.0000000000000000E+000  <-- hv
                  0.0000000000000000E+000    0.0000000000000000E+000    0.0000000000000000E+000  <-- hv
                  0.0000000000000000E+000    0.0000000000000000E+000    0.0000000000000000E+000  <-- hv
                  5.3947667434339923E-005    3.5567533768348789E-005    8.1607367238056459E-005  <-- S
                  3.5567533768348789E-005   -2.2263123614334223E-004    1.5275407397741958E-004  <-- S
                  8.1607367238056459E-005    1.5275407397741958E-004   -2.7158268858685418E-004  <-- S
Si              1    0.0000000000000000E+000    0.0000000000000000E+000    0.0000000000000000E+000  <-- R
Si              2    0.0000000000000000E+000    5.1306064316472622E+000    5.2845246245966804E+000  <-- R
Si              1    1.6461326428344710E-004    4.5089543337825654E-005    1.2682182569746878E-004  <-- V
Si              2    8.4803099578915976E-005    1.4834634371448861E-004    3.0659125052563604E-004  <-- V
Si              1   -4.7485150541330739E-003   -6.4256923548756568E-003    6.2722754436370046E-003  <-- F
Si              2    7.3746443515239476E-003    6.2703809926870444E-003   -1.9171200407951994E-002  <-- F

";

fn opts() -> ParseOptions {
    ParseOptions::default()
}

/// Map the Python golden onto the Rust schema: single-value tags come out of
/// their extra lists, short tag aliases are dropped, and the atom-keyed `ions`
/// dict becomes a list of `{species, index, position, velocity, force}`.
fn adapt(golden: &mut Value) {
    let Value::Array(frames) = golden else {
        panic!("md golden must be a list of frames");
    };
    for frame in frames {
        for key in ["energy", "temperature", "pressure"] {
            at_key(frame, key, unwrap_singletons);
        }
        at_key(frame, "ions", |ions| {
            atom_map_to_list(ions, None);
            each(ions, |ion| drop_keys(ion, &["R", "V", "F"]));
        });
        drop_keys(frame, &["E", "T", "P", "h", "hv", "S"]);
    }
}

fn unwrap_singletons(v: &mut Value) {
    while let Value::Array(items) = v {
        if items.len() != 1 {
            break;
        }
        *v = items.remove(0);
    }
}

#[test]
fn golden_parity() {
    let out = parse_md_geom_bytes(&input("test.md"), &opts()).unwrap();
    assert_no_warnings(&out);
    let mut expected = golden("md");
    adapt(&mut expected);
    assert_close(&to_value(&out.data), &expected);
}

#[test]
fn edge_cases() {
    check_edge_cases("test.md", true, parse_md_geom_bytes);
}

#[test]
fn si8_has_three_frames_of_eight_ions() {
    let out = parse_md_geom_bytes(&input("si8-md.md"), &opts()).unwrap();
    assert_no_warnings(&out);
    assert_eq!(out.data.len(), 3);
    for frame in &out.data {
        assert_eq!(frame.ions.len(), 8);
        assert!(frame
            .ions
            .iter()
            .all(|i| i.position.is_some() && i.velocity.is_some() && i.force.is_some()));
        assert!(frame.lattice_vectors.is_some());
        assert!(frame.time.is_some());
    }
}

#[test]
fn header_is_exposed_by_iterator() {
    let bytes = input("si8-md.md");
    let iter = MdGeomIter::new(&bytes[..]).unwrap();
    assert_eq!(iter.header(), Some(""));
    let iter = MdGeomIter::new(HEADER.as_bytes()).unwrap();
    assert_eq!(iter.header(), Some("Fakest file ever."));
}

#[test]
fn iterator_is_lazy() {
    struct Counting<'a> {
        inner: &'a [u8],
        count: &'a Cell<usize>,
    }
    impl Read for Counting<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.inner.read(buf)?;
            self.count.set(self.count.get() + n);
            Ok(n)
        }
    }
    let bytes = input("si8-md.md");
    let count = Cell::new(0);
    let reader = BufReader::with_capacity(
        256,
        Counting {
            inner: &bytes,
            count: &count,
        },
    );
    let mut iter = MdGeomIter::new(reader).unwrap();
    let first = iter.next().unwrap().unwrap();
    assert_eq!(first.ions.len(), 8);
    assert!(count.get() < bytes.len() / 2, "read {} bytes", count.get());
    assert_eq!(iter.by_ref().count(), 2);
    assert_eq!(count.get(), bytes.len());
    assert!(iter.next().is_none());
}

#[test]
fn iterator_fuses_after_end() {
    let mut iter = MdGeomIter::new(FAKE_DATA.as_bytes()).unwrap();
    assert!(iter.next().unwrap().is_ok());
    assert!(iter.next().is_none());
    assert!(iter.next().is_none());
}

#[test]
fn header_is_optional_and_warns() {
    let out = parse_md_geom_bytes(FAKE_DATA.as_bytes(), &opts()).unwrap();
    assert_eq!(out.data.len(), 1);
    assert_eq!(out.warnings.len(), 1);
    assert!(out.warnings[0].message.contains("missing header"));
    assert_eq!(out.warnings[0].severity, Severity::Warning);
    assert!(parse_md_geom_bytes(FAKE_DATA.as_bytes(), &strict()).is_err());
}

#[test]
fn header_variants_give_same_frames() {
    let full = format!("{HEADER}{FAKE_DATA}");
    let no_blank = format!("BEGIN header\n\n  Fakest file ever.\n\nEND header\n{FAKE_DATA}");
    let a = parse_md_geom_bytes(full.as_bytes(), &opts()).unwrap();
    let b = parse_md_geom_bytes(no_blank.as_bytes(), &opts()).unwrap();
    assert_no_warnings(&a);
    assert_no_warnings(&b);
    assert_eq!(a.data, b.data);
    let frame = &a.data[0];
    assert_eq!(frame.time, Some(0.0));
    assert_eq!(frame.energy.as_ref().map(Vec::len), Some(3));
    assert_eq!(frame.temperature, Some(0.002106468068283934));
    assert_eq!(frame.ions[1].species, "Si");
    assert_eq!(frame.ions[1].index, 2);
    assert_eq!(
        frame.ions[1].position,
        Some([0.0, 5.130606431647262, 5.28452462459668])
    );
}

#[test]
fn empty_file_is_an_error() {
    let err = parse_md_geom_bytes(b"", &opts()).unwrap_err();
    assert!(
        matches!(&err, ParseError::Syntax { message, .. } if message.contains("Invalid or empty md/geom file")),
        "{err:?}"
    );
}

#[test]
fn unclosed_header_is_unexpected_eof() {
    let text = HEADER.replace("END header", "") + FAKE_DATA;
    let err = parse_md_geom_bytes(text.as_bytes(), &opts()).unwrap_err();
    assert!(matches!(err, ParseError::UnexpectedEof { .. }), "{err:?}");
}

#[test]
fn truncated_frame_is_kept_with_warning() {
    let bytes = input("test.md");
    let text = String::from_utf8(bytes).unwrap();
    let cut = text
        .match_indices('\n')
        .nth(49)
        .map(|(i, _)| i + 1)
        .unwrap();
    let out = parse_md_geom_bytes(&text.as_bytes()[..cut], &opts()).unwrap();
    assert_eq!(out.data.len(), 2);
    assert!(out.data[1].ions.len() < 8);
    assert!(out.warnings.iter().any(|w| w.message.contains("truncated")));
}

#[test]
fn overflow_field_is_skipped_with_warning() {
    let text = String::from_utf8(input("test.md")).unwrap();
    let text = text.replacen("-3.1438056609022318E+001", "***************", 1);
    let out = parse_md_geom_bytes(text.as_bytes(), &opts()).unwrap();
    assert_eq!(out.data.len(), 2);
    assert_eq!(out.data[0].energy, None);
    assert_eq!(out.data[0].temperature, Some(0.002106468068283934));
    assert!(!out.warnings.is_empty());
    assert!(parse_md_geom_reader(text.as_bytes(), &strict()).is_err());
}

#[test]
fn geom_convergence_flags_c_tag() {
    let text = "\
 BEGIN header
 END header

       0 F F F F                                                      <-- c
  -1.0000000000000000E+01  -1.0000000000000000E+01                    <-- E
   1.0000000000000000E+01   0.0000000000000000E+00   0.0000000000000000E+00 <-- h
   0.0000000000000000E+00   1.0000000000000000E+01   0.0000000000000000E+00 <-- h
   0.0000000000000000E+00   0.0000000000000000E+00   1.0000000000000000E+01 <-- h
 Si         1   0.0000000000000000E+00   0.0000000000000000E+00   0.0000000000000000E+00 <-- R
 Si         1   1.0000000000000000E-02   0.0000000000000000E+00   0.0000000000000000E+00 <-- F

       1 T T F T                                                      <-- c
  -1.0100000000000000E+01  -1.0100000000000000E+01                    <-- E
   1.0000000000000000E+01   0.0000000000000000E+00   0.0000000000000000E+00 <-- h
   0.0000000000000000E+00   1.0000000000000000E+01   0.0000000000000000E+00 <-- h
   0.0000000000000000E+00   0.0000000000000000E+00   1.0000000000000000E+01 <-- h
 Si         1   1.0000000000000000E-02   0.0000000000000000E+00   0.0000000000000000E+00 <-- R
 Si         1   0.0000000000000000E+00   0.0000000000000000E+00   0.0000000000000000E+00 <-- F

";
    let out = parse_md_geom_bytes(text.as_bytes(), &strict()).unwrap();
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    assert_eq!(out.data.len(), 2);
    assert_eq!(out.data[0].time, Some(0.0));
    assert_eq!(
        out.data[0].converged,
        Some(vec![false, false, false, false])
    );
    assert_eq!(out.data[1].time, Some(1.0));
    assert_eq!(out.data[1].converged, Some(vec![true, true, false, true]));
}
