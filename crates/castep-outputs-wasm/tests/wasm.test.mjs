import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import init, {
  MdGeomReader,
  parseCstEsp,
  parseDenFmt,
  parseElfFmt,
  parseChdiffFmt,
  parseEpme,
  parseEpmeBin,
  parsePotFmt,
  parseAuto,
  parseBands,
  parseCastep,
  parseCell,
  parseErr,
  parseMdGeom,
  parseParam,
  parsePdosBin,
  parsePhonon,
  parsePhononDos,
} from "../js/index.js";
import * as api from "../js/index.js";

const fixture = (name) =>
  new URL(`../../../fixtures/inputs/${name}`, import.meta.url);

await init();

test("init is idempotent", async () => {
  await init();
  await init();
});

test("parseErr: string and Uint8Array inputs agree", async () => {
  const bytes = new Uint8Array(await readFile(fixture("test.err")));
  const text = new TextDecoder().decode(bytes);
  const a = parseErr(text);
  const b = parseErr(bytes);
  assert.deepEqual(a, b);
  assert.equal(a.data.message, "Error with dsytrf in nlpot_prepare_precon_ks");
  assert.equal(a.data.stack.length, 7);
  assert.equal(a.data.stack.at(-1), "castep");
  assert.deepEqual(a.warnings, []);
});

test("parseAuto dispatches on extension", async () => {
  const bytes = new Uint8Array(await readFile(fixture("test.err")));
  const out = parseAuto("some/dir/TEST.ERR", bytes);
  assert.equal(out.data.format, "err");
  assert.equal(out.data.data.stack[0], "nlpot_prepare_precon_ks");
});

test("errors surface as JS exceptions", () => {
  assert.throws(() => parseErr("no stack marker here"), /unexpected EOF/);
  assert.throws(() => parseAuto("file.unknown", "x"), /unsupported file format/);
  assert.throws(() => parseErr(42), /string or Uint8Array/);
});

test("strict option is honoured", () => {
  assert.throws(() => parseErr("x", { strict: true }), /unexpected EOF/);
});

const readPkg = (name) =>
  readFile(new URL(`../pkg/${name}`, import.meta.url), "utf8");

const bytesOf = async (name) => new Uint8Array(await readFile(fixture(name)));

const toCrlf = (text) => text.replace(/\r?\n/g, "\r\n");

// Plain-object parsers: [wasm function, fixture name].
const formats = [
  ["parseBands", "test.bands"],
  ["parseCell", "test.cell"],
  ["parseParam", "test.param"],
  ["parseMdGeom", "si8-md.md"],
  ["parsePhonon", "test.phonon"],
  ["parsePhononDos", "test.phonon_dos"],
  ["parseCastep", "test.castep"],
];
const fns = { parseBands, parseCell, parseParam, parseMdGeom, parsePhonon, parsePhononDos, parseCastep };

for (const [name, file] of formats) {
  test(`${name}: string and Uint8Array inputs agree`, async () => {
    const bytes = await bytesOf(file);
    const text = new TextDecoder().decode(bytes);
    assert.deepEqual(fns[name](text), fns[name](bytes));
  });

  test(`${name}: clean fixture has no warnings`, async () => {
    const out = fns[name](await bytesOf(file));
    assert.ok("data" in out && "warnings" in out);
    assert.deepEqual(out.warnings, []);
  });

  test(`${name}: truncated input does not crash the process`, async () => {
    const bytes = await bytesOf(file);
    const half = bytes.subarray(0, Math.floor(bytes.length / 2));
    try {
      const out = fns[name](half);
      assert.ok(out.warnings.length > 0, "truncated input should warn");
    } catch (err) {
      assert.ok(err instanceof Error);
      assert.equal(typeof err.message, "string");
    }
  });

  test(`${name}: CRLF input gives the same data`, async () => {
    const text = new TextDecoder().decode(await bytesOf(file));
    assert.deepEqual(fns[name](toCrlf(text)).data, fns[name](text).data);
  });
}

test("parseBands: concrete values from test.bands golden", async () => {
  const out = parseBands(await bytesOf("test.bands"));
  assert.equal(out.data.k_points, 2);
  assert.equal(out.data.spin_components, 1);
  assert.equal(out.data.eigenvalues, 3);
  assert.equal(out.data.bands.length, 2);
  assert.deepEqual(out.data.bands[0].qpt, [-0.375, -0.375, -0.375]);
  assert.equal(out.data.bands[0].band[0], -2.56339233);
  assert.equal(out.data.bands[0].spin_comp, false);
});

test("parseParam: concrete values from test.param golden", async () => {
  const out = parseParam(await bytesOf("test.param"));
  assert.equal(out.data.task, "singlepoint");
  assert.equal(out.data.xc_functional, "lda");
  assert.equal(out.data.max_scf_cycles, 50);
  assert.deepEqual(out.data.cut_off_energy, { value: 500, unit: "eV" });
});

test("parseCell: concrete values from test.cell golden", async () => {
  const out = parseCell(await bytesOf("test.cell"));
  assert.deepEqual(out.data.lattice_cart.data[0], [6.3145, 0, 0]);
  assert.equal(out.data.lattice_cart.units, "ang");
  assert.equal(out.data.kpoint_mp_spacing, 0.05);
});

test("parsePhonon: concrete values from test.phonon golden", async () => {
  const out = parsePhonon(await bytesOf("test.phonon"));
  assert.equal(out.data.ions, 2);
  assert.equal(out.data.branches, 6);
  assert.equal(out.data.qpts.length, 2);
});

test("parsePhononDos: concrete values from test.phonon_dos golden", async () => {
  const out = parsePhononDos(await bytesOf("test.phonon_dos"));
  assert.equal(out.data.ions, 2);
  assert.equal(out.data.dos.length, 1);
});

test("parseMdGeom: si8-md.md has 3 frames of 8 ions", async () => {
  const out = parseMdGeom(await bytesOf("si8-md.md"));
  assert.equal(out.data.length, 3);
  for (const frame of out.data) assert.equal(frame.ions.length, 8);
});

test("parseCastep: test.castep has 2 runs", async () => {
  const bytes = await bytesOf("test.castep");
  assert.equal(parseCastep(bytes).data.length, 2);
  assert.equal(parseCastep(bytes, { filters: "CELL" }).data.length, 2);
  assert.equal(parseCastep(bytes, { filters: 1 << 1 }).data.length, 2);
});

test("parseCastep: invalid filters string throws", async () => {
  const bytes = await bytesOf("test.castep");
  assert.throws(() => parseCastep(bytes, { filters: "BOGUS" }), /unknown CastepFilters/);
});

test("parseCastep: default filters include build_info, CELL filter omits it", async () => {
  const bytes = await bytesOf("test.castep");
  assert.ok(parseCastep(bytes).data[0].build_info);
  assert.equal(parseCastep(bytes, { filters: "CELL" }).data[0].build_info, undefined);
});

test("MdGeomReader: header is a string", async () => {
  const reader = new MdGeomReader(await bytesOf("si8-md.md"));
  assert.equal(typeof reader.header, "string");
  reader.free();
});

test("MdGeomReader: nextFrame yields 3 frames of 8 ions then undefined", async () => {
  const reader = new MdGeomReader(await bytesOf("si8-md.md"));
  for (let i = 0; i < 3; i++) {
    const frame = reader.nextFrame();
    assert.equal(frame.ions.length, 8);
  }
  assert.equal(reader.nextFrame(), undefined);
  assert.equal(reader.nextFrame(), undefined);
  reader.free();
});

test("MdGeomReader: for...of iterates all frames and takeWarnings is an array", async () => {
  const reader = new MdGeomReader(await bytesOf("si8-md.md"));
  let count = 0;
  for (const frame of reader) {
    assert.equal(frame.ions.length, 8);
    count++;
  }
  assert.equal(count, 3);
  assert.deepEqual(reader.takeWarnings(), []);
  reader.free();
});

test("MdGeomReader: string input works", async () => {
  const text = await readFile(fixture("si8-md.md"), "utf8");
  const reader = new MdGeomReader(text);
  assert.equal([...reader].length, 3);
  reader.free();
});

const CAMEL = /[a-z][A-Z]/;

// Keys of every result are snake_case. Exempt: none so far; if a user-keyed map
// (e.g. param names or species labels) ever needs an exemption, skip it here with a comment.
function camelKeys(value, path = "$", found = []) {
  if (value instanceof Map) {
    for (const [k, v] of value) {
      if (typeof k === "string" && CAMEL.test(k)) found.push(`${path}.${k}`);
      camelKeys(v, `${path}.${k}`, found);
    }
  } else if (Array.isArray(value)) {
    value.forEach((v, i) => camelKeys(v, `${path}[${i}]`, found));
  } else if (value && typeof value === "object") {
    for (const [k, v] of Object.entries(value)) {
      if (CAMEL.test(k)) found.push(`${path}.${k}`);
      camelKeys(v, `${path}.${k}`, found);
    }
  }
  return found;
}

test(
  "result keys are snake_case",
  async () => {
  const cases = [
    parseBands(await bytesOf("test.bands")),
    parseCell(await bytesOf("test.cell")),
    parseParam(await bytesOf("test.param")),
    parseMdGeom(await bytesOf("si8-md.md")),
    parsePhonon(await bytesOf("test.phonon")),
    parsePhononDos(await bytesOf("test.phonon_dos")),
    parseErr(await bytesOf("test.err")),
    parseCastep(await bytesOf("test.castep")),
  ];
  for (const out of cases) {
    // The `.castep` `options` block mirrors CASTEP's verbatim, user-facing labels
    // ('deltaSCF calculation', ...); those free-text map keys are data, not schema.
    const found = camelKeys(out.data).filter((p) => !/\.options\./.test(p));
    assert.deepEqual(found, []);
  }
  },
);

test("pkg/index.d.ts exposes the public API", async () => {
  const index = await readPkg("index.d.ts");
  assert.match(index, /MdGeomReader/);
  const main = await readPkg("castep_outputs_wasm.d.ts");
  assert.match(main, /parseBands/);
  assert.match(main, /ParseOutput/);
  assert.match(main, /export class MdGeomReader/);
});

test("parse* declarations do not leak any in return types", async () => {
  const main = await readPkg("castep_outputs_wasm.d.ts");
  const decls = main.match(/^export function parse\w+\([^\n]*\): [^\n]*;$/gm) ?? [];
  assert.ok(decls.length >= 8, `expected parse* declarations, found ${decls.length}`);
  for (const decl of decls) {
    const ret = decl.slice(decl.lastIndexOf("): ") + 3);
    assert.doesNotMatch(ret, /\bany\b/, decl);
  }
});

const golden = async (name) =>
  JSON.parse(await readFile(new URL(`../../../fixtures/golden/${name}.json`, import.meta.url), "utf8"));

const severeWarnings = (out) => out.warnings.filter((w) => w.severity === "warning");

// Text formats that return plain objects or grids: [wasm function, fixture name].
const moreFormats = [
  ["parseEpme", "test.epme"],
  ["parseDenFmt", "test.den_fmt"],
  ["parsePotFmt", "test.pot_fmt"],
  ["parseElfFmt", "test.elf_fmt"],
  ["parseChdiffFmt", "test.chdiff_fmt"],
];
const moreFns = { parseEpme, parseDenFmt, parsePotFmt, parseElfFmt, parseChdiffFmt };

for (const [name, file] of moreFormats) {
  test(`${name}: string and Uint8Array inputs agree`, async () => {
    const bytes = await bytesOf(file);
    const text = new TextDecoder().decode(bytes);
    assert.deepEqual(moreFns[name](text), moreFns[name](bytes));
  });

  test(`${name}: clean fixture has no warning-severity diagnostics`, async () => {
    const out = moreFns[name](await bytesOf(file));
    assert.ok("data" in out && "warnings" in out);
    assert.deepEqual(severeWarnings(out), []);
  });

  test(`${name}: truncated input does not crash the process`, async () => {
    const bytes = await bytesOf(file);
    const half = bytes.subarray(0, Math.floor(bytes.length / 2));
    try {
      const out = moreFns[name](half);
      assert.ok(out.warnings.length > 0, "truncated input should warn");
    } catch (err) {
      assert.ok(err instanceof Error);
      assert.equal(typeof err.message, "string");
    }
  });

  test(`${name}: CRLF input gives the same data`, async () => {
    const text = new TextDecoder().decode(await bytesOf(file));
    assert.deepEqual(moreFns[name](toCrlf(text)).data, moreFns[name](text).data);
  });
}

// Binary formats: Uint8Array only.
for (const [name, file, fn] of [
  ["parseCstEsp", "test.cst_esp", parseCstEsp],
  ["parseEpmeBin", "test.epme_bin", parseEpmeBin],
]) {
  test(`${name}: clean fixture has no warning-severity diagnostics`, async () => {
    const out = fn(await bytesOf(file));
    assert.deepEqual(severeWarnings(out), []);
  });

  test(`${name}: truncated input does not crash the process`, async () => {
    const bytes = await bytesOf(file);
    const half = bytes.subarray(0, Math.floor(bytes.length / 2));
    try {
      const out = fn(half);
      assert.ok(out.warnings.length > 0, "truncated input should warn");
    } catch (err) {
      assert.ok(err instanceof Error);
      assert.equal(typeof err.message, "string");
    }
  });
}

test("parseCstEsp: concrete values from test.cst_esp golden", async () => {
  const g = await golden("cst_esp");
  const out = parseCstEsp(await bytesOf("test.cst_esp"));
  assert.equal(out.data.n_spins, g.n_spins);
  assert.deepEqual(out.data.grid, g.grid);
  assert.equal(out.data.esp[0][0][0].re, g.esp[0][0][0].real);
});

test("parseEpmeBin: concrete values from test.epme_bin golden", async () => {
  const g = await golden("epme_bin");
  const out = parseEpmeBin(await bytesOf("test.epme_bin"));
  assert.equal(out.data.version, g.version);
  assert.equal(out.data.n_ions, g.n_ions);
  assert.equal(out.data.n_spins, g.n_spins);
  assert.equal(out.data.fermi_energy, g.fermi_energy);
});

test("parseEpme: concrete values from test.epme golden", async () => {
  const g = await golden("epme");
  const out = parseEpme(await bytesOf("test.epme"));
  assert.equal(out.data.version, g.version);
  assert.equal(out.data.volume, g.volume);
  assert.equal(out.data.fermi_energy, g.fermi_energy);
  assert.equal(out.data.n_bands, g.n_bands);
  assert.equal(out.data.n_branches, g.n_branches);
});

// Grid formats: columns[i].values must be a real Float64Array matching the golden column.
const gridCases = [
  ["parseDenFmt", "test.den_fmt", "den_fmt", "charge"],
  ["parsePotFmt", "test.pot_fmt", "pot_fmt", "pot"],
  ["parseElfFmt", "test.elf_fmt", "elf_fmt", "chi_alpha"],
  ["parseChdiffFmt", "test.chdiff_fmt", "chdiff_fmt", "charge"],
];
const gridFns = { parseDenFmt, parsePotFmt, parseElfFmt, parseChdiffFmt };

for (const [name, file, gold, key] of gridCases) {
  test(`${name}: columns[0].values is Float64Array matching golden ${key}`, async () => {
    const out = gridFns[name](await bytesOf(file));
    const col = out.data.columns[0];
    assert.equal(col.name, key);
    assert.ok(col.values instanceof Float64Array);
    assert.deepEqual(Array.from(col.values), (await golden(gold))[key]);
  });
}

test("parseDenFmt: header and grid from test.den_fmt", async () => {
  const out = parseDenFmt(await bytesOf("test.den_fmt"));
  assert.equal(out.data.kind, "den_fmt");
  assert.equal(out.data.header.nspins, 1);
  assert.deepEqual(out.data.grid, [24, 24, 24]);
  assert.equal(out.data.columns[0].values.length, 8);
});

test("parseElfFmt: two Float64Array columns", async () => {
  const out = parseElfFmt(await bytesOf("test.elf_fmt"));
  assert.deepEqual(out.data.columns.map((c) => c.name), ["chi_alpha", "chi_beta"]);
  for (const col of out.data.columns) assert.ok(col.values instanceof Float64Array);
});

test("parseAuto: grid formats return Float64Array columns", async () => {
  const out = api.parseAuto("x.den_fmt", await bytesOf("test.den_fmt"));
  assert.equal(out.data.format, "den_fmt");
  assert.ok(out.data.data.columns[0].values instanceof Float64Array);
  assert.deepEqual(
    Array.from(out.data.data.columns[0].values),
    (await golden("den_fmt")).charge,
  );
});

// Result shapes: parseAuto is the only route for some formats (see the export test below).
const autoCases = [
  ["castep", "test.castep"],
  ["bands", "test.bands"],
  ["cell", "test.cell"],
  ["param", "test.param"],
  ["geom", "test.md"],
  ["md", "test.md"],
  ["phonon", "test.phonon"],
  ["phonon_dos", "test.phonon_dos"],
  ["err", "test.err"],
  ["magres", "test.magres"],
  ["elastic", "test.elastic"],
  ["efield", "test.efield"],
  ["tddft", "test.tddft"],
  ["ts", "test.ts"],
  ["hug", "test.hug"],
  ["xrd_sf", "test.xrd_sf"],
  ["epme", "test.epme"],
  ["den_fmt", "test.den_fmt"],
  ["pot_fmt", "test.pot_fmt"],
  ["elf_fmt", "test.elf_fmt"],
  ["chdiff_fmt", "test.chdiff_fmt"],
  ["cst_esp", "test.cst_esp"],
  ["epme_bin", "test.epme_bin"],
];

for (const [ext, file] of autoCases) {
  test(`parseAuto: .${ext} dispatches and reports format '${ext}'`, async () => {
    const out = api.parseAuto(`some/dir/x.${ext}`, await bytesOf(file));
    assert.equal(out.data.format, ext);
    assert.deepEqual(severeWarnings(out), []);
  });
}

test("parseAuto: concrete values from hug, ts, efield, magres, elastic goldens", async () => {
  const hug = api.parseAuto("x.hug", await bytesOf("test.hug")).data.data;
  assert.equal(hug.compression[0], 0.99);
  assert.equal(hug.temperature.length, 3);

  const ts = api.parseAuto("x.ts", await bytesOf("test.ts")).data.data;
  assert.equal(ts.confirmation, true);

  const efield = api.parseAuto("x.efield", await bytesOf("test.efield")).data.data;
  assert.equal(efield.ions, 2);
  assert.equal(efield.branches, 6);

  const magres = api.parseAuto("x.magres", await bytesOf("test.magres")).data.data;
  assert.equal(magres.calc.code, "CASTEP");

  const elastic = api.parseAuto("x.elastic", await bytesOf("test.elastic")).data.data;
  assert.equal(elastic.ions, 4);
});

test("parseAuto: lowercase and uppercase extensions both dispatch", async () => {
  const bytes = await bytesOf("test.err");
  assert.equal(api.parseAuto("TEST.ERR", bytes).data.format, "err");
  assert.equal(api.parseAuto("test.err", bytes).data.format, "err");
});

test("no NaN anywhere in parse results", async () => {
  const found = [];
  for (const [ext, file] of autoCases) {
    const out = api.parseAuto(`x.${ext}`, await bytesOf(file));
    nanPaths(out.data, ext, found);
  }
  assert.deepEqual(found, []);
});

function nanPaths(value, path, found) {
  if (typeof value === "number") {
    if (Number.isNaN(value)) found.push(path);
  } else if (ArrayBuffer.isView(value)) {
    for (let i = 0; i < value.length; i++) {
      if (Number.isNaN(value[i])) found.push(`${path}[${i}]`);
    }
  } else if (Array.isArray(value)) {
    value.forEach((v, i) => nanPaths(v, `${path}[${i}]`, found));
  } else if (value instanceof Map) {
    for (const [k, v] of value) nanPaths(v, `${path}.${k}`, found);
  } else if (value && typeof value === "object") {
    for (const [k, v] of Object.entries(value)) nanPaths(v, `${path}.${k}`, found);
  }
  return found;
}

// Exported directly from src/lib.rs. Currently missing: only reachable through parseAuto.
const directOnly = [
  "parseHug",
  "parseTs",
  "parseEfield",
  "parseMagres",
  "parseElastic",
  "parseTddft",
  "parseXrdSf",
];

for (const name of directOnly) {
  test(
    `${name}: exported from the wasm module`,
    () => {
      assert.equal(typeof api[name], "function");
    },
  );
}

test("parseAuto: unsupported extension throws", () => {
  assert.throws(() => api.parseAuto("file.xyz", "x"), /unsupported file format/);
});

test("pkg/castep_outputs_wasm.d.ts declares GridDataJs and every parse* function", async () => {
  const main = await readPkg("castep_outputs_wasm.d.ts");
  assert.match(main, /export type GridDataJs/);
  assert.match(main, /export interface GridColumnJs/);
  assert.match(main, /export type PdosBinDataJs/);
  const names = [
    "parseAuto", "parseBands", "parseCastep", "parseCell", "parseChdiffFmt", "parseCstEsp",
    "parseDenFmt", "parseElfFmt", "parseEpme", "parseEpmeBin", "parseErr", "parseMdGeom",
    "parseParam", "parsePdosBin", "parsePhonon", "parsePhononDos", "parsePotFmt",
  ];
  for (const name of names) {
    assert.match(main, new RegExp(`export function ${name}\\(`), name);
  }
});

// .pdos_bin: a small synthetic big-endian file built in memory.
function fortranRecord(body) {
  const out = new Uint8Array(body.length + 8);
  const view = new DataView(out.buffer);
  view.setUint32(0, body.length);
  out.set(body, 4);
  view.setUint32(4 + body.length, body.length);
  return out;
}
const i32s = (...vals) => {
  const b = new Uint8Array(vals.length * 4);
  vals.forEach((v, i) => new DataView(b.buffer).setInt32(i * 4, v));
  return b;
};
const f64s = (...vals) => {
  const b = new Uint8Array(vals.length * 8);
  vals.forEach((v, i) => new DataView(b.buffer).setFloat64(i * 8, v));
  return b;
};
const concat = (parts) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
};
function syntheticPdosBin() {
  const title = new Uint8Array(80).fill(32);
  title.set(new TextEncoder().encode("wasm pdos"));
  const parts = [
    f64s(1.0), title, i32s(1), i32s(1), i32s(2), i32s(3),
    i32s(1, 2), i32s(1, 1), i32s(0, 1),
    concat([i32s(1), f64s(0.1, 0.2, 0.3)]),
    i32s(1), i32s(2), f64s(0.5, 0.25), f64s(0.75, 0.125),
  ].map(fortranRecord);
  return concat(parts);
}
const expectedWeights = [0.5, 0.25, 0.75, 0.125, 0, 0];

test("parsePdosBin: weights is a Float64Array, zero-padded", () => {
  const out = parsePdosBin(syntheticPdosBin());
  assert.deepEqual(out.warnings, []);
  assert.equal(out.data.header, "wasm pdos");
  assert.equal(out.data.num_kpoints, 1);
  assert.deepEqual(out.data.num_eigenvalues, [2]);
  assert.deepEqual(out.data.kpoints, [[0.1, 0.2, 0.3]]);
  assert.ok(out.data.weights instanceof Float64Array);
  assert.deepEqual(Array.from(out.data.weights), expectedWeights);
});

test("parseAuto: .pdos_bin returns a Float64Array of weights", () => {
  const out = api.parseAuto("x.pdos_bin", syntheticPdosBin());
  assert.equal(out.data.format, "pdos_bin");
  assert.ok(out.data.data.weights instanceof Float64Array);
  assert.deepEqual(Array.from(out.data.data.weights), expectedWeights);
  assert.equal(out.data.data.header, "wasm pdos");
});

test("parsePdosBin: truncated input warns, strict mode throws, garbage throws", () => {
  const bytes = syntheticPdosBin();
  const cut = bytes.slice(0, bytes.length - 5);
  const out = parsePdosBin(cut);
  assert.equal(out.data.num_kpoints, 0);
  assert.ok(out.data.weights instanceof Float64Array);
  assert.ok(out.warnings.length > 0);
  assert.throws(() => parsePdosBin(cut, { strict: true }));
  assert.throws(() => parsePdosBin(new TextEncoder().encode("not fortran")));
});
