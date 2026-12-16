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
text_export!(
    "parseBands",
    parse_bands,
    castep_outputs::parsers::bands::parse_bands_bytes,
    "ParseOutput<BandsData>"
);
text_export!(
    "parseCastep",
    parse_castep,
    castep_outputs::parsers::castep::parse_castep_bytes,
    "ParseOutput<CastepRun[]>"
);
text_export!(
    "parseCell",
    parse_cell,
    castep_outputs::parsers::cell_param::parse_cell_bytes,
    "ParseOutput<CellData>"
);
text_export!(
    "parseParam",
    parse_param,
    castep_outputs::parsers::cell_param::parse_param_bytes,
    "ParseOutput<ParamData>"
);
text_export!(
    "parseMdGeom",
    parse_md_geom,
    castep_outputs::parsers::md_geom::parse_md_geom_bytes,
    "ParseOutput<MdGeomFrame[]>"
);
text_export!(
    "parsePhonon",
    parse_phonon,
    castep_outputs::parsers::phonon::parse_phonon_bytes,
    "ParseOutput<PhononData>"
);
text_export!(
    "parsePhononDos",
    parse_phonon_dos,
    castep_outputs::parsers::phonon_dos::parse_phonon_dos_bytes,
    "ParseOutput<PhononDosData>"
);

text_export!(
    "parseMagres",
    parse_magres,
    castep_outputs::parsers::magres::parse_magres_bytes,
    "ParseOutput<MagresData>"
);
text_export!(
    "parseElastic",
    parse_elastic,
    castep_outputs::parsers::elastic::parse_elastic_bytes,
    "ParseOutput<ElasticData>"
);
text_export!(
    "parseEfield",
    parse_efield,
    castep_outputs::parsers::efield::parse_efield_bytes,
    "ParseOutput<EfieldData>"
);
text_export!(
    "parseTddft",
    parse_tddft,
    castep_outputs::parsers::tddft::parse_tddft_bytes,
    "ParseOutput<TddftData>"
);
text_export!(
    "parseTs",
    parse_ts,
    castep_outputs::parsers::ts::parse_ts_bytes,
    "ParseOutput<TsData>"
);
text_export!(
    "parseHug",
    parse_hug,
    castep_outputs::parsers::hug::parse_hug_bytes,
    "ParseOutput<HugData>"
);
text_export!(
    "parseXrdSf",
    parse_xrd_sf,
    castep_outputs::parsers::xrd_sf::parse_xrd_sf_bytes,
    "ParseOutput<XrdSfData>"
);
text_export!(
    "parseEpme",
    parse_epme,
    castep_outputs::parsers::epme::parse_epme_bytes,
    "ParseOutput<EpmeData>"
);
text_export!(
    "parseCstEsp",
    parse_cst_esp,
    castep_outputs::bin_parsers::cst_esp::parse_cst_esp_bytes,
    "ParseOutput<CstEspData>"
);
text_export!(
    "parseEpmeBin",
    parse_epme_bin,
    castep_outputs::bin_parsers::epme_bin::parse_epme_bin_bytes,
    "ParseOutput<EpmeBinData>"
);

#[wasm_bindgen(typescript_custom_section)]
const GRID_TS: &'static str = r#"
/** A grid value column; `values` is a flat `Float64Array`, x (first index) fastest. */
export interface GridColumnJs { name: string; values: Float64Array; }
/** Volumetric grid data with dense columns exposed as `Float64Array`. */
export type GridDataJs = Omit<GridData, "columns"> & { columns: GridColumnJs[] };
"#;

/// Serialise grid data with every column's values as a `Float64Array` (no per-element JS objects).
fn grid_to_js(
    out: Result<ParseOutput<castep_outputs::parsers::fmt_grid::GridData>, ParseError>,
) -> Result<JsValue, JsError> {
    let mut out = out.map_err(|e| JsError::new(&e.to_string()))?;
    let columns = std::mem::take(&mut out.data.columns);
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    let value = out
        .serialize(&ser)
        .map_err(|e| JsError::new(&format!("serialisation failed: {e}")))?;
    let set = |target: &JsValue, key: &str, v: &JsValue| {
        js_sys::Reflect::set(target, &JsValue::from_str(key), v)
            .map(|_| ())
            .map_err(|_| JsError::new("failed to build result object"))
    };
    let data = js_sys::Reflect::get(&value, &JsValue::from_str("data"))
        .map_err(|_| JsError::new("failed to build result object"))?;
    set(&data, "columns", &JsValue::from(columns_to_js(&columns)?))?;
    Ok(value)
}

fn columns_to_js(
    columns: &[castep_outputs::parsers::fmt_grid::GridColumn],
) -> Result<js_sys::Array, JsError> {
    let cols = js_sys::Array::new();
    for col in columns {
        let obj = js_sys::Object::new();
        let err = || JsError::new("failed to build result object");
        js_sys::Reflect::set(
            &obj,
            &JsValue::from_str("name"),
            &JsValue::from_str(&col.name),
        )
        .map_err(|_| err())?;
        js_sys::Reflect::set(
            &obj,
            &JsValue::from_str("values"),
            &js_sys::Float64Array::from(col.values.as_slice()),
        )
        .map_err(|_| err())?;
        cols.push(&obj);
    }
    Ok(cols)
}

macro_rules! grid_export {
    ($js:literal, $rust:ident, $core:path) => {
        #[wasm_bindgen(js_name = $js, unchecked_return_type = "ParseOutput<GridDataJs>")]
        pub fn $rust(input: JsInput, options: Option<JsOptions>) -> Result<JsValue, JsError> {
            let input = Input::from_js(&input)?;
            let options = options_from_js(options)?;
            grid_to_js($core(input.as_bytes(), &options))
        }
    };
}

grid_export!(
    "parseDenFmt",
    parse_den_fmt,
    castep_outputs::parsers::fmt_grid::parse_den_fmt_bytes
);
grid_export!(
    "parsePotFmt",
    parse_pot_fmt,
    castep_outputs::parsers::fmt_grid::parse_pot_fmt_bytes
);
grid_export!(
    "parseElfFmt",
    parse_elf_fmt,
    castep_outputs::parsers::fmt_grid::parse_elf_fmt_bytes
);
grid_export!(
    "parseChdiffFmt",
    parse_chdiff_fmt,
    castep_outputs::parsers::fmt_grid::parse_chdiff_fmt_bytes
);

#[wasm_bindgen(typescript_custom_section)]
const PDOS_TS: &'static str = r#"
/** Orbital projection weights with `weights` exposed as a flat `Float64Array`. */
export type PdosBinDataJs = Omit<PdosBinData, "weights"> & { weights: Float64Array };
"#;

fn js_err() -> JsError {
    JsError::new("failed to build result object")
}

fn set_weights(target: &JsValue, weights: &[f64]) -> Result<(), JsError> {
    js_sys::Reflect::set(
        target,
        &JsValue::from_str("weights"),
        &js_sys::Float64Array::from(weights),
    )
    .map(|_| ())
    .map_err(|_| js_err())
}

/// Serialise `.pdos_bin` data with `weights` as a `Float64Array` (no per-element JS numbers).
fn pdos_bin_to_js(
    out: Result<ParseOutput<castep_outputs::bin_parsers::pdos_bin::PdosBinData>, ParseError>,
) -> Result<JsValue, JsError> {
    let mut out = out.map_err(|e| JsError::new(&e.to_string()))?;
    let weights = std::mem::take(&mut out.data.weights);
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    let value = out
        .serialize(&ser)
        .map_err(|e| JsError::new(&format!("serialisation failed: {e}")))?;
    let data = js_sys::Reflect::get(&value, &JsValue::from_str("data")).map_err(|_| js_err())?;
    set_weights(&data, &weights)?;
    Ok(value)
}

#[wasm_bindgen(
    js_name = "parsePdosBin",
    unchecked_return_type = "ParseOutput<PdosBinDataJs>"
)]
pub fn parse_pdos_bin(input: JsInput, options: Option<JsOptions>) -> Result<JsValue, JsError> {
    let input = Input::from_js(&input)?;
    let options = options_from_js(options)?;
    pdos_bin_to_js(castep_outputs::bin_parsers::pdos_bin::parse_pdos_bin_bytes(
        input.as_bytes(),
        &options,
    ))
}

/// Parse a file, choosing the format from `filename`'s extension.
///
/// Volumetric grid formats return their columns as `Float64Array` (see `GridDataJs`), and
/// `.pdos_bin` returns its `weights` as a `Float64Array` (see `PdosBinDataJs`).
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
    let mut out = parse_auto_bytes(filename, input.as_bytes(), &options)
        .map_err(|e| JsError::new(&e.to_string()))?;
    let columns = out.data.grid_mut().map(|g| std::mem::take(&mut g.columns));
    let weights = out
        .data
        .pdos_bin_mut()
        .map(|p| std::mem::take(&mut p.weights));
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    let value = out
        .serialize(&ser)
        .map_err(|e| JsError::new(&format!("serialisation failed: {e}")))?;
    if let Some(columns) = columns {
        let get = |t: &JsValue, k: &str| {
            js_sys::Reflect::get(t, &JsValue::from_str(k))
                .map_err(|_| JsError::new("failed to build result object"))
        };
        let tagged = get(&get(&value, "data")?, "data")?;
        js_sys::Reflect::set(
            &tagged,
            &JsValue::from_str("columns"),
            &JsValue::from(columns_to_js(&columns)?),
        )
        .map_err(|_| JsError::new("failed to build result object"))?;
    }
    if let Some(weights) = weights {
        let get = |t: &JsValue, k: &str| {
            js_sys::Reflect::get(t, &JsValue::from_str(k)).map_err(|_| js_err())
        };
        set_weights(&get(&get(&value, "data")?, "data")?, &weights)?;
    }
    Ok(value)
}

/// Lazy, frame-by-frame reader for `.md` / `.geom` files.
///
/// ```js
/// const reader = new MdGeomReader(bytes);
/// for (const frame of reader) { ... }   // or reader.nextFrame() until undefined
/// ```
#[wasm_bindgen(js_name = "MdGeomReader")]
pub struct MdGeomReader {
    iter: castep_outputs::parsers::md_geom::MdGeomIter<std::io::Cursor<Vec<u8>>>,
}

#[wasm_bindgen(js_class = "MdGeomReader")]
impl MdGeomReader {
    /// Reads the (optional) header; frames are parsed on demand.
    #[wasm_bindgen(constructor)]
    pub fn new(input: JsInput) -> Result<MdGeomReader, JsError> {
        let bytes = match Input::from_js(&input)? {
            Input::Text(s) => s.into_bytes(),
            Input::Bytes(b) => b,
        };
        let iter = castep_outputs::parsers::md_geom::MdGeomIter::new(std::io::Cursor::new(bytes))
            .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(MdGeomReader { iter })
    }

    /// Free-text header of the file, if it had one.
    #[wasm_bindgen(getter)]
    pub fn header(&self) -> Option<String> {
        self.iter.header().map(str::to_owned)
    }

    /// Next frame, or `undefined` once the file is exhausted. Throws on a fatal parse error.
    #[wasm_bindgen(
        js_name = "nextFrame",
        unchecked_return_type = "MdGeomFrame | undefined"
    )]
    pub fn next_frame(&mut self) -> Result<JsValue, JsError> {
        match self.iter.next() {
            None => Ok(JsValue::UNDEFINED),
            Some(Err(e)) => Err(JsError::new(&e.to_string())),
            Some(Ok(frame)) => {
                let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
                frame
                    .serialize(&ser)
                    .map_err(|e| JsError::new(&format!("serialisation failed: {e}")))
            }
        }
    }

    /// Diagnostics gathered so far (drains them).
    #[wasm_bindgen(js_name = "takeWarnings", unchecked_return_type = "Diagnostic[]")]
    pub fn take_warnings(&mut self) -> Result<JsValue, JsError> {
        let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
        self.iter
            .take_warnings()
            .serialize(&ser)
            .map_err(|e| JsError::new(&format!("serialisation failed: {e}")))
    }
}
