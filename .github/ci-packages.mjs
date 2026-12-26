// Cargo knows package dependencies. The source also names test fixtures and programs that tests launch.
// An unreadable workspace asks the caller to run every test.
import { execFileSync } from 'node:child_process';
import { existsSync, lstatSync, readdirSync, readFileSync, realpathSync } from 'node:fs';
import { dirname, join, posix, relative, sep } from 'node:path';

const within = (file, place) => file === place || file.startsWith(`${place}/`);

// These files have no Cargo owner. A Rust fixture can still bring its readers into the selection.
export const writing = new Set([
  'README.md',
  'CHANGELOG.md',
  'AGENTS.md',
  'CLAUDE.md',
  'GEMINI.md',
  'CONTRIBUTING.md',
  'CODE_OF_CONDUCT.md',
  'SECURITY.md',
]);
export const macChecks = new Set(['tests/fixtures/check_mac_install.sh', 'tests/fixtures/check_ocr.py', 'scripts/measure.mjs']);
const quiet = (file) =>
  writing.has(file) ||
  macChecks.has(file) ||
  (['docs', 'apps/desktop/src', 'apps/desktop/tests', 'tests/ui', 'tests/update-fixture.mjs'].some((place) =>
    within(file, place),
  ) &&
    !within(file, 'apps/desktop/src/bindings'));

// The scope job has the runner's stable toolchain. Metadata reads manifests without fetching or building dependencies.
// Include optional, build, development and target-specific edges, even for platforms other than the runner.
function cargoPackages(root) {
  const args = ['run', 'stable', 'cargo', 'metadata', '--format-version', '1', '--offline', '--locked', '--no-deps'];
  let metadata;
  try {
    metadata = JSON.parse(execFileSync('rustup', args, { cwd: root, encoding: 'utf8', stdio: 'pipe', timeout: 15_000 }));
  } catch {
    throw new Error('Cargo could not read a manifest or a dependency is not a member.');
  }
  const path = (file) => relative(root, file).split(sep).join('/');
  const valid = (name) => /^[a-zA-Z0-9_][a-zA-Z0-9_-]*$/.test(name);
  return metadata.packages.map(({ manifest_path, name, dependencies, targets }) => {
    const dir = path(dirname(manifest_path));
    const programs = targets.filter((t) => t.kind.includes('bin')).map((t) => t.name);
    // Names go into both a regular expression and a single line of workflow output.
    if (!valid(name) || ['all', 'none'].includes(name) || !programs.every(valid))
      throw new Error('unexpected name in a manifest');
    const paths = dependencies.filter((d) => d.path).map((d) => path(d.path));
    return { dir, name, paths, programs, needs: new Set(), reads: new Set() };
  });
}

export function readWorkspace(root) {
  root = realpathSync(root);
  const text = (file) => readFileSync(join(root, file), 'utf8');
  const manifest = (file) => text(file).replace(/^\s*#.*$/gm, '');
  const top = manifest('Cargo.toml');
  // Keep the source scan to explicit member folders in this repository.
  const members = [...(top.match(/^members\s*=\s*\[([^\]]*)\]/m)?.[1] ?? '').matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  if (!members.length || members.some((dir) => !/^[\w-]+(?:\/[\w-]+)*$/.test(dir)))
    throw new Error('the workspace members cannot be read');
  if (/\bpath\s*=/.test(top)) throw new Error('the workspace manifest names a path');
  const packages = cargoPackages(root);
  if (packages.length !== members.length || packages.some((p) => !members.includes(p.dir)))
    throw new Error('a package is not a member of the explicit workspace list');
  // Narrow the selection only for the manifest layout covered by the routing tests.
  for (const dir of members) {
    const own = manifest(`${dir}/Cargo.toml`);
    if (/\bpath\s*=\s*'|^\[\[bin\]\](?!\s*name\s*=)/m.test(own)) throw new Error(`${dir} has a manifest that cannot be read`);
  }
  const known = (file) => existsSync(join(root, file));
  // The window has the name of the product, which is written in many places, and no test can start it.
  const programs = packages
    .filter((p) => p.dir.startsWith('crates/'))
    .flatMap((p) => p.programs.map((name) => ({ owner: p.name, name, used: new RegExp(`["/]${name}(?=["{.])`) })));

  for (const p of packages) {
    for (const path of p.paths) {
      const other = packages.find((q) => q.dir === path);
      if (!other) throw new Error(`${p.dir} depends on ${path}, which is not a member`);
      p.needs.add(other.name);
    }
    for (const entry of readdirSync(join(root, p.dir), { recursive: true, withFileTypes: true })) {
      if (entry.isSymbolicLink()) throw new Error('the source tree contains a symbolic link');
      if (!entry.isFile() || !entry.name.endsWith('.rs')) continue;
      const file = relative(root, join(entry.parentPath, entry.name)).split(sep).join('/');
      const source = text(file);
      // Cargo does not know that a test starts a program of another crate.
      const launches = programs.filter((program) => program.used.test(source));
      if (/target\/(debug|release)/.test(source) && !launches.length)
        throw new Error(`${file} uses a built program that is not known`);
      for (const { owner } of launches) if (owner !== p.name) p.needs.add(owner);
      for (const place of outside(known, p.dir, file, source)) p.reads.add(place);
    }
    // A test can open every file that a document lists, as the one for the list of limits does.
    for (const list of [...p.reads].filter((file) => file.endsWith('.md'))) {
      for (const [, file] of text(list).matchAll(/`([\w.-]+\/[^`\s]+)`/g)) p.reads.add(file);
    }
  }
  return packages;
}

// Files of the repository outside the crate that its source names. Tests start in the folder of the crate, and
// `include_str!` starts in the folder of the source file, so a path is tried from both.
function outside(known, dir, file, source) {
  // Steps taken one at a time hide where the path ends.
  if (/join\(\s*"\.\.\/?"\s*\)|CARGO_MANIFEST_DIR"\)\s*\)?\s*\.(parent|ancestors)\(/.test(source)) {
    throw new Error(`${file} leaves its crate in a way that cannot be followed`);
  }
  const found = new Set();
  const add = (named) => {
    const path = posix.normalize(named).replace(/\/$/, '');
    // Built and fetched files are never part of a change.
    if (within(path, 'target') || within(path, 'vendor') || path.startsWith('..')) return false;
    if (within(path, dir) || within(dir, path) || !known(path)) return false;
    found.add(path);
    return true;
  };
  for (const [, path] of source.matchAll(/"(?:\{\w*\})?\/?(\.\.(?:\/[^"{\\]*)?)/g)) {
    for (const from of [dir, posix.dirname(file)]) {
      const to = posix.join(from, path);
      if (to !== '.' && to !== './') {
        add(to);
        continue;
      }
      // From the top of the repository, any other text in the same file can be the rest of the path.
      const rest = [...source.matchAll(/"(\w[^"{\\\n]*)"/g)].filter((m) => add(m[1]));
      if (!rest.length) throw new Error(`${file} reads the repository without naming a file`);
    }
  }
  return found;
}

/** `all`, or the sorted names of the packages whose tests have to run, with a space between them. */
export function selectPackages(files, root) {
  const configuration = /(^|\/)(?:Cargo\.(?:lock|toml)$|\.cargo\/|rust-toolchain(?:\.toml)?$)/;
  // A rename includes the old name in the diff. Deleted files may have readers we can no longer identify.
  if (
    !files.length ||
    files.some(
      (file) =>
        configuration.test(file) ||
        file.startsWith('.github/') ||
        !lstatSync(join(root, file), { throwIfNoEntry: false })?.isFile(),
    )
  )
    return 'all';
  const packages = readWorkspace(root);
  const chosen = new Set();
  for (const file of files) {
    const owner = packages.find((p) => within(file, p.dir));
    if (!(owner || quiet(file))) return 'all';
    if (owner) chosen.add(owner.name);
    for (const p of packages) if ([...p.reads].some((place) => within(file, place))) chosen.add(p.name);
  }
  // A set also visits what is added on the way, so this reaches every dependent.
  for (const name of chosen) for (const p of packages) if (p.needs.has(name)) chosen.add(p.name);
  return chosen.size === packages.length ? 'all' : [...chosen].sort().join(' ');
}
