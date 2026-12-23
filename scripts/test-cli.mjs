#!/usr/bin/env node
// Run from any directory. The CLI starts a sibling quirehut-worker for real jobs.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const cwd = fileURLToPath(new URL('../', import.meta.url));
const options = process.argv.slice(2);
if (options.some((arg) => arg !== '--heif')) {
  console.error('Usage: node scripts/test-cli.mjs [--heif]');
  process.exit(2);
}
if (!existsSync(new URL('../vendor/pdfium/.digest', import.meta.url))) {
  console.error('Prepare the pinned PDF engine first with node scripts/setup.mjs');
  process.exit(2);
}
const packages = ['--locked', '-p', 'ff-worker', '-p', 'ff-cli'];
if (options.includes('--heif')) packages.push('--features', 'ff-worker/heif');
for (const args of [['build', ...packages], ['test', ...packages, '--test', 'cli']]) {
  const result = spawnSync('cargo', args, { cwd, stdio: 'inherit' });
  if (result.error) console.error(result.error.message);
  if (result.status !== 0) process.exit(result.status ?? 1);
}
