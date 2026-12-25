// Use NUL-separated paths so spaces and newlines cannot hide an application change.
import { readFileSync } from 'node:fs';

const files = readFileSync(0, 'utf8').split('\0').filter(Boolean);
const website = (file) =>
  file.startsWith('docs/') || file === '.github/workflows/site.yml' || file === '.github/workflows/pages.yml';
const writing = (file) => file === 'README.md' || file === 'CHANGELOG.md';
const app = files.length === 0 || files.some((file) => !website(file) && !writing(file));
const site = files.some(website) || !app || files.includes('.github/workflows/ci.yml');
console.log(`app=${app}\nsite=${site}`);
