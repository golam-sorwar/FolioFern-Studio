#!/usr/bin/env node
// Downloads the pinned PDFium build for this computer and checks it against a recorded digest.
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), ".."),
  pins = JSON.parse(readFileSync(join(root, "packaging/pdfium.json"), "utf8"));
const system = { darwin: "mac", win32: "win", linux: "linux" }[
    process.platform
  ],
  name = `${system}-${process.env.FF_ARCH ?? process.arch}`,
  digest = pins.sha256[name],
  out = join(root, "vendor/pdfium"),
  mark = join(out, ".digest");
if (!digest) throw new Error(`No PDFium build is recorded for ${name}.`);
if (existsSync(mark) && readFileSync(mark, "utf8") === digest) {
  console.log("PDFium is ready.");
  process.exit(0);
}
const url = `https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${pins.build}/pdfium-${name}.tgz`,
  file = join(tmpdir(), `pdfium-${process.pid}.tgz`);
console.log(`Downloading ${url}`);
execFileSync("curl", ["-fsSL", "--retry", "3", "-o", file, url], {
  stdio: "inherit",
});
const got = createHash("sha256").update(readFileSync(file)).digest("hex");
if (got !== digest) {
  rmSync(file);
  throw new Error(`PDFium does not match its recorded digest (got ${got}).`);
}
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
execFileSync("tar", ["-xzf", file, "-C", out]);
rmSync(file);
writeFileSync(mark, digest);
console.log("PDFium is ready.");
