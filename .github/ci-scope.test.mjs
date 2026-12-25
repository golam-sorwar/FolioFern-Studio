import { execFileSync } from 'node:child_process';
import { strictEqual } from 'node:assert';
import { test } from 'node:test';

for (const [paths, app, site] of [
  [['docs/index.md', 'docs/public/example.png'], false, true],
  [['README.md', 'CHANGELOG.md'], false, true],
  [['.github/workflows/pages.yml'], false, true],
  [['.github/workflows/site.yml'], false, true],
  [['.github/workflows/ci.yml'], true, true],
  [['apps/desktop/tests/example.md'], true, false],
  [['Cargo.lock'], true, false],
  [['docs/a\nb.md', 'crates/pdf/src/lib.rs'], true, true],
  [[...Array(301).fill('docs/a.md'), 'scripts/publish.sh'], true, true],
  [[], true, false],
]) {
  test(`${paths.length} paths ending with ${paths.at(-1)}`, () => {
    const output = execFileSync(process.execPath, ['.github/ci-scope.mjs'], {
      input: paths.join('\0') + '\0',
      encoding: 'utf8',
    });
    strictEqual(output, `app=${app}\nsite=${site}\n`);
  });
}
