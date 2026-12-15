// Copies the universal wrapper into the wasm-pack output directory so `pkg/` is a
// self-contained, publishable ESM package (publishing is intentionally not scripted).
import { copyFile, readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const pkg = path.join(root, "pkg");

for (const [src, dst] of [["js/index.js", "index.js"], ["js/index.d.ts", "index.d.ts"]]) {
  const text = (await readFile(path.join(root, src), "utf8")).replaceAll("../pkg/", "./");
  await writeFile(path.join(pkg, dst), text);
}

for (const f of ["LICENSE", "README.md"]) {
  await copyFile(path.join(root, "..", "..", f), path.join(pkg, f));
}

const manifestPath = path.join(pkg, "package.json");
const manifest = JSON.parse(await readFile(manifestPath, "utf8"));
manifest.main = "index.js";
manifest.module = "index.js";
manifest.types = "index.d.ts";
manifest.type = "module";
manifest.sideEffects = false;
manifest.exports = { ".": { types: "./index.d.ts", default: "./index.js" } };
manifest.files = [...new Set([...(manifest.files ?? []), "index.js", "index.d.ts"])];
manifest.license = "BSD-3-Clause";
manifest.private = true; // guard against accidental `npm publish`
await writeFile(manifestPath, JSON.stringify(manifest, null, 2) + "\n");
