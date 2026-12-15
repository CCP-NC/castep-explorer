import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import init, { parseErr, parseAuto } from "../js/index.js";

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
