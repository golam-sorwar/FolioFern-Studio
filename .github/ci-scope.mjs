// Use NUL-separated paths so spaces and newlines cannot hide an application change.
import { lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { macChecks, selectPackages, writing } from './ci-packages.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const files = readFileSync(0, 'utf8').split('\0').filter(Boolean);
const website = (file) => file.startsWith('docs/') || writing.has(file);
// The package graph cannot describe a change in what untrusted inputs are allowed to do.
const sensitive = [
  /^crates\/(?:mail|export)\/src\//,
  /^crates\/(?:worker\/src\/sandbox|pdf\/src\/(?:protect|redact|sign|trust)|convert\/src\/(?:devtools\/masking|markdown\/safe))\.rs$/,
  /^apps\/desktop\/src\/(?:lib\/(?:emailSandbox|devtools\/diagnostics)\.ts|views\/(?:EmailSandboxView|RedactMany)\.vue|components\/(?:UpdatesPanel|devtools\/DiagnosticsWorkspace)\.vue)$/,
];
const contract = (file) =>
  /^(?:crates\/(?:core|broker)\/src\/|apps\/desktop\/(?:src-tauri\/|src\/bindings\/|src\/lib\/(?:bridge|commands|updates|store)\.ts$))/.test(
    file,
  );

function select() {
  const full = { app: true, site: true, packages: 'all', route: 'full' };
  if (!files.length || files.some((file) => !lstatSync(join(root, file), { throwIfNoEntry: false })?.isFile())) return full;
  if (files.includes('SECURITY.md') || files.some((file) => contract(file) || sensitive.some((path) => path.test(file)))) return full;
  const packages = selectPackages(files, root) || 'none';
  if (packages === 'all') return full;
  const code = files.filter((file) => !website(file));
  // The site checker compares the documentation to the tool catalogue in the desktop app.
  const site = files.some(website) || files.includes('apps/desktop/src/lib/devtools.ts');
  // Documents and page fixtures can be inputs to Rust tests as well.
  const app = code.length > 0 || packages !== 'none';
  let route = 'full';
  if (code.length && packages === 'none') {
    if (code.every((file) => macChecks.has(file))) route = 'mac';
    else if (code.every((file) => /^apps\/desktop\/tests\/[^/]+\.test\.ts$/.test(file))) route = 'frontend-tests';
    else if (code.every((file) => /^(?:apps\/desktop\/(?:src|tests)\/|tests\/ui\/)/.test(file))) route = 'frontend';
  }
  return { app, site, packages, route };
}

let result;
try {
  result = select();
} catch {
  // Avoid printing untrusted manifest text and file names as workflow commands.
  console.error('The affected packages could not be determined. Every check runs.');
  result = { app: true, site: true, packages: 'all', route: 'full' };
}
for (const [key, value] of Object.entries(result)) console.log(key + '=' + value);
