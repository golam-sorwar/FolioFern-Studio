import { execFileSync } from 'node:child_process';
import { strictEqual } from 'node:assert';
import { test } from 'node:test';

// The packages themselves are tested in ci-packages.test.mjs.
for (const [paths, app, site, packages = 'all', route = 'full'] of [
  [['docs/index.md', 'docs/help.md'], false, true, 'none'],
  [['docs/limits-reference.md'], true, true, 'ff-broker ff-harness quirehut-desktop'],
  [['docs/gone.md'], true, true],
  [['README.md', 'CHANGELOG.md'], false, true, 'none'],
  [['.github/workflows/pages.yml'], true, true],
  [['.github/workflows/site.yml'], true, true],
  [['.github/workflows/ci.yml'], true, true],
  [['apps/desktop/tests/home.test.ts'], true, false, 'none', 'frontend-tests'],
  [['apps/desktop/src/App.vue', 'apps/desktop/tests/home.test.ts'], true, false, 'none', 'frontend'],
  [['apps/desktop/src/lib/devtools.ts'], true, true, 'none', 'frontend'],
  [['apps/desktop/src/lib/bridge.ts'], true, true],
  [['apps/desktop/src/bindings/Op.ts'], true, true],
  [['apps/desktop/src-tauri/src/main.rs'], true, true],
  [['crates/core/src/ops.rs'], true, true],
  [['crates/broker/src/command.rs'], true, true],
  [['apps/desktop/src/lib/regex.ts'], true, false, 'ff-broker ff-harness quirehut-desktop'],
  [['tests/ui/run.mjs', 'docs/index.md'], true, true, 'none', 'frontend'],
  [['tests/fixtures/check_mac_install.sh', 'tests/fixtures/check_ocr.py'], true, false, 'none', 'mac'],
  [['scripts/measure.mjs', 'apps/desktop/tests/home.test.ts'], true, false, 'none'],
  [['crates/cli/src/main.rs', 'crates/cli/src/gone.rs'], true, true],
  [['.github/workflows/site.yml', 'docs/limits-reference.md'], true, true],
  [['SECURITY.md', 'CONTRIBUTING.md'], true, true],
  ...[
    'crates/worker/src/sandbox.rs',
    'crates/pdf/src/redact.rs',
    'crates/convert/src/devtools/masking.rs',
    'crates/mail/src/smtp.rs',
    'crates/export/src/archive.rs',
    'apps/desktop/src/lib/emailSandbox.ts',
    'apps/desktop/src/components/UpdatesPanel.vue',
  ].map((file) => [[file], true, true]),
  [['docs/.vitepress/check.mjs'], false, true, 'none'],
  [['tests/fixtures/upgrade.mjs'], true, true],
  [['scripts/setup.mjs'], true, true],
  [['.github/workflows/release.yml'], true, true],
  [['Cargo.lock'], true, true],
  [['docs/help.md', 'crates/cli/src/main.rs'], true, true, 'ff-cli'],
  [['docs/a\nb.md', 'crates/gone/src/lib.rs'], true, true],
  [[...Array(301).fill('docs/a.md'), 'scripts/publish.sh'], true, true],
  [[], true, true],
]) {
  test(`${paths.length} paths ending with ${paths.at(-1)}`, () => {
    const output = execFileSync(process.execPath, ['.github/ci-scope.mjs'], {
      input: paths.join('\0') + '\0',
      encoding: 'utf8',
    });
    strictEqual(output, `app=${app}\nsite=${site}\npackages=${packages}\nroute=${route}\n`);
  });
}

test('missing Cargo metadata cannot hide a Rust fixture', () => {
  const output = execFileSync(process.execPath, ['.github/ci-scope.mjs'], {
    env: { ...process.env, PATH: '' },
    input: 'docs/limits-reference.md\0',
    encoding: 'utf8',
    stdio: 'pipe',
  });
  strictEqual(output, 'app=true\nsite=true\npackages=all\nroute=full\n');
});
