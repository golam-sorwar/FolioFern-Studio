#!/usr/bin/env node
// Measures the engine on this computer with generated files and prints a Markdown table.
// Needs release builds: `cargo build --release -p ff-harness -p ff-worker` and Python with Pillow.
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { cpus, tmpdir, totalmem } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const home = mkdtempSync(join(tmpdir(), 'ff-measure-'));
const url = 'http://127.0.0.1:4890';
const post = async (path, body) => {
  const r = await fetch(url + path, { method: 'POST', body: JSON.stringify(body) });
  const type = r.headers.get('content-type') ?? '';
  const value = type.includes('json') ? await r.json() : new Uint8Array(await r.arrayBuffer());
  if (!r.ok) throw new Error(JSON.stringify(value));
  return value;
};
const call = (command, args = {}) => post('/call', { do: command, ...args });
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const pick = async (name) => {
  await post('/shell', [join(home, name)]);
  return (await call('pickFiles'))[0];
};
const rows = [];
const add = (what, value, target) => rows.push(`| ${what} | ${value} | ${target} |`);
const timed = async (f) => {
  const t = performance.now();
  await f();
  return performance.now() - t;
};
const best = async (n, f) => {
  const all = [];
  for (let i = 0; i < n; i++) all.push(await timed(f));
  return all.sort((a, b) => a - b)[Math.floor(n / 2)];
};
const s = (ms) => `${(ms / 1000).toFixed(2)} s`;
const mib = (kib) => `${Math.round(kib / 1024)} MiB`;

/** Memory of the engine and its workers, in KiB. Linux only. */
const family = (pid) =>
  readdirSync('/proc')
    .filter((p) => /^\d+$/.test(p))
    .flatMap((p) => {
      try {
        const st = readFileSync(`/proc/${p}/status`, 'utf8');
        const parent = Number(/PPid:\s+(\d+)/.exec(st)[1]);
        return Number(p) === pid || parent === pid ? [Number(/VmRSS:\s+(\d+)/.exec(st)?.[1] ?? 0)] : [];
      } catch {
        return [];
      }
    })
    .reduce((a, b) => a + b, 0);

const linux = process.platform === 'linux';
let server;
try {
  execFileSync(process.platform === 'win32' ? 'python' : 'python3', [
    '-c',
    `
import sys, random
from PIL import Image, ImageFilter
random.seed(4)
d = sys.argv[1]
noise = Image.frombytes("RGB", (1000, 750), random.randbytes(1000 * 750 * 3)).resize((4000, 3000), Image.BICUBIC)
wave = Image.merge("RGB", [Image.linear_gradient("L").resize((4000, 3000)), Image.radial_gradient("L").resize((4000, 3000)), Image.linear_gradient("L").rotate(90).resize((4000, 3000))])
photo = Image.blend(wave, noise.filter(ImageFilter.GaussianBlur(2)), 0.25)
photo.save(d + "/photo.jpg", quality=92)
pages = [photo.resize((1240, 1754)).convert("RGB") for _ in range(100)]
pages[0].save(d + "/long.pdf", save_all=True, append_images=pages[1:], resolution=150)
`,
    home,
  ]);
  mkdirSync(join(home, 'out'));
  server = spawn(join(root, 'target/release/ff-harness'), [join(root, 'apps/desktop/dist'), join(home, 'state'), '4890'], {
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  await new Promise((ok) => server.stdout.once('data', ok));

  const run = async (name, steps) => {
    const f = await pick(name);
    const request = { schema: 1, inputs: [{ handle: f.handle, revision: f.revision }], steps };
    const job = await call('start', { request });
    for (;;) {
      const r = await call('snapshot', { job });
      if (['completed', 'failed', 'cancelled'].includes(r.state)) {
        if (r.state !== 'completed') throw new Error(JSON.stringify(r));
        return r;
      }
      await sleep(10);
    }
  };
  let peak = 0;
  const watch = linux ? setInterval(() => (peak = Math.max(peak, family(server.pid))), 25) : null;
  const small = [
    { op: 'resize', longest: 1920 },
    { op: 'encode', format: 'jpeg', quality: 85 },
  ];
  add('12 MP JPEG to 1920 px JPEG', s(await best(5, () => run('photo.jpg', small))), 'within 3 s');
  add(
    '12 MP JPEG to at most 200 KB',
    s(
      await best(3, () =>
        run('photo.jpg', [
          { op: 'resize', longest: 1920 },
          { op: 'encode', format: 'jpeg', maxBytes: 200000 },
        ]),
      ),
    ),
    'no target',
  );
  if (linux) add('Highest memory during these jobs', mib(peak), 'below 512 MiB');

  const pdf = await pick('long.pdf');
  const first = async () => {
    const o = await call('open', { handle: pdf.handle });
    await call('tile', { session: o.session, page: 0, scale: 1.25, x: 0, y: 0, w: 512, h: 512 });
    return o.session;
  };
  let session;
  add(
    'First page of a 100-page scan',
    s(
      await best(5, async () => {
        session = await first();
      }),
    ),
    'within 1.5 s',
  );
  await call('close', { session });

  if (linux) {
    const settle = async () => {
      await sleep(600);
      return family(server.pid);
    };
    for (let i = 0; i < 5; i++) await call('close', { session: await first() });
    const before = await settle();
    for (let i = 0; i < 30; i++) await call('close', { session: await first() });
    add('Memory after 30 more openings', `${mib(before)}, then ${mib(await settle())}`, 'no steady growth');
  }

  const f = await pick('photo.jpg');
  const request = {
    schema: 1,
    inputs: [{ handle: f.handle, revision: f.revision }],
    steps: [{ op: 'encode', format: 'avif', quality: 90 }],
  };
  const job = await call('start', { request });
  await sleep(700);
  const stop = await timed(async () => {
    await call('cancel', { job });
    while ((await call('snapshot', { job })).state !== 'cancelled') await sleep(5);
  });
  add('Cancelling a running AVIF export', s(stop), 'within 2 s');
  clearInterval(watch);
  console.log(
    `Measured on ${cpus().length} × ${cpus()[0].model.trim()}, ${Math.round(totalmem() / 2 ** 30)} GiB, ${process.platform} ${process.arch}.\n`,
  );
  console.log(`| Measurement | Result | Target |\n| --- | --- | --- |\n${rows.join('\n')}`);
} finally {
  server?.kill();
  rmSync(home, { recursive: true, force: true });
}
