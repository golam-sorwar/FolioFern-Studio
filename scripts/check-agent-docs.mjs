// Keep assistant-specific files small and ensure every tool can find the canonical instructions.
import { readFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';

const read = (file) => readFileSync(new URL('../' + file, import.meta.url), 'utf8');
const guide = read('AGENTS.md');
for (const path of ['CONTRIBUTING.md', 'docs/architecture.md', 'scripts/test-cli.mjs', '.github/workflows/ci.yml']) {
  assert.ok(guide.includes(path), 'Missing guidance for ' + path);
  read(path);
}
for (const file of ['CLAUDE.md', 'GEMINI.md']) {
  assert.match(read(file), /^@(?:\.\/)?AGENTS\.md\s*$/m, file + ' must import AGENTS.md');
}
assert.ok(read('.github/copilot-instructions.md').includes('](../AGENTS.md)'));
assert.ok(read('CONTRIBUTING.md').includes('](AGENTS.md)'));
console.log('Shared agent guide and entry points verified.');
