# Intentional differences from upstream `castep_outputs`

The golden JSON in `fixtures/golden/` was produced by the Python implementation. The Rust
output is compared against it after a small, explicit per-test normalisation (see each
`tests/*.rs` `adapt` function). Differences fall in two groups.

## Schema normalisations (information preserved)

* `snake_case` keys: `k-points` -> `k_points`, `Fermi energy` -> `fermi_energy`,
  `bins in DOS` -> `bins_in_dos`, `Oscillator Q` -> `oscillator_q`, `Rc` -> `rc`, `est_0K` -> `est_0k`.
* Tuple-keyed / `"Si_1"`-keyed dicts become ordered arrays of `{ species, index, ... }`.
* Complex numbers are `{ re, im }`; `MaybeSequence` values are always arrays.
* Upstream's duplicate alias keys (`E`/`energy`, `R`/`position`, ...) are emitted once, under the long name.
* `.castep`: the parser output is a flat `CastepRun` per run; MD steps and geometry iterations are nested runs, as upstream.
  Free-text option labels under `options` (`"deltaSCF calculation"`, ...) are kept verbatim as map keys.
* Volumetric grids (`.den_fmt`, `.pot_fmt`, `.elf_fmt`, `.chdiff_fmt`): `{ kind, header, grid, columns: [{ name, values }] }`
  with `values` a flat `Vec<f64>` (a `Float64Array` in JS) ordered as in the file, **x (first index) fastest**
  (`i + nx*(j + ny*k)`; use `flat_index`). The fixtures are truncated samples, so fewer points than
  `nx*ny*nz` is an `info` diagnostic, not a warning.

## Upstream defects that are NOT reproduced

| Format | Upstream behaviour | This port |
|---|---|---|
| `.phonon_dos` | `remove_bounds(1, 2)` drops the last real DOS row | keeps it (golden compared on the common prefix) |
| `.efield` | same off-by-one drops the last oscillator / permittivity row; oscillator mode index read as `freq` and the cm-1 frequency as `xx` | keeps all rows; fields `n`, `freq`, `xx yy zz yz zx xy` (golden compared via a test-only emulation of the upstream view) |
| `.epme` | data columns mis-sliced (`ph_freq` read as `e_i`, ...; imaginary part of the matrix element lost) | all 14 header-labelled columns parsed correctly (`ph_freq`, `e_i`, `e_f`, velocities, `e_p_matrix`) |
| `.castep` k-point list | `qpt` built from `(qx, qy, qx)`; only one-digit k-point numbers match | `(qx, qy, qz)`; any number of digits |
| `.md` / `.geom` | eager parser only splits frames on truly empty lines | whitespace-only lines separate frames (matches the lazy upstream parser and its tests) |
| `.cell` / `.param` | `;` not a comment; keys containing digits silently dropped; non-integer non-linear-constraint coordinates crash | `;` is a comment; digit keys kept; floats accepted |
| everything | malformed input raises (`ValueError`, `OSError`, `AttributeError`) | `Warning` diagnostics (or `Err` when nothing is recoverable); never a panic |
| `.phonon` | (no LO handling upstream in this parser) | none added |

Truncated trailing blocks keep all preceding data and add a `warning`; Fortran `*****` overflow
fields produce a `warning` and the value is skipped (never `NaN`).
