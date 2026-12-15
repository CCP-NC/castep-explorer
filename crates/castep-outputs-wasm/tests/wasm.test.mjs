import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import init, {
  MdGeomReader,
  parseAuto,
  parseBands,
  parseCastep,
  parseCell,
  parseErr,
  parseMdGeom,
  parseParam,
  parsePhonon,
  parsePhononDos,
} from "../js/index.js";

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
  assert.equal(parseCastep(bytes, { filters: 1 }).data.length, 2);
});

test("parseCastep: invalid filters string throws", async () => {
  const bytes = await bytesOf("test.castep");
  assert.throws(() => parseCastep(bytes, { filters: "BOGUS" }), /unknown CastepFilters/);
});

test(
  "parseCastep: default filters include build_info, CELL filter omits it",
  { todo: "castep section parsers are TODO stubs (castep-outputs/src/parsers/castep/*.rs); runs serialise empty" },
  async () => {
    const bytes = await bytesOf("test.castep");
    assert.ok(parseCastep(bytes).data[0].build_info);
    assert.equal(parseCastep(bytes, { filters: "CELL" }).data[0].build_info, undefined);
  },
);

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

test("result keys are snake_case", async () => {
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
    assert.deepEqual(camelKeys(out.data), []);
  }
});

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
