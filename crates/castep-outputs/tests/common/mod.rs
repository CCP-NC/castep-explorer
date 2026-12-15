//! Shared test helpers: fixture loading, golden-JSON normalisation and
//! tolerance-aware comparison, plus the generic edge-case battery.
#![allow(dead_code)]

use std::fmt::Debug;
use std::path::PathBuf;

use castep_outputs::{ParseError, ParseOptions, ParseOutput, Severity};
use serde::Serialize;
use serde_json::{json, Map, Value};

pub const ABS_TOL: f64 = 1e-10;
pub const REL_TOL: f64 = 1e-9;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

/// Raw bytes of `fixtures/inputs/<name>`.
pub fn input(name: &str) -> Vec<u8> {
    let p = fixtures_dir().join("inputs").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("reading {}: {e}", p.display()))
}

/// Parsed `fixtures/golden/<name>.json` (insertion order preserved).
pub fn golden(name: &str) -> Value {
    let p = fixtures_dir().join("golden").join(format!("{name}.json"));
    let text =
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("reading {}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parsing {}: {e}", p.display()))
}

// ---------------------------------------------------------------------------
// Golden normalisation helpers (Python-isms -> the Rust schema)
// ---------------------------------------------------------------------------

/// Rename keys of the object at `v` (non-recursive).
pub fn rename_keys(v: &mut Value, renames: &[(&str, &str)]) {
    if let Value::Object(map) = v {
        let old = std::mem::take(map);
        for (k, val) in old {
            let k = renames
                .iter()
                .find(|(from, _)| *from == k)
                .map_or(k, |(_, to)| (*to).to_owned());
            map.insert(k, val);
        }
    }
}

/// Recursively rename keys everywhere EXCEPT below the keys listed in `opaque`
/// (dynamic key/value blocks whose keys are user data, not schema).
pub fn rename_keys_deep(v: &mut Value, renames: &[(&str, &str)], opaque: &[&str]) {
    match v {
        Value::Object(map) => {
            let old = std::mem::take(map);
            for (k, mut val) in old {
                if !opaque.contains(&k.as_str()) {
                    rename_keys_deep(&mut val, renames, opaque);
                }
                let k = renames
                    .iter()
                    .find(|(from, _)| *from == k)
                    .map_or(k, |(_, to)| (*to).to_owned());
                map.insert(k, val);
            }
        }
        Value::Array(a) => a
            .iter_mut()
            .for_each(|x| rename_keys_deep(x, renames, opaque)),
        _ => {}
    }
}

/// Remove keys from the object at `v` (non-recursive).
pub fn drop_keys(v: &mut Value, keys: &[&str]) {
    if let Value::Object(map) = v {
        map.retain(|k, _| !keys.contains(&k.as_str()));
    }
}

/// Remove keys everywhere, recursively.
pub fn drop_keys_deep(v: &mut Value, keys: &[&str]) {
    match v {
        Value::Object(map) => {
            map.retain(|k, _| !keys.contains(&k.as_str()));
            map.values_mut().for_each(|x| drop_keys_deep(x, keys));
        }
        Value::Array(a) => a.iter_mut().for_each(|x| drop_keys_deep(x, keys)),
        _ => {}
    }
}

/// Split Python's JSON-stringified atom key (`"Si_12"`, or `"(Si, 12)"`).
pub fn parse_atom_key(key: &str) -> Option<(String, u64)> {
    let k = key.trim();
    if let Some(inner) = k.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        let (sp, idx) = inner.split_once(',')?;
        return Some((
            sp.trim().trim_matches(['\'', '"']).to_owned(),
            idx.trim().parse().ok()?,
        ));
    }
    let (sp, idx) = k.rsplit_once('_')?;
    Some((sp.to_owned(), idx.parse().ok()?))
}

/// Convert `{"Si_1": X, ...}` into `[{species, index, <X's fields>}, ...]` (X an object)
/// or `[{species, index, <value_key>: X}, ...]` when `value_key` is given.
pub fn atom_map_to_list(v: &mut Value, value_key: Option<&str>) {
    let Value::Object(map) = v else { return };
    let mut out = Vec::with_capacity(map.len());
    for (k, val) in std::mem::take(map) {
        let (species, index) = parse_atom_key(&k).unwrap_or_else(|| panic!("bad atom key {k:?}"));
        let mut entry = Map::new();
        entry.insert("species".into(), json!(species));
        entry.insert("index".into(), json!(index));
        match (value_key, val) {
            (Some(vk), val) => {
                entry.insert(vk.into(), val);
            }
            (None, Value::Object(fields)) => entry.extend(fields),
            (None, other) => panic!("atom_map_to_list needs an object or value_key, got {other}"),
        }
        out.push(Value::Object(entry));
    }
    *v = Value::Array(out);
}

/// Wrap a non-array value into a 1-element array (`MaybeSequence` -> `Vec`).
pub fn wrap_singleton(v: &mut Value) {
    if !v.is_array() {
        *v = Value::Array(vec![v.take()]);
    }
}

/// Apply `f` to the value at `key` of the object `v`, if present.
pub fn at_key(v: &mut Value, key: &str, f: impl FnOnce(&mut Value)) {
    if let Some(x) = v.get_mut(key) {
        f(x);
    }
}

/// Apply `f` to every element of the array at `v`.
pub fn each(v: &mut Value, mut f: impl FnMut(&mut Value)) {
    if let Value::Array(a) = v {
        a.iter_mut().for_each(&mut f);
    }
}

/// Turn a Python complex rendered as `[re, im]` or `"1+2j"` into `{re, im}`.
pub fn complex_to_obj(v: &mut Value) {
    match v {
        Value::Array(a) if a.len() == 2 && a.iter().all(Value::is_number) => {
            *v = json!({ "re": a[0], "im": a[1] });
        }
        Value::String(s) => {
            let t = s.trim().trim_matches(['(', ')']).replace(' ', "");
            let t = t.strip_suffix('j').unwrap_or(&t).to_owned();
            let split = t
                .char_indices()
                .skip(1)
                .filter(|&(i, c)| {
                    (c == '+' || c == '-') && !matches!(t.as_bytes()[i - 1], b'e' | b'E')
                })
                .map(|(i, _)| i)
                .last()
                .unwrap_or_else(|| panic!("bad complex {s:?}"));
            let re: f64 = t[..split].parse().expect("complex re");
            let im: f64 = t[split..].parse().expect("complex im");
            *v = json!({ "re": re, "im": im });
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Comparison
// ---------------------------------------------------------------------------

/// `abs_diff <= 1e-10 || rel_diff <= 1e-9`
pub fn floats_close(a: f64, b: f64) -> bool {
    let d = (a - b).abs();
    d <= ABS_TOL || d <= REL_TOL * a.abs().max(b.abs())
}

fn diff(actual: &Value, expected: &Value, path: &str, out: &mut Vec<String>) {
    if out.len() >= 20 {
        return;
    }
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (
                a.as_f64().unwrap_or(f64::NAN),
                b.as_f64().unwrap_or(f64::NAN),
            );
            if !floats_close(a, b) {
                out.push(format!("{path}: {a} != {b}"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, bv) in b {
                match a.get(k) {
                    Some(av) => diff(av, bv, &format!("{path}.{k}"), out),
                    None => out.push(format!(
                        "{path}.{k}: missing in actual (expected {})",
                        short(bv)
                    )),
                }
            }
            for k in a.keys().filter(|k| !b.contains_key(*k)) {
                out.push(format!("{path}.{k}: unexpected in actual"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!("{path}: length {} != {}", a.len(), b.len()));
            }
            for (i, (av, bv)) in a.iter().zip(b).enumerate() {
                diff(av, bv, &format!("{path}[{i}]"), out);
            }
        }
        (a, b) if a == b => {}
        (a, b) => out.push(format!("{path}: {} != {}", short(a), short(b))),
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 120 {
        format!("{}…", &s[..120])
    } else {
        s
    }
}

/// Compare `actual` to `expected` with float tolerance; panic with up to 20
/// path-qualified differences.
#[track_caller]
pub fn assert_close(actual: &Value, expected: &Value) {
    let mut out = Vec::new();
    diff(actual, expected, "$", &mut out);
    assert!(out.is_empty(), "JSON mismatch:\n  {}", out.join("\n  "));
}

/// Serialise parser output data to a JSON value (the thing compared to goldens).
pub fn to_value<T: Serialize>(data: &T) -> Value {
    serde_json::to_value(data).expect("serialise parser output")
}

// ---------------------------------------------------------------------------
// Edge-case battery (spec section 7.2)
// ---------------------------------------------------------------------------

pub fn crlf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 40);
    for &b in bytes {
        if b == b'\n' {
            out.push(b'\r');
        }
        out.push(b);
    }
    out
}

pub fn strict() -> ParseOptions {
    ParseOptions {
        strict: true,
        ..Default::default()
    }
}

/// Run the generic edge-case checks for a text-format parser:
/// truncation never panics (25/50/90% plus ~100 evenly spaced cuts), CRLF gives
/// identical data, strict mode turns warnings into `StrictDiagnostic`, and
/// empty/garbage input never panics.
///
/// `text` must be false for binary formats (CRLF conversion is skipped).
#[track_caller]
pub fn check_edge_cases<T, F>(fixture: &str, text: bool, parse: F)
where
    T: Serialize + PartialEq + Debug,
    F: Fn(&[u8], &ParseOptions) -> Result<ParseOutput<T>, ParseError>,
{
    let bytes = input(fixture);
    let opts = ParseOptions::default();

    let base = parse(&bytes, &opts).unwrap_or_else(|e| panic!("{fixture} must parse cleanly: {e}"));

    if text {
        let crlf_out = parse(&crlf(&bytes), &opts)
            .unwrap_or_else(|e| panic!("{fixture} with CRLF must parse: {e}"));
        assert_eq!(
            base.data, crlf_out.data,
            "{fixture}: CRLF changed parsed data"
        );
    }

    let mut cuts: Vec<usize> = [25usize, 50, 90]
        .iter()
        .map(|p| bytes.len() * p / 100)
        .collect();
    let step = (bytes.len() / 100).max(1);
    cuts.extend((0..bytes.len()).step_by(step));
    for cut in cuts {
        let slice = &bytes[..cut];
        if let Ok(out) = parse(slice, &opts) {
            if out.warnings.iter().any(|d| d.severity == Severity::Warning) {
                match parse(slice, &strict()) {
                    Err(ParseError::StrictDiagnostic { .. }) => {}
                    other => panic!(
                        "{fixture} cut at {cut}: strict mode should give StrictDiagnostic, got {:?}",
                        other.map(|o| o.warnings)
                    ),
                }
            }
        }
    }

    for junk in [
        &b""[..],
        b"\n\n\n",
        b"\xff\xfe\x00\x01garbage",
        b"*********\n*********\n",
    ] {
        let _ = parse(junk, &opts);
        let _ = parse(junk, &strict());
    }
}

/// Parsing the clean fixture must raise no warnings.
#[track_caller]
pub fn assert_no_warnings<T>(out: &ParseOutput<T>) {
    assert!(
        out.warnings.is_empty(),
        "unexpected warnings: {:#?}",
        out.warnings
    );
}

// ---------------------------------------------------------------------------
// `.castep` helpers: compare only the keys one section module is responsible for
// ---------------------------------------------------------------------------

/// `actual` and `expected` are JSON arrays of runs. For each run and each of `keys`:
/// if `expected` has the key, `actual` must have an equal value (tolerance applied);
/// if `expected` lacks it, `actual` must lack it too. Other keys are ignored, so a
/// section module can be verified before the whole parser is complete.
#[track_caller]
pub fn assert_runs_subset(actual: &Value, expected: &Value, keys: &[&str]) {
    let (Value::Array(a), Value::Array(e)) = (actual, expected) else {
        panic!("both sides must be arrays of runs");
    };
    assert_eq!(a.len(), e.len(), "number of runs differs");
    let mut problems = Vec::new();
    for (i, (ar, er)) in a.iter().zip(e).enumerate() {
        for key in keys {
            match (ar.get(*key), er.get(*key)) {
                (Some(av), Some(ev)) => diff(av, ev, &format!("$[{i}].{key}"), &mut problems),
                (None, None) => {}
                (Some(av), None) if av.is_null() => {}
                (Some(av), None) => {
                    problems.push(format!("$[{i}].{key}: unexpected in actual: {}", short(av)))
                }
                (None, Some(ev)) => problems.push(format!(
                    "$[{i}].{key}: missing in actual (expected {})",
                    short(ev)
                )),
            }
        }
    }
    assert!(
        problems.is_empty(),
        "JSON mismatch:\n  {}",
        problems.join("\n  ")
    );
}
