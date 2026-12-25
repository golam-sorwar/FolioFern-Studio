#!/usr/bin/env node
// Writes THIRD_PARTY_NOTICES.md and sbom.cdx.json from the locked dependencies. `--check` only compares.
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const pins = JSON.parse(readFileSync(join(root, 'packaging/engines.json'), 'utf8'));
const text = (dir) =>
  readdirSync(dir)
    .filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && !/\.(rs|json|toml|html)$/i.test(f))
    .sort()
    .map((f) => {
      try {
        return readFileSync(join(dir, f), 'utf8').replaceAll('\r\n', '\n').trim();
      } catch {
        return '';
      }
    })
    .filter((t) => t && t.length < 60000);

/** Crates that end up in a shipped program on any supported system. Build tools and tests are left out. */
function crates() {
  const found = new Map();
  for (const target of ['x86_64-unknown-linux-gnu', 'aarch64-apple-darwin', 'x86_64-pc-windows-msvc']) {
    const m = JSON.parse(
      execFileSync(
        'cargo',
        ['metadata', '--format-version', '1', '--locked', '--features', 'ff-worker/heif', '--filter-platform', target],
        {
          cwd: root,
          encoding: 'utf8',
          maxBuffer: 1 << 28,
          stdio: ['ignore', 'pipe', 'inherit'],
        },
      ),
    );
    const nodes = new Map(m.resolve.nodes.map((n) => [n.id, n])),
      packages = new Map(m.packages.map((p) => [p.id, p]));
    /** The programs and everything compiled into them. */
    const inside = (...programs) => {
      const todo = m.packages.filter((p) => programs.includes(p.name) && !p.source).map((p) => p.id);
      const seen = new Set(todo);
      while (todo.length)
        for (const d of nodes.get(todo.pop()).deps)
          if (!seen.has(d.pkg) && d.dep_kinds.some((k) => k.kind === null)) {
            seen.add(d.pkg);
            todo.push(d.pkg);
          }
      return seen;
    };
    // Whatever opens documents must not even contain code that talks to a network.
    for (const id of inside('ff-worker', 'ff-cli'))
      if (/^(reqwest|hyper|ureq|curl|isahc|minreq|attohttpc|mio|socket2|quinn|rustls|native-tls|tungstenite)$/.test(packages.get(id).name))
        throw new Error(`${packages.get(id).name} brings networking into the worker or the command line.`);
    const seen = inside('ff-worker', 'ff-cli', 'quirehut-desktop');
    for (const id of seen) {
      const p = packages.get(id);
      if (p.source && !p.targets.some((t) => t.kind.includes('proc-macro')))
        found.set(`${p.name} ${p.version}`, {
          kind: 'cargo',
          name: p.name,
          version: p.version,
          license: p.license ?? 'See text',
          url: p.repository ?? '',
          texts: text(dirname(p.manifest_path)),
        });
    }
  }
  return [...found.values()];
}

/** The page contains only Vue and the Tauri bridge. */
function modules() {
  const desktop = join(root, 'apps/desktop');
  const manifestPath = join(desktop, 'package.json');
  let manifest;
  try {
    manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  } catch (error) {
    throw new Error(`Could not read apps/desktop/package.json: ${error.message}`);
  }
  const deps =
    manifest && typeof manifest.dependencies === 'object' && manifest.dependencies !== null && !Array.isArray(manifest.dependencies)
      ? Object.keys(manifest.dependencies)
      : [];
  if (!deps.length) {
    throw new Error('apps/desktop/package.json lists no runtime dependencies.');
  }
  if (!existsSync(join(desktop, 'node_modules'))) {
    throw new Error('apps/desktop/node_modules is missing. Run pnpm install in apps/desktop first.');
  }
  const out = new Map();
  const visit = (name, from) => {
    let dir = from;
    while (!existsSync(join(dir, 'node_modules', name, 'package.json'))) {
      const up = dirname(dir);
      if (up === dir) {
        throw new Error(`Could not find npm package "${name}" from ${from}. Run pnpm install in apps/desktop first.`);
      }
      dir = up;
    }
    const at = realpathSync(join(dir, 'node_modules', name)),
      p = JSON.parse(readFileSync(join(at, 'package.json'), 'utf8'));
    // The compiler half of Vue runs at build time only.
    if (out.has(p.name) || /compiler|server-renderer/.test(p.name)) return;
    out.set(p.name, {
      kind: 'npm',
      name: p.name,
      version: p.version,
      license: p.license,
      url: (typeof p.repository === 'string' ? p.repository : (p.repository?.url ?? '')).replace(/^git\+|\.git$/g, ''),
      texts: text(at),
    });
    for (const d of Object.keys(p.dependencies ?? {})) visit(d, at);
  };
  for (const name of deps) visit(name, desktop);
  if (!out.size) {
    throw new Error('No runtime npm packages were read from apps/desktop/node_modules.');
  }
  return [...out.values()];
}

const mediaNames = {
  ffmpeg: 'FFmpeg',
  lame: 'LAME',
  libvpx: 'libvpx',
  svtav1: 'SVT-AV1',
  dav1d: 'dav1d',
  openh264: 'OpenH264',
  opus: 'Opus',
  vorbis: 'libvorbis',
  ogg: 'libogg',
  zlib: 'zlib',
};
const inPage = (file) => JSON.parse(readFileSync(join(root, 'apps/desktop/src/lib', file), 'utf8'));
const support = inPage('mail-support.json');
const spam = inPage('spam/rules.json');
const others = [
  {
    kind: 'generic',
    name: 'Can I email',
    version: support.updated,
    license: 'MIT',
    url: 'https://github.com/hteumeuleu/caniemail',
    note: 'What mail apps support, for the HTML checks of the Email Sandbox. Shortened by scripts/mail-support.mjs.',
    texts: [support.licence],
  },
  {
    kind: 'generic',
    name: 'Apache SpamAssassin rules',
    version: spam.version,
    license: 'Apache-2.0',
    url: 'https://spamassassin.apache.org',
    note: 'The rules for the spam analysis of the Email Sandbox. Changed: scripts/spam-rules.mjs writes them in another form and leaves out rules that need a network. The text of the Apache License 2.0 is below, its notice too.',
    texts: [spam.notice],
  },
  {
    kind: 'generic',
    name: 'PDFium',
    version: pins.pdfium.build,
    license: 'BSD-3-Clause AND Apache-2.0',
    url: 'https://pdfium.googlesource.com/pdfium',
    note: 'The full text ships as engines/LICENSE-pdfium.',
    texts: [],
  },
  {
    kind: 'generic',
    name: 'Tesseract',
    version: pins.tesseract.version,
    license: pins.tesseract.license,
    url: 'https://github.com/tesseract-ocr/tesseract',
    note: 'Built without changes. The full text ships as engines/LICENSE-tesseract, also for its language and orientation models.',
    texts: [],
  },
  {
    kind: 'generic',
    name: 'Leptonica',
    version: pins.leptonica.version,
    license: pins.leptonica.license,
    url: 'https://github.com/DanBloomberg/leptonica',
    note: 'Part of Tesseract. The full text ships as engines/LICENSE-leptonica.',
    texts: [],
  },
  ...Object.entries(pins.media).map(([id, p]) => ({
    kind: 'generic',
    name: mediaNames[id],
    version: p.version,
    license: p.license,
    url: p.source,
    note:
      id === 'ffmpeg'
        ? 'Included as the separate programs quirehut-ffmpeg and quirehut-ffprobe, built without changes, without GPL parts and without network code. They may be replaced by another build. The full texts ship as engines/ffmpeg/LICENSES.txt. The configure line and the address and digest of every source are in engines/ffmpeg/BUILD.txt, and the sources themselves are published beside the installers as QuireHut-media-source.tar. H.264, HEVC and AAC may be covered by patents in some countries.'
        : id === 'openh264'
          ? "Part of FFmpeg on Linux and Windows, compiled from source. Cisco pays the patent fees only for the programs it hands out itself, so that does not extend to this build. The full text ships in engines/ffmpeg/LICENSES.txt."
          : 'Part of FFmpeg. The full text ships in engines/ffmpeg/LICENSES.txt.',
    texts: [],
  })),
  {
    kind: 'generic',
    name: 'U²-Net portable model',
    version: '1',
    license: pins.background.license,
    url: pins.background.source,
    note: 'Trained by the U²-Net authors. Unmodified.',
    texts: [],
  },
  {
    kind: 'generic',
    name: 'Real-ESRGAN general models',
    version: '0.2.5.0',
    license: 'BSD-3-Clause',
    url: 'https://github.com/xinntao/Real-ESRGAN',
    note: 'Enlarge pictures. The weights are unchanged and stored in another format. The full text ships as licences/Models.txt.',
    texts: [],
  },
  {
    kind: 'generic',
    name: 'Liberation Fonts',
    version: '2',
    license: 'OFL-1.1',
    url: 'https://github.com/liberationfonts/liberation-fonts',
    note: 'Embedded in documents when text is added.',
    texts: [],
  },
  {
    kind: 'generic',
    name: 'Noto Sans Bengali',
    version: '2',
    license: 'OFL-1.1',
    url: 'https://github.com/notofonts/bengali',
    note: 'Embedded in documents when Bengali text is added.',
    texts: [],
  },
  {
    kind: 'generic',
    name: 'libheif',
    version: 'system',
    license: 'LGPL-3.0-or-later',
    url: 'https://github.com/strukturag/libheif',
    note: 'Linked dynamically and only on Linux. It can be replaced by the user. HEVC may be covered by patents in some countries.',
    texts: [],
  },
];
const all = [...others, ...modules(), ...crates()].sort(
  (a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase(), 'en') || a.version.localeCompare(b.version),
);
const texts = new Map();
for (const p of all)
  for (const t of p.texts) {
    const k = createHash('sha256').update(t).digest('hex');
    texts.set(k, { t, by: [...(texts.get(k)?.by ?? []), `${p.name} ${p.version}`] });
  }

const lines = [
  '# Third-party notices',
  '',
  'Generated by `scripts/notices.mjs` from the locked dependencies. Do not edit by hand.',
  '',
  'LibreOffice, Tesseract and veraPDF are separate programs. They are not included; the application can use them when the person has installed them.',
  '',
  '| Component | Version | Licence |',
  '| --- | --- | --- |',
  ...all.map((p) => `| ${p.url ? `[${p.name}](${p.url})` : p.name} | ${p.version} | ${p.license} |`),
  '',
  '## Notes',
  '',
  ...all.filter((p) => p.note).map((p) => `- ${p.name}: ${p.note}`),
  '',
  '## Licence texts',
  '',
];
for (const { t, by } of [...texts.values()].sort((a, b) => a.by[0].localeCompare(b.by[0], 'en')))
  lines.push(`### ${by.join(', ')}`, '', '~~~text', t, '~~~', '');
const [, version] = readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^version = "(.+)"$/m);
const files = {
  'THIRD_PARTY_NOTICES.md': lines.join('\n'),
  'sbom.cdx.json':
    JSON.stringify(
      {
        bomFormat: 'CycloneDX',
        specVersion: '1.6',
        version: 1,
        metadata: { component: { type: 'application', name: 'QuireHut', version } },
        components: all.map((p) => ({
          type: p.kind === 'generic' ? 'file' : 'library',
          name: p.name,
          version: p.version,
          licenses: [{ expression: String(p.license).replaceAll('/', ' OR ') }],
          ...(p.kind === 'generic' ? {} : { purl: `pkg:${p.kind}/${p.name.replace('@', '%40')}@${p.version}` }),
        })),
      },
      null,
      1,
    ) + '\n',
};
for (const [name, body] of Object.entries(files)) {
  const file = join(root, name);
  if (!process.argv.includes('--check')) writeFileSync(file, body);
  else if (!existsSync(file) || readFileSync(file, 'utf8') !== body) {
    console.error(`${name} is out of date. Run node scripts/notices.mjs.`);
    process.exitCode = 1;
  }
}
const count = new Map();
for (const p of all) count.set(p.license, (count.get(p.license) ?? 0) + 1);
console.log(
  [...count]
    .sort((a, b) => b[1] - a[1])
    .map(([l, n]) => `${n}\t${l}`)
    .join('\n'),
);
