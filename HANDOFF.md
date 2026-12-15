# Agent Handoff: `castep-outputs` (Rust + WASM Port)

This document is the authoritative specification for porting the Python [`castep_outputs`](https://github.com/oerc0122/castep_outputs) library (local reference copy at `/Users/jks/coding/castep_outputs`) to Rust with first-class WebAssembly (JS/TS) interoperability.

Read **every section** before writing code. Do not deviate from the architectural decisions below.

---

## 1. Non-Negotiable Rules

1. **DO NOT push anything to GitHub or publish to npm or crates.io.** All work stays strictly local in `/Users/jks/coding/castep-outputs-rs`.
2. **License & Attribution (Mandatory)**:
   - This project is a derivative port of `castep_outputs` by **Jacob Wilkins**, licensed under **BSD-3-Clause**.
   - `LICENSE` MUST be BSD-3-Clause and MUST preserve `Copyright (c) 2023, Jacob Wilkins` alongside any new copyright notice.
   - `README.md` MUST prominently credit Jacob Wilkins and link to `https://github.com/oerc0122/castep_outputs`.
3. **No `serde_json::Value` as a parser return type.** Every format MUST return strongly-typed Rust structs with `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]` (and `tsify::Tsify` for WASM TypeScript generation).
4. **`snake_case` everywhere.** Rust struct fields, JSON keys, and TypeScript property names MUST all use `snake_case`, matching upstream `castep_outputs` field names (`castep_outputs/utilities/datatypes.py`) wherever possible. Do NOT use `#[serde(rename_all = "camelCase")]`.
5. **No `regex` crate by default.** Write hand-written ASCII line/token parsers (`split_whitespace`, `strip_prefix`, `starts_with`, `split_once`, etc.). CASTEP outputs are fixed-format ASCII Fortran text. Only introduce `regex` (with `default-features = false, features = ["std", "perf"]` — NO Unicode tables) if a specific `.castep` pattern is demonstrably unmaintainable without it.
6. **Never panic on bad, truncated, or weird input.** Real CASTEP files are often truncated mid-run or contain Fortran `********` overflows. Return `ParseOutput<T>` with warnings or `Err(ParseError)`. Never `.unwrap()` or `.expect()` on parsed file content.
7. **Every parser MUST be verified against the vendored upstream golden JSON fixtures** before a phase is considered complete.

---

## 2. Local Environment & Reference Paths

- **Target repo**: `/Users/jks/coding/castep-outputs-rs`
- **Upstream Python reference**: `/Users/jks/coding/castep_outputs`
  - Text parsers: `/Users/jks/coding/castep_outputs/castep_outputs/parsers/`
  - Binary parsers: `/Users/jks/coding/castep_outputs/castep_outputs/bin_parsers/`
  - Type definitions: `/Users/jks/coding/castep_outputs/castep_outputs/utilities/datatypes.py`
  - Regexes & constants: `/Users/jks/coding/castep_outputs/castep_outputs/utilities/castep_res.py`, `constants.py`
  - Lazy MD/geom parser: `/Users/jks/coding/castep_outputs/castep_outputs/tools/md_geom_parser.py`
  - Test inputs & golden JSONs: `/Users/jks/coding/castep_outputs/test/data_files/`
- **Installed toolchain** (verified):
  - `rustc` / `cargo` 1.95.0
  - `wasm-pack` 0.14.0
  - `node` v25.9.0 / `npm`

---

## 3. Cargo Workspace Layout

Create a Cargo workspace at `/Users/jks/coding/castep-outputs-rs`:

```text
castep-outputs-rs/
├── Cargo.toml                         # Workspace root
├── LICENSE                            # BSD-3-Clause (preserving Jacob Wilkins copyright)
├── README.md                          # Usage + clear attribution to Jacob Wilkins
├── HANDOFF.md                         # This file
├── fixtures/                          # Vendored from /Users/jks/coding/castep_outputs/test/data_files/
│   ├── inputs/                        # test.* , pp-md.castep, si8-md.castep, si8-md.md
│   └── golden/                        # *.json golden reference files
├── crates/
│   ├── castep-outputs/                # Pure, IO-agnostic Rust core library
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs                 # Public API + parse_auto() dispatcher
│   │   │   ├── error.rs               # ParseError, Diagnostic, Severity, ParseOutput<T>, ParseOptions
│   │   │   ├── types.rs               # Shared domain types (Complex, AtomIndex, ThreeVector, etc.)
│   │   │   ├── reader.rs              # Line-tracking BufRead wrapper (port of FileWrapper)
│   │   │   ├── format.rs              # FileFormat enum + extension detection
│   │   │   ├── parsers/               # One module per text format
│   │   │   │   └── mod.rs
│   │   │   └── bin_parsers/           # Fortran unformatted binary reader + .cst_esp + .epme_bin
│   │   │       ├── mod.rs
│   │   │       └── fortran.rs
│   │   └── tests/
│   │       ├── common/mod.rs          # Golden JSON normalization adapter + float comparison helpers
│   │       └── ...                    # Per-format oracle + edge-case tests
│   ├── castep-outputs-wasm/           # wasm-bindgen + tsify universal JS/TS package
│   │   ├── Cargo.toml
│   │   ├── src/lib.rs                 # JS-exported functions (parseBands, parseCell, ..., parseAuto)
│   │   ├── js/
│   │   │   └── index.js               # Thin universal ESM wrapper (browser + Web Worker + Node/Bun)
│   │   └── tests/
│   │       └── wasm.test.mjs          # Node built-in `node --test` end-to-end WASM tests
│   └── castep-outputs-cli/            # Lightweight native CLI binary
│       ├── Cargo.toml
│       └── src/main.rs                # `castep-outputs <file>` -> JSON to stdout
```

**Future-proofing**: Keep `crates/castep-outputs` completely free of `wasm-bindgen`, `clap`, or `pyo3` dependencies so `crates/castep-outputs-py` (PyO3) can be added later as a 4th workspace member with zero core changes.

---

## 4. Core Rust API Contract (`crates/castep-outputs`)

### 4.1 Error, Diagnostics & Output Envelope (`src/error.rs`)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub line: Option<usize>,       // 1-based line number when known
    pub severity: Severity,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParseOutput<T> {
    pub data: T,
    pub warnings: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ParseOptions {
    /// If true, any warning is promoted to an Err(ParseError).
    #[serde(default)]
    pub strict: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("parse error at line {line}: {message}")]
    Syntax { line: usize, message: String },

    #[error("unexpected EOF at line {line}: {message}")]
    UnexpectedEof { line: usize, message: String },

    #[error("unsupported file format: {0}")]
    UnsupportedFormat(String),

    #[error("strict mode error at line {line:?}: {message}")]
    StrictDiagnostic { line: Option<usize>, message: String },
}
```

**Resilience rule**:
- Unrecognized optional sections -> skip and emit a `Diagnostic { severity: Severity::Info | Warning, ... }`.
- Truncated trailing block (e.g., job killed mid-SCF or mid-frame) -> keep all completed preceding data, emit a `Warning` with line number, return `Ok(ParseOutput { data, warnings })`.
- Fortran `********` overflow in a numeric field -> emit a `Warning`, store `f64::NAN` (or `None` if field is `Option<f64>` — note: in JSON, `NaN` serializes as `null`, so prefer `Option<f64>` or document carefully).
- Completely wrong file / empty required header / binary corruption -> return `Err(ParseError)`.
- If `options.strict == true` and `!warnings.is_empty()` -> return `Err(ParseError::StrictDiagnostic { ... })`.

### 4.2 Shared Domain Types (`src/types.rs`)

Normalize Python `castep_outputs` types consistently across EVERY parser:

| Python `castep_outputs` (`datatypes.py`) | Rust type | JSON / TypeScript representation |
|---|---|---|
| `ThreeVector = tuple[float, float, float]` | `pub type ThreeVector = [f64; 3];` | `[number, number, number]` |
| `SixVector = tuple[float, ...]` | `pub type SixVector = [f64; 6];` | `[number, number, number, number, number, number]` |
| `ThreeByThreeMatrix` | `pub type ThreeByThreeMatrix = [[f64; 3]; 3];` | `[[number, number, number], ...]` |
| `complex` | `pub struct Complex { pub re: f64, pub im: f64 }` | `{ re: number, im: number }` |
| `ComplexThreeVector` | `pub type ComplexThreeVector = [Complex; 3];` | `[Complex, Complex, Complex]` |
| `AtomIndex = tuple[str, int]` (dict key!) | `pub struct AtomIndex { pub species: String, pub index: usize }` (inside a `Vec<AtomEntry<T>>` or `BTreeMap` — NEVER stringified tuple keys like `"(Si, 1)"`) | `{ species: string, index: number }` |
| `MaybeSequence[T] = Sequence[T] \| T` | Always `Vec<T>` | `T[]` (never `T \| T[]`) |
| `dict[str, Any]` for dynamic key/value blocks (e.g. `.param` options) | `BTreeMap<String, ParamValue>` (deterministic key order!) | `Record<string, ParamValue>` |

Use `BTreeMap` instead of `HashMap` wherever maps are serialized so JSON output is deterministic.

### 4.3 Input Signatures (Every Parser)

Every text parser `<fmt>` MUST expose:
```rust
pub fn parse_<fmt>_reader<R: BufRead>(
    reader: R,
    options: &ParseOptions,
) -> Result<ParseOutput<FmtData>, ParseError>;

pub fn parse_<fmt>_str(
    input: &str,
    options: &ParseOptions,
) -> Result<ParseOutput<FmtData>, ParseError> {
    parse_<fmt>_reader(std::io::Cursor::new(input.as_bytes()), options)
}

pub fn parse_<fmt>_bytes(
    input: &[u8],
    options: &ParseOptions,
) -> Result<ParseOutput<FmtData>, ParseError> {
    parse_<fmt>_reader(std::io::Cursor::new(input), options)
}
```

Every binary parser (`.cst_esp`, `.epme_bin`) MUST expose:
```rust
pub fn parse_<fmt>_reader<R: Read>(reader: R, options: &ParseOptions) -> Result<ParseOutput<FmtData>, ParseError>;
pub fn parse_<fmt>_bytes(input: &[u8], options: &ParseOptions) -> Result<ParseOutput<FmtData>, ParseError>;
```

**Special large-file APIs**:
1. **Lazy `.md` / `.geom` frame iterator**:
   ```rust
   pub struct MdGeomIter<R: BufRead> { ... }
   impl<R: BufRead> Iterator for MdGeomIter<R> {
       type Item = Result<MdGeomFrame, ParseError>;
   }
   ```
   `parse_md_geom_reader` simply collects from `MdGeomIter` while accumulating warnings.
2. **Volumetric grid parsers** (`.den_fmt`, `.pot_fmt`, `.elf_fmt`, `.chdiff_fmt`):
   Store grid values in flat `Vec<f64>` (row-major `[nx * ny * nz]`) alongside `grid: [usize; 3]`, NOT nested 3D `Vec<Vec<Vec<f64>>>`. In WASM, expose the grid array as a JS `Float64Array` (not `number[]`).

### 4.4 `LineReader<R: BufRead>` (`src/reader.rs`)

Implement a small reusable line reader (equivalent to Python's `FileWrapper`) that:
- Tracks 1-based `line_number: usize`.
- Supports `next_line() -> Result<Option<&str>, ParseError>` (reusing a single internal `String` buffer to avoid per-line heap allocations!).
- Supports single-line `peek_line()` / `unread()` (needed when a section ends on the header line of the next section).
- Trims trailing `\r\n` / `\n` cleanly so Windows CRLF files never break parsing.
- Accumulates `warnings: Vec<Diagnostic>` with `reader.warn(msg)` automatically stamping the current line number.

### 4.5 Auto-Dispatch (`src/format.rs` & `src/lib.rs`)

- `FileFormat` enum covering all 23 formats.
- `FileFormat::from_filename(name: &str) -> Option<FileFormat>` (case-insensitive extension matching, including compound/underscored extensions like `.phonon_dos`, `.den_fmt`, `.xrd_sf`, `.epme_bin`, `.cst_esp`).
- `ParsedFile` tagged enum (`#[serde(tag = "format", content = "data", rename_all = "snake_case")]`).
- `parse_auto_bytes(filename: &str, input: &[u8], options: &ParseOptions) -> Result<ParseOutput<ParsedFile>, ParseError>`.

---

## 5. WASM & Universal JS/TS Contract (`crates/castep-outputs-wasm`)

### 5.1 Build Target & Tooling

- Use `wasm-bindgen`, `serde-wasm-bindgen`, `tsify-next` (or `tsify`), and `js-sys` (for `Uint8Array` / `Float64Array`).
- Compile with:
  ```bash
  wasm-pack build crates/castep-outputs-wasm --target web --out-dir pkg --release
  ```
- **Do NOT use `--target bundler`**. `--target web` works in browsers, Web Workers, Vite, Next.js, Node.js, Bun, and Deno without requiring bundler plugins.
- In `Cargo.toml` release profile for WASM, set `opt-level = "s"` (or `"z"`), `lto = true`, `codegen-units = 1` to keep the `.wasm` binary small.

### 5.2 Universal ESM Entrypoint (`crates/castep-outputs-wasm/js/index.js`)

Wrap the `wasm-pack` generated `pkg/castep_outputs_wasm.js` so `await init()` works seamlessly in BOTH browser and Node/Bun:
- If the caller passes explicit `wasmInput` (URL, `Response`, `BufferSource`, `WebAssembly.Module`), forward it to `wasmInit(wasmInput)`.
- Otherwise, if running in Node (`typeof process !== "undefined" && process.versions?.node`), read the sibling `.wasm` file using `fs/promises` + `new URL("./castep_outputs_wasm_bg.wasm", import.meta.url)` and pass the bytes to `wasmInit`.
- Otherwise (browser / Web Worker / Deno), call `wasmInit()` which uses `fetch(new URL(..., import.meta.url))`.
- Make `init()` idempotent (cache the init promise so calling `await init()` multiple times is a no-op).
- Re-export all functions and TypeScript types (`index.d.ts`).

### 5.3 JS/TS Exported Functions

- Accept either `string | Uint8Array` as input (prefer `Uint8Array` internally to avoid UTF-16→UTF-8 copying on large files; if `string`, encode or pass `&str`).
- Export per-format functions:
  - `parseBands(input, options?)`
  - `parseCastep(input, options?)` (supports `filters` in `options`)
  - `parseCell(input, options?)`
  - `parseParam(input, options?)`
  - `parseMdGeom(input, options?)` (and `MdGeomReader` class for lazy frame-by-frame iteration)
  - `parsePhonon(input, options?)`
  - `parsePhononDos(input, options?)`
  - `parseErr(input, options?)`
  - ...all 23 formats
  - `parseAuto(filename, input, options?)`
- Every function returns `{ data, warnings }` with full generated TypeScript types and `snake_case` fields.
- Volumetric grid parsers (`parseDenFmt`, `parsePotFmt`, `parseElfFmt`, `parseChdiffFmt`) return `Float64Array` for dense grid data.

---

## 6. Complete 23-Format Inventory & Phased Build Plan

Build and verify **one phase at a time**. Do not start Phase N+1 until all tests, clippy checks, and WASM tests for Phase N pass.

### Phase 0: Workspace Scaffold & Fixtures
1. Initialize git repo locally (`git init` — DO NOT add a remote or push).
2. Create root `Cargo.toml`, `LICENSE` (BSD-3-Clause with Jacob Wilkins copyright), `README.md` (with attribution).
3. Vendor test files from `/Users/jks/coding/castep_outputs/test/data_files/` into `fixtures/inputs/` and `fixtures/golden/`.
4. Implement `crates/castep-outputs/src/{error.rs, types.rs, reader.rs, format.rs}`.
5. Set up `crates/castep-outputs-wasm` + `js/index.js` + `tests/wasm.test.mjs` and verify `wasm-pack build` + `node --test` work end-to-end (even with a single stub/first parser).
6. Set up `crates/castep-outputs-cli` (`castep-outputs <file>` -> JSON to stdout).

### Phase 1: Core Text Parsers (7 formats)
Port these first to validate the architecture, golden-JSON diff harness, and lazy iteration:

| Format | Upstream Python file | Fixture input | Golden JSON | Special notes |
|---|---|---|---|---|
| `.err` | `parsers/err_file_parser.py` | `test.err` | `err.json` | Tiny (~42 LOC) — great smoke test for Phase 0→1 |
| `.bands` | `parsers/bands_file_parser.py` | `test.bands` | `bands.json` | K-points, eigenvalues, Fermi energies, spin channels |
| `.cell` | `parsers/cell_param_file_parser.py` | `test.cell` | `cell.json` | `%BLOCK ... %ENDBLOCK` + key-value pairs + comments (`#`, `!`, `;`) |
| `.param` | `parsers/cell_param_file_parser.py` | `test.param` | `param.json` | Shares block/kv infrastructure with `.cell` |
| `.geom` / `.md` | `parsers/md_geom_file_parser.py` + `tools/md_geom_parser.py` | `test.md`, `si8-md.md` | `md.json` | Implement `MdGeomIter<R>` lazy frame iterator + `parse_md_geom_*` |
| `.phonon` | `parsers/phonon_file_parser.py` | `test.phonon` | `phonon.json` | Complex eigenvectors (`ComplexThreeVector`) |
| `.phonon_dos` | `parsers/phonon_dos_file_parser.py` | `test.phonon_dos` | `phonon_dos.json` | Header + frequency/DOS columns |

### Phase 2: The `.castep` Parser (1 format, ~2,780 LOC upstream)
- **Upstream**: `parsers/castep_file_parser.py`
- **Fixtures**: `test.castep` (`castep.json`), `pp-md.castep` (`pp-md.json`), `si8-md.castep` (`si8-md.json`).
- **Structure**: Split into clean submodules under `crates/castep-outputs/src/parsers/castep/`:
  - `mod.rs` (top-level run loop, multi-run support, `CastepFilters` bitflags: `CELL`, `PARAMETERS`, `POSITION`, `PSPOT`, `SPECIES_PROPS`, `SYMMETRIES`, `SYS_INFO`, plus presets `LOW`, `MEDIUM`, `HIGH`, `FULL`, `TESTING`)
  - `header.rs` (build info, time started, warnings, memory estimates, title, options)
  - `cell.rs` (unit cell, positions, species properties, pseudopotentials, initial spins, k-points, symmetries, constraints)
  - `scf.rs` (SCF cycles, energies, Fermi energy, dipole, timing)
  - `geom_md.rs` (BFGS/LBFGS/MD steps, forces, stresses, enthalpy, volume)
  - `properties.rs` (Mulliken/Hirshfeld populations, bond populations, elastic, phonons, NMR/magres, optics, TDDFT, Raman, E-field, Born charges, etc.)
- Implement and test section-by-section against all 3 `.castep` fixtures (`test.castep`, `pp-md.castep`, `si8-md.castep`) + `Filters` tests matching `test/test_filters.py`.

### Phase 3: Remaining Text, Volumetric Grid & Fortran Binary Parsers (14 formats)

**3a. Small text parsers (8 formats)**:
| Format | Upstream Python file | Fixture input | Golden JSON |
|---|---|---|---|
| `.magres` | `parsers/magres_file_parser.py` | `test.magres` | `magres.json` |
| `.elastic` | `parsers/elastic_file_parser.py` | `test.elastic` | `elastic.json` |
| `.efield` | `parsers/efield_file_parser.py` | `test.efield` | `efield.json` |
| `.tddft` | `parsers/tddft_file_parser.py` | `test.tddft` | `tddft.json` |
| `.ts` | `parsers/ts_file_parser.py` | `test.ts` | `ts.json` |
| `.hug` | `parsers/hug_file_parser.py` | `test.hug` | `hug.json` (if missing, generate once via Python `castep_outputs`) |
| `.xrd_sf` | `parsers/xrd_sf_file_parser.py` | `test.xrd_sf` | `xrd_sf.json` |
| `.epme` | `parsers/epme_file_parser.py` | `test.epme` | `epme.json` |

**3b. Volumetric grid parsers (4 formats — shared implementation)**:
| Format | Upstream Python file | Fixture input | Golden JSON |
|---|---|---|---|
| `.den_fmt` | `parsers/parse_fmt_files.py` | `test.den_fmt` | `den_fmt.json` |
| `.pot_fmt` | `parsers/parse_fmt_files.py` | `test.pot_fmt` | `pot_fmt.json` |
| `.elf_fmt` | `parsers/parse_fmt_files.py` | `test.elf_fmt` | `elf_fmt.json` |
| `.chdiff_fmt` | `parsers/parse_fmt_files.py` | `test.chdiff_fmt` | `chdiff_fmt.json` |

Remember: store grid data as flat `Vec<f64>` in Rust and expose as `Float64Array` in WASM!

**3c. Fortran unformatted binary parsers (2 formats)**:
- Implement `crates/castep-outputs/src/bin_parsers/fortran.rs` (port of `bin_parsers/fortran_bin_parser.py`: 4-byte/8-byte record markers, big/little endian detection, typed record reads).
- `.cst_esp` (`bin_parsers/cst_esp_file_parser.py`, fixture `test.cst_esp` / `cst_esp.json`)
- `.epme_bin` (`bin_parsers/epme_bin_parser.py`, fixture `test.epme_bin` / `epme_bin.json`)

---

## 7. Testing & Verification Protocol

### 7.1 Golden JSON Oracle Tests
Because our Rust schema intentionally normalizes Python-isms (`MaybeSequence`, tuple keys, `complex`), write a **test-only normalization helper** in `crates/castep-outputs/tests/common/mod.rs` that:
1. Loads the vendored Python golden JSON from `fixtures/golden/<fmt>.json`.
2. Normalizes known intentional schema differences (e.g., wrapping singletons into 1-element arrays, converting `"(Si, 1)"` tuple-key maps to sorted `{ species, index, ... }` lists, converting complex strings/arrays to `{ re, im }`).
3. Compares the Rust parser's `serde_json::to_value(&output.data)` against the normalized golden JSON using floating-point tolerance (`abs_diff <= 1e-10 || rel_diff <= 1e-9`).

### 7.2 Required Edge-Case Tests (Every Parser)
For every parser, test at least:
1. **Golden fixture parity** (and `output.warnings.is_empty()` on clean fixtures).
2. **Truncated input** (slice fixture at 25%, 50%, 90% of bytes) -> MUST NOT panic; either returns partial `Ok(ParseOutput)` with warnings or clean `Err(ParseError)`.
3. **CRLF line endings** (`\r\n` instead of `\n`) -> identical parsed `data`.
4. **Strict mode** (`ParseOptions { strict: true }`) -> promotes warnings to `Err(ParseError::StrictDiagnostic)`.

### 7.3 Commands That MUST Pass After Every Phase
```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
wasm-pack build crates/castep-outputs-wasm --target web --out-dir pkg --release
node --test crates/castep-outputs-wasm/tests/wasm.test.mjs
```
Also check the `.wasm` size after building (`ls -lh crates/castep-outputs-wasm/pkg/*.wasm`) to make sure bundle size stays lean.

---

## 8. Common Pitfalls (Do NOT Make These Mistakes)

- **Do NOT use `HashMap` in serialized output structs** — use `BTreeMap` for deterministic JSON key order.
- **Do NOT port Python's `MaybeSequence` (`T | Vec<T>`)** — always use `Vec<T>`.
- **Do NOT serialize `AtomIndex` as a stringified Python tuple key** like `"(Si, 1)"` — use typed structs (`{ species, index, ... }`).
- **Do NOT allocate a new `String` per line** in `LineReader` — reuse a buffer with `BufRead::read_line`.
- **Do NOT pass `number[]` for volumetric grids in WASM** — return `Float64Array`.
- **Do NOT use `wasm-pack --target bundler`** — use `--target web` + the universal `js/index.js` wrapper.
- **Do NOT forget `test.hug`** — check if `hug.json` exists in `fixtures/golden/`; if not, run the local Python `castep_outputs` once to generate it.
- **Do NOT push to GitHub, npm, or crates.io.**
