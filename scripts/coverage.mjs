#!/usr/bin/env node
// Writes the totals of docs/coverage.md from its rows: `node scripts/coverage.mjs`, or `--check` to compare only.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const file = fileURLToPath(new URL('../docs/coverage.md', import.meta.url));
const states = ['Done', 'Partial', 'Not built', 'Blocked', 'Untested'];
const before = readFileSync(file, 'utf8');
const wrong = [];
/** The line after a mark holds the totals of the first table below it. */
const after = before.replace(/<!-- totals -->\n(?:.*(?:done|partial|not built|blocked|untested).*\n)?\n?((?:\|.*\n)+)/g, (_, table) => {
  const [head, , ...rows] = table
    .trim()
    .split('\n')
    .map((l) => l.split(/(?<!\\)\|/).slice(1, -1).map((c) => c.trim()));
  const at = head.findIndex((h) => h === 'Status' || h === 'Linux');
  const count = Object.fromEntries(states.map((s) => [s, 0]));
  for (const r of rows) {
    if (r.length !== head.length || !(r[at] in count)) wrong.push(`${r[0]}: “${r[at]}” is not a state, or a column is missing.`);
    else count[r[at]]++;
  }
  const said = states.filter((s) => count[s]).map((s) => `${count[s]} ${s.toLowerCase()}`);
  return `<!-- totals -->\n${rows.length} entries: ${said.join(', ')}.\n\n${table}`;
});
if (process.argv.includes('--check')) {
  if (after !== before) wrong.push('The totals do not match the rows. Run node scripts/coverage.mjs.');
} else if (!wrong.length) writeFileSync(file, after);
wrong.forEach((w) => console.error(`- ${w}`));
process.exit(wrong.length ? 1 : 0);
