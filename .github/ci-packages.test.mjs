import { match, ok, strictEqual, throws } from 'node:assert';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { readWorkspace, selectPackages } from './ci-packages.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const window = 'ff-broker ff-harness quirehut-desktop';
const worker = 'ff-broker ff-cli ff-harness ff-worker quirehut-desktop';
const convert = 'ff-broker ff-cli ff-convert ff-harness ff-worker quirehut-desktop';

for (const [paths, packages] of [
  // A crate and everything that depends on it, also through a program that a test starts.
  [['crates/cli/src/main.rs'], 'ff-cli'],
  [['crates/harness/src/main.rs'], 'ff-harness'],
  [['apps/desktop/src-tauri/src/main.rs'], 'quirehut-desktop'],
  [['apps/desktop/src-tauri/tauri.conf.json'], window],
  [['apps/desktop/src-tauri/tauri.windows.conf.json'], 'quirehut-desktop'],
  [['crates/broker/src/store.rs'], window],
  [['crates/worker/src/main.rs'], worker],
  [['crates/mail/src/store.rs'], 'ff-broker ff-cli ff-harness ff-mail quirehut-desktop'],
  [['crates/translate/src/lib.rs'], 'ff-broker ff-cli ff-convert ff-harness ff-translate ff-worker quirehut-desktop'],
  [['crates/resize/src/lib.rs'], 'ff-broker ff-cli ff-convert ff-harness ff-imaging ff-pdf ff-resize ff-worker quirehut-desktop'],
  [['crates/cli/src/main.rs', 'crates/harness/src/main.rs'], 'ff-cli ff-harness'],
  // Files that a test reads outside its crate.
  [['apps/desktop/tests/fixtures/data-amounts.json'], convert],
  [['apps/desktop/tests/fixtures/tool-inventory.json'], worker],
  [['tests/update-fixture.mjs'], 'quirehut-desktop'],
  [['docs/diagrams.md'], convert],
  [['docs/limits-reference.md'], window],
  [['apps/desktop/src/lib/regex.ts'], window],
  // The page, its tests and the guides.
  [['apps/desktop/src/App.vue', 'apps/desktop/tests/home.test.ts', 'tests/ui/run.mjs'], ''],
  [['docs/help.md', 'README.md', 'CHANGELOG.md'], ''],
  [['docs/help.md', 'crates/cli/src/main.rs'], 'ff-cli'],
  // Whatever is not understood runs everything.
  ...[
    'Cargo.toml',
    'Cargo.lock',
    'crates/cli/Cargo.toml',
    'crates/cli/Cargo.lock',
    'crates/cli/.cargo/config.toml',
    'apps/desktop/src-tauri/Cargo.toml',
    '.cargo/config.toml',
    '.github/workflows/ci.yml',
    'scripts/setup.mjs',
    'packaging/engines.json',
    'tests/fixtures/devtools-masking.json',
    'tests/new.mjs',
    'assets/fonts/LiberationSans-Regular.ttf',
    'vendor/models/a.onnx',
    'apps/desktop/src/bindings/Op.ts',
    'apps/desktop/package.json',
    'crates/gone/src/lib.rs',
    'crates/cli/src/gone.rs',
    'apps/desktop/src/lib/gone.ts',
    'docs/gone.md',
    'crates/client/src/lib.rs',
    'crates/notes.md',
    'docsify/a.md',
    'new/a.txt',
  ].map((file) => [['crates/cli/src/main.rs', file], 'all']),
  [[], 'all'],
]) {
  test(`${paths.at(-1) ?? 'no path'} runs ${packages || 'nothing'}`, () => strictEqual(selectPackages(paths, root), packages));
}

test('every known edge that Cargo does not show is still found', () => {
  const all = new Map(readWorkspace(root).map((p) => [p.name, p]));
  for (const name of ['ff-broker', 'ff-cli', 'ff-harness', 'quirehut-desktop']) ok(all.get(name).needs.has('ff-worker'), name);
  for (const [name, file] of [
    ['ff-broker', 'apps/desktop/src-tauri/tauri.conf.json'],
    ['ff-broker', 'assets/fonts/NotoSansBengali-Regular.ttf'],
    ['ff-broker', 'crates/imaging/tests/made'],
    ['ff-broker', 'crates/mail/src/smtp.rs'],
    ['ff-broker', 'docs/limits-reference.md'],
    ['ff-convert', 'apps/desktop/tests/fixtures/data-amounts.json'],
    ['ff-convert', 'docs/diagrams.md'],
    ['ff-convert', 'tests/fixtures/devtools-masking.json'],
    ['ff-pdf', 'assets/fonts'],
    ['ff-worker', 'apps/desktop/tests/fixtures'],
    ['quirehut-desktop', 'tests/update-fixture.mjs'],
  ]) {
    ok(all.get(name).reads.has(file), `${name} reads ${file}`);
  }
});

// A small made-up workspace, to see what a change to the source does.
const made = mkdtempSync(join(tmpdir(), 'ci-packages-'));
after(() => rmSync(made, { recursive: true }));
let count = 0;
function workspace(files) {
  const at = join(made, String(count++));
  for (const [file, text] of Object.entries({
    'Cargo.toml': '[workspace]\nmembers = [\n  "crates/a",\n  "crates/b",\n]\n',
    'crates/a/Cargo.toml': '[package]\nname = "a"\nedition = "2021"\n\n[[bin]]\nname = "tool"\npath = "src/main.rs"\n',
    'crates/b/Cargo.toml': '[package]\nname = "b"\n',
    'crates/a/src/main.rs': '',
    'crates/a/src/lib.rs': '',
    'crates/b/src/lib.rs': '',
    'docs/a.md': '',
    ...files,
  })) {
    mkdirSync(dirname(join(at, file)), { recursive: true });
    writeFileSync(join(at, file), text);
  }
  return at;
}

for (const [says, files, change, packages] of [
  ['crates without an edge stay apart', {}, 'crates/a/src/main.rs', 'a'],
  [
    'a dependency for tests counts',
    { 'crates/b/Cargo.toml': '[package]\nname = "b"\n[dev-dependencies]\nx = { path = "../a" }\n' },
    'crates/a/x',
    'all',
  ],
  [
    'a dependency in a comment does not',
    { 'crates/b/Cargo.toml': '[package]\nname = "b"\n# x = { path = "../a" }\n' },
    'crates/a/x',
    'a',
  ],
  [
    'Cargo discovers an additional program without a manifest entry',
    { 'crates/a/src/bin/maker.rs': '', 'crates/b/tests/t.rs': 'Command::new("maker")' },
    'crates/a/x',
    'all',
  ],
  [
    'a dependency in a target-specific section counts',
    { 'crates/b/Cargo.toml': `[package]\nname = "b"\n[target.'cfg(windows)'.dependencies]\na = { "path" = "../a" }\n` },
    'crates/a/x',
    'all',
  ],
  [
    'a dependency of a build script counts',
    { 'crates/b/Cargo.toml': '[package]\nname = "b"\n[build-dependencies]\na = { path = "../a" }\n' },
    'crates/a/x',
    'all',
  ],
  [
    'an optional dependency still counts',
    { 'crates/b/Cargo.toml': '[package]\nname = "b"\n[dependencies]\na = { optional = true, path = "../a" }\n' },
    'crates/a/x',
    'all',
  ],
  ['a started program counts', { 'crates/b/tests/t.rs': 'format!("tool{}", EXE_SUFFIX)' }, 'crates/a/x', 'all'],
  ['a program that is only mentioned does not', { 'crates/b/src/lib.rs': '"Run `tool serve` first"' }, 'crates/a/x', 'a'],
  ['an included file counts', { 'crates/b/src/deep/x.rs': 'include_str!("../../../../docs/a.md")' }, 'docs/a.md', 'b'],
  ['a file read from the folder of the crate counts', { 'crates/b/tests/t.rs': 'read("../../docs/a.md")' }, 'docs/a.md', 'b'],
  [
    'a file of another crate counts',
    { 'crates/a/made/x': '', 'crates/b/tests/t.rs': 'join("../a/made")' },
    'crates/a/made/x',
    'all',
  ],
  ['a path put together from the top counts', { 'crates/b/tests/t.rs': 'join("../.."); join("docs/a.md")' }, 'docs/a.md', 'b'],
  [
    'a file that a document lists counts',
    { 'crates/a/x': '', 'docs/a.md': '`crates/a/x`', 'crates/b/t.rs': '"../../docs/a.md"' },
    'crates/a/x',
    'all',
  ],
]) {
  test(says, () => strictEqual(selectPackages([change], workspace({ [change]: '', ...files })), packages));
}

for (const [says, files, error] of [
  ['a line break in a package name', { 'crates/a/Cargo.toml': '[package]\nname = "a\napp=false"\n' }, /manifest/],
  ['a package named like the fallback', { 'crates/a/Cargo.toml': '[package]\nname = "all"\n' }, /manifest/],
  ['a package named like an empty selection', { 'crates/a/Cargo.toml': '[package]\nname = "none"\n' }, /manifest/],
  ['a pattern for the members', { 'Cargo.toml': '[workspace]\nmembers = ["crates/*"]\n' }, /members/],
  [
    'a path in the workspace manifest',
    { 'Cargo.toml': '[workspace]\nmembers = ["crates/a"]\n[workspace.dependencies]\nb = { path = "crates/b" }\n' },
    /names a path/,
  ],
  [
    'a dependency written another way',
    { 'crates/b/Cargo.toml': `[package]\nname = "b"\n[dependencies]\na = { path = '../a' }\n` },
    /manifest/,
  ],
  [
    'a program written another way',
    { 'crates/b/Cargo.toml': '[package]\nname = "b"\n[[bin]]\npath = "x.rs"\nname = "x"\n' },
    /manifest/,
  ],
  [
    'a dependency that is not a member',
    { 'crates/b/Cargo.toml': '[package]\nname = "b"\n[dependencies]\nc = { path = "../c" }\n' },
    /not a member/,
  ],
  ['a built program without a known name', { 'crates/b/tests/t.rs': 'join("../../target/debug").join(name)' }, /built program/],
  ['a path taken one step at a time', { 'crates/b/tests/t.rs': 'join("..").join("..").join("docs")' }, /cannot be followed/],
  ['the whole repository', { 'crates/b/tests/t.rs': 'read_dir(root.join("../.."))' }, /without naming a file/],
]) {
  test(`${says} cannot be narrowed`, () => {
    const at = workspace(files);
    throws(
      () => selectPackages(['docs/a.md'], at),
      (e) => (match(e.message, error), true),
    );
  });
}
