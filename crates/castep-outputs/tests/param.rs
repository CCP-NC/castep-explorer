mod common;

use castep_outputs::parsers::cell_param::{
    parse_param_bytes, parse_param_str, DevelEntry, ParamValue,
};
use castep_outputs::ParseOptions;
use common::*;
use serde_json::{json, Value};

/// Upstream returns a list with one dict per file; `[v, "unit"]` pairs become
/// `{value, unit}` quantities.
fn adapt(golden: &Value) -> Value {
    let mut v = golden
        .as_array()
        .and_then(|a| a.first())
        .cloned()
        .expect("golden list with one run");
    if let Value::Object(map) = &mut v {
        for val in map.values_mut() {
            let quantity = match val {
                Value::Array(a) if a.len() == 2 && a[1].is_string() => {
                    Some(json!({ "value": a[0].clone(), "unit": a[1].clone() }))
                }
                _ => None,
            };
            if let Some(q) = quantity {
                *val = q;
            }
        }
    }
    v
}

#[test]
fn golden_parity() {
    let out = parse_param_bytes(&input("test.param"), &ParseOptions::default()).unwrap();
    assert_no_warnings(&out);
    assert_close(&to_value(&out.data), &adapt(&golden("param")));
}

#[test]
fn edge_cases() {
    check_edge_cases("test.param", true, parse_param_bytes);
}

#[test]
fn value_typing() {
    let src = "a : 7\nb = 0.5\nc 1e-3 eV\nd : T\ne : 2 2 2\nf : Hello world\n";
    let out = parse_param_str(src, &strict()).unwrap();
    let p = &out.data.params;
    assert_eq!(p["a"], ParamValue::Int(7));
    assert_eq!(p["b"], ParamValue::Float(0.5));
    assert!(matches!(&p["c"], ParamValue::Quantity(q) if q.unit == "eV"));
    assert_eq!(p["d"], ParamValue::Bool(true));
    assert_eq!(
        p["e"],
        ParamValue::List(vec![
            ParamValue::Int(2),
            ParamValue::Int(2),
            ParamValue::Int(2)
        ])
    );
    assert_eq!(p["f"], ParamValue::Str("Hello world".into()));
}

#[test]
fn devel_code_sub_block_and_bare_words() {
    let src = "%block devel_code\nPP: a=1 b=x extra :endPP\nflag\nnumber=3\n%endblock devel_code\n";
    let out = parse_param_str(src, &strict()).unwrap();
    let devel = out.data.devel_code.expect("devel_code");
    let DevelEntry::Block(pp) = &devel["pp"] else {
        panic!("expected block, got {:?}", devel["pp"]);
    };
    assert_eq!(pp["a"], ParamValue::Int(1));
    assert_eq!(pp["b"], ParamValue::Str("x".into()));
    assert_eq!(
        pp["data"],
        ParamValue::List(vec![ParamValue::Str("extra".into())])
    );
    assert_eq!(devel["flag"], DevelEntry::Absent);
    assert_eq!(devel["number"], DevelEntry::Value(ParamValue::Int(3)));
}

#[test]
fn unknown_key_text_is_a_warning() {
    let out = parse_param_str(
        "task : singlepoint\n5 is not a key\n",
        &ParseOptions::default(),
    )
    .unwrap();
    assert_eq!(out.warnings.len(), 1);
    assert!(parse_param_str("task : singlepoint\n5 is not a key\n", &strict()).is_err());
}
