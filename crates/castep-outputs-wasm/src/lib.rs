//! WebAssembly bindings. Every function takes `string | Uint8Array` input plus
//! optional [`ParseOptions`] and returns `{ data, warnings }` (or throws a
//! JS `Error` carrying the `ParseError` message).

use castep_outputs::{parse_auto_bytes, ParseError, ParseOptions, ParseOutput};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// `string | Uint8Array`
    #[wasm_bindgen(typescript_type = "string | Uint8Array")]
    pub type JsInput;
    /// `ParseOptions`
    #[wasm_bindgen(typescript_type = "ParseOptions")]
    pub type JsOptions;
}

/// Raw bytes of a JS `string | Uint8Array` input.
enum Input {
    Text(String),
    Bytes(Vec<u8>),
}

impl Input {
    fn from_js(v: &JsInput) -> Result<Self, JsError> {
        let v: &JsValue = v.as_ref();
        if let Some(s) = v.as_string() {
            return Ok(Input::Text(s));
        }
        if v.is_instance_of::<js_sys::Uint8Array>() {
            return Ok(Input::Bytes(js_sys::Uint8Array::new(v).to_vec()));
        }
        Err(JsError::new("input must be a string or Uint8Array"))
    }

    fn as_bytes(&self) -> &[u8] {
        match self {
            Input::Text(s) => s.as_bytes(),
            Input::Bytes(b) => b,
        }
    }
}

fn options_from_js(v: Option<JsOptions>) -> Result<ParseOptions, JsError> {
    match v {
        None => Ok(ParseOptions::default()),
        Some(v) => {
            let v: JsValue = v.into();
            if v.is_undefined() || v.is_null() {
                return Ok(ParseOptions::default());
            }
            serde_wasm_bindgen::from_value(v)
                .map_err(|e| JsError::new(&format!("invalid options: {e}")))
        }
    }
}

fn to_js<T: Serialize>(out: Result<ParseOutput<T>, ParseError>) -> Result<JsValue, JsError> {
    let out = out.map_err(|e| JsError::new(&e.to_string()))?;
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    out.serialize(&ser)
        .map_err(|e| JsError::new(&format!("serialisation failed: {e}")))
}

/// Define a `parseXxx(input, options?)` export for a byte-slice parser.
macro_rules! text_export {
    ($js:literal, $rust:ident, $core:path, $ty:literal) => {
        #[wasm_bindgen(js_name = $js, unchecked_return_type = $ty)]
        pub fn $rust(input: JsInput, options: Option<JsOptions>) -> Result<JsValue, JsError> {
            let input = Input::from_js(&input)?;
            let options = options_from_js(options)?;
            to_js($core(input.as_bytes(), &options))
        }
    };
}

text_export!(
    "parseErr",
    parse_err,
    castep_outputs::parsers::err::parse_err_bytes,
    "ParseOutput<ErrData>"
);

/// Parse a file, choosing the format from `filename`'s extension.
#[wasm_bindgen(
    js_name = "parseAuto",
    unchecked_return_type = "ParseOutput<ParsedFile>"
)]
pub fn parse_auto(
    filename: &str,
    input: JsInput,
    options: Option<JsOptions>,
) -> Result<JsValue, JsError> {
    let input = Input::from_js(&input)?;
    let options = options_from_js(options)?;
    to_js(parse_auto_bytes(filename, input.as_bytes(), &options))
}
