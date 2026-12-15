# Porting guide (for people and agents adding a parser)

Read `HANDOFF.md` (the spec) first; this file is the practical recipe. The reference
implementation of a finished parser is `crates/castep-outputs/src/parsers/err.rs` with
`crates/castep-outputs/tests/err.rs`. Reuse `parsers/header.rs`, `num.rs`, `reader.rs`.

## Where things go

* Parser: `crates/castep-outputs/src/parsers/<fmt>.rs`. Already registered in `parsers/mod.rs`.
* Test: `crates/castep-outputs/tests/<fmt>.rs` (copy the shape of `tests/err.rs`).
* Do NOT edit `lib.rs`, `parsers/mod.rs`, the wasm crate or the CLI: the integrator wires
  `ParsedFile`, `parse_format_bytes` and the wasm exports. Do not edit `tests/common/mod.rs`
  either; if you need a new generic helper put it in your own test file.

## Rules (all non-negotiable)

1. Typed structs only, `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]` plus
   `#[cfg_attr(feature = "tsify", derive(tsify_next::Tsify))]` on EVERY public data type
   (also on enums). Never return `serde_json::Value`.
2. `snake_case` field names, following the upstream Python names
   (`castep_outputs/utilities/datatypes.py` and the parser's TypedDict). No serde renames to
   camelCase. Where upstream keys are not valid snake_case (`"k-points"`, `"Fermi energy"`,
   `"bins in DOS"`) use the snake_case spelling (`k_points`, `fermi_energy`, `bins_in_dos`);
   the test normalises the golden JSON key.
3. `Vec<T>` for anything that is a `MaybeSequence` upstream. Fixed arrays
   (`ThreeVector = [f64; 3]`, `ThreeByThreeMatrix`, `SixVector`) from `types.rs` for tuples.
   Complex numbers: `types::Complex { re, im }`. Atom-keyed dicts: a `Vec` of structs with
   `species: String, index: usize` fields (or `types::AtomEntry<T>`), in file order. Free-form
   key/value blocks: `BTreeMap<String, _>`. Never `HashMap` in output types.
4. Optional upstream keys (`total=False`) -> `Option<T>` with
   `#[serde(default, skip_serializing_if = "Option::is_none")]`, so absent keys stay absent.
   Collections that upstream omits when empty may use
   `#[serde(default, skip_serializing_if = "Vec::is_empty")]` when that matches the golden.
5. NaN never reaches output: a Fortran overflow (`*****`) or unparsable number in an
   otherwise valid row becomes a warning (`reader.warn(..)`) and the row is skipped or the
   field is `None` (`Option<f64>`); document which.
6. No `regex`. Hand-written ASCII parsing: `split_whitespace`, `strip_prefix`, `split_once`,
   `starts_with`... Use `num::parse_f64` (handles Fortran `D` exponents and rejects `****`).
7. NEVER panic on file content: no `.unwrap()`, `.expect()`, direct indexing `v[i]`,
   unchecked slicing `s[a..b]`, `as` casts that can overflow into indexing, arithmetic that can
   overflow on parsed values, or `unreachable!`. Use `get`, `?`, `let ... else`. (`unwrap` is fine in `#[cfg(test)]`.)
8. Truncated input: keep all completed data, add `reader.warn("truncated ...")`, return
   `Ok`. Completely wrong input (missing mandatory header, empty file where content is
   required) -> `Err(ParseError::Syntax | UnexpectedEof)`.
9. Public API per format: `parse_<fmt>_reader<R: BufRead>(reader, &ParseOptions)`,
   plus `_str` / `_bytes` via the `super::text_entry_points!` macro (see `err.rs`). Finish with
   `ParseOutput::finish(data, reader.take_warnings(), options)` so strict mode works.
10. `LineReader::next_line()` returns `&str` borrowing the reader; copy what you need
    (`to_owned()`, parse to numbers) before calling `warn`, `unread` or `next_line` again.

## Tests (`tests/<fmt>.rs`)

* `golden_parity`: parse the fixture from `fixtures/inputs/`, assert `assert_no_warnings`,
  then compare `to_value(&out.data)` with `golden("<name>")` via `assert_close` after a
  per-format `adapt(&mut golden)` function that applies ONLY the intentional normalisations
  (rename keys, wrap singletons, atom-keyed maps -> lists, complex -> `{re,im}`, drop alias keys).
  Helpers live in `tests/common/mod.rs`. Do not weaken tolerances (abs<=1e-10 || rel<=1e-9).
* `edge_cases`: `check_edge_cases("<fixture>", true, parse_<fmt>_bytes)` (truncation, CRLF,
  strict mode, junk input).
* Add a few focused unit tests for format quirks (overflow field, missing header, etc.).
* Fixtures: `fixtures/inputs/test.<ext>`, goldens `fixtures/golden/<name>.json`.
  Upstream Python source: `/Users/jks/coding/castep_outputs/castep_outputs/` (parsers/,
  utilities/castep_res.py has the regexes, utilities/datatypes.py the types; upstream is installed
  too: `PYTHONPATH=/Users/jks/coding/castep_outputs python3 -c ...` to inspect behaviour).

## Commands

```bash
cargo test -p castep-outputs --test <fmt>
cargo clippy --workspace --all-targets -- -D warnings   # must be clean
cargo fmt --all
```
