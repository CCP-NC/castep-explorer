# castep-outputs (Rust + WebAssembly) & CASTEP Explorer

> [!WARNING]
> **Experimental / Vibe-Coded Port:** This repository is an experiment in vibe-coding a Rust/WebAssembly port of `castep_outputs` and a browser-based CASTEP explorer. It has **not** yet undergone full scientific or numerical verification and should be treated as experimental software — **use at your own risk** and verify any results against established tools until proper verification is complete.

Fast, panic-free parsers for [CASTEP](http://www.castep.org) output files, usable from
Rust, the command line, and JavaScript / TypeScript (browser, Web Worker, Node, Bun, Deno)
through WebAssembly.

> ## Attribution
>
> **This project is a derivative port of [`castep_outputs`](https://github.com/oerc0122/castep_outputs)
> by [Jacob Wilkins](https://github.com/oerc0122), distributed under the BSD-3-Clause licence.**
> The file-format knowledge, field names, test inputs and golden reference outputs all come
> from his work. Please cite and star the original:
> <https://github.com/oerc0122/castep_outputs>.
>
> `LICENSE` keeps the original `Copyright (c) 2023, Jacob Wilkins` notice alongside the
> notice for this port.

## Layout

| Crate | Purpose |
|---|---|
| `crates/castep-outputs` | Pure, IO-agnostic Rust core. No `wasm-bindgen`/`clap`/`pyo3` by default. |
| `crates/castep-outputs-wasm` | `wasm-bindgen` + `tsify` bindings and the universal ESM wrapper. |
| `crates/castep-outputs-cli` | `castep-outputs <file>` → JSON on stdout. |
| `explorer` | Experimental web-based CASTEP explorer built with Svelte 5, `matterviz`, and `castep-outputs-wasm`. |

The core crate's optional `tsify` feature (enabled only by the WASM crate) generates TypeScript
definitions for the data types.

## Supported formats (24)

| Extension | JS export | Notes |
|---|---|---|
| `.castep` | `parseCastep` | multi-run; `filters` option (`LOW`/`MEDIUM`/`HIGH`/`FULL`/`TESTING` or e.g. `"CELL \| POSITION"`) |
| `.cell` `.param` | `parseCell` `parseParam` | typed blocks + open key/value map |
| `.geom` `.md` | `parseMdGeom`, `MdGeomReader` | lazy frame iterator (`MdGeomIter` in Rust) |
| `.bands` `.phonon` `.phonon_dos` `.efield` `.tddft` `.ts` `.hug` `.xrd_sf` `.elastic` `.magres` `.epme` `.err` | `parseBands` `parsePhonon` `parsePhononDos` `parseEfield` `parseTddft` `parseTs` `parseHug` `parseXrdSf` `parseElastic` `parseMagres` `parseEpme` `parseErr` | |
| `.den_fmt` `.pot_fmt` `.elf_fmt` `.chdiff_fmt` | `parseDenFmt` `parsePotFmt` `parseElfFmt` `parseChdiffFmt` | flat grids, `Float64Array` in JS |
| `.cst_esp` `.epme_bin` | `parseCstEsp` `parseEpmeBin` | Fortran unformatted binary |
| `.pdos_bin` | `parsePdosBin` | Fortran unformatted binary; flat `weights`, `Float64Array` in JS |
| any | `parseAuto(filename, input)` | dispatch on extension |

Where this port deliberately differs from upstream (schema normalisation, upstream defects not
reproduced) see [`docs/UPSTREAM_DIFFERENCES.md`](docs/UPSTREAM_DIFFERENCES.md). The recipe for
adding or reviewing a parser is in [`docs/PORTING_GUIDE.md`](docs/PORTING_GUIDE.md).

## Design rules

* Every format returns a strongly typed struct inside `ParseOutput<T> { data, warnings }`.
* `snake_case` field names everywhere (Rust, JSON, TypeScript), following upstream names.
* Hand-written ASCII parsers; no regex engine.
* Parsers never panic on truncated or corrupt input: they return partial data plus
  `warnings`, or a `ParseError`. `ParseOptions { strict: true }` promotes warnings to errors.
* Python-isms are normalised: `MaybeSequence` is always an array, tuple-keyed dicts become arrays
  of `{ species, index, ... }`, complex numbers are `{ re, im }`.
* Volumetric grids are flat `Vec<f64>` (row-major) and surface as `Float64Array` in JS.

## Rust

```rust
use castep_outputs::{parse_auto_bytes, ParseOptions};

let bytes = std::fs::read("seed.bands")?;
let out = parse_auto_bytes("seed.bands", &bytes, &ParseOptions::default())?;
println!("{}", serde_json::to_string_pretty(&out)?);
```

Per-format entry points follow `parse_<fmt>_reader` / `_str` / `_bytes`, e.g.
`castep_outputs::parsers::bands::parse_bands_str`. Large `.md` / `.geom` files can be streamed
frame by frame with `MdGeomIter`.

## CLI

```sh
cargo run -p castep-outputs-cli -- seed.castep --filters "CELL|POSITION"
```

## JavaScript / TypeScript

```sh
cd crates/castep-outputs-wasm && npm run build   # wasm-pack --target web + wrapper
```

```js
import init, { parseBands, parseAuto } from "./pkg/index.js";

await init();                       // idempotent; reads the .wasm via fs in Node, fetch elsewhere
const { data, warnings } = parseBands(text /* string | Uint8Array */);
```

Nothing in this repository is published to npm or crates.io.

## Testing

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
wasm-pack build crates/castep-outputs-wasm --target web --out-dir pkg --release
node --test crates/castep-outputs-wasm/tests/wasm.test.mjs
```

Each parser is checked against the golden JSON produced by the upstream Python implementation
(`fixtures/golden`, from `fixtures/inputs`), after a small, explicit per-format normalisation of
the intentional schema differences, with `abs ≤ 1e-10 || rel ≤ 1e-9` float tolerance. Every
parser also gets truncation, CRLF and strict-mode tests.

## Licence

BSD-3-Clause. © 2023 Jacob Wilkins (original `castep_outputs`); © 2026 castep-outputs-rs
contributors (this port).
