#!/usr/bin/env node
// Builds installers for this computer: `node scripts/package.mjs [bundle,…]`. Signing is left to the owner's own keys.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), ".."),
  app = join(root, "apps/desktop"),
  shell = join(app, "src-tauri");
const run = (file, args, cwd = root) =>
  execFileSync(file, args, {
    cwd,
    stdio: "inherit",
    shell: process.platform === "win32",
  });
const triple = /host: (\S+)/.exec(
    execFileSync("rustc", ["-vV"], { encoding: "utf8" }),
  )[1],
  exe = process.platform === "win32" ? ".exe" : "";
// HEIC needs the libheif library; builds without it say so in Settings.
const heif =
  process.env.FF_HEIF === "0" ? [] : ["--features", "ff-worker/heif"];

run("node", ["scripts/setup.mjs"]);
// Build paths would otherwise reveal the builder's user name through panic messages.
process.env.RUSTFLAGS = [
  process.env.RUSTFLAGS,
  `--remap-path-prefix=${root}=/app`,
  `--remap-path-prefix=${process.env.CARGO_HOME ?? join(process.env.HOME ?? process.env.USERPROFILE, ".cargo")}=/cargo`,
]
  .filter(Boolean)
  .join(" ");
run("cargo", [
  "build",
  "--release",
  "-p",
  "ff-worker",
  "-p",
  "ff-cli",
  ...heif,
]);
mkdirSync(join(shell, "binaries"), { recursive: true });
for (const name of ["folio-worker", "foliofern"])
  copyFileSync(
    join(root, "target/release", name + exe),
    join(shell, "binaries", `${name}-${triple}${exe}`),
  );

const files = {
  "../../../THIRD_PARTY_NOTICES.md": "THIRD_PARTY_NOTICES.md",
  "../../../NOTICE": "NOTICE",
  "../../../LICENSE": "LICENSE",
  "../../../vendor/pdfium/LICENSE": "engines/LICENSE-pdfium",
};
const engine = "../../../vendor/pdfium/";
if (process.platform === "linux")
  files[engine + "lib/libpdfium.so"] = "engines/libpdfium.so";
if (process.platform === "win32")
  files[engine + "bin/pdfium.dll"] = "engines/pdfium.dll";
const bundle = {
  externalBin: ["binaries/folio-worker", "binaries/foliofern"],
  resources: files,
};
if (process.platform === "darwin")
  bundle.macOS = { frameworks: [engine + "lib/libpdfium.dylib"] };
const config = join(shell, "binaries/bundle.json");
writeFileSync(config, JSON.stringify({ bundle }));
run(
  "pnpm",
  [
    "tauri",
    "build",
    "--config",
    config,
    "--bundles",
    process.argv[2] ??
      { linux: "deb", darwin: "app,dmg", win32: "nsis" }[process.platform],
  ],
  app,
);
