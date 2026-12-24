/** Starts the real application core behind a local page and drives it in Chromium. */
import { spawn, execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)('playwright');
export const root = resolve(import.meta.dirname, '../..');

export async function launch({
  port = Number(process.env.FF_PORT) || 4801,
  width = 1280,
  height = 800,
  scale = 1,
  theme = 'light',
  settings = {},
} = {}) {
  const home = mkdtempSync(join(tmpdir(), 'ff-ui-')),
    fx = process.env.FF_FIXTURES ?? join(home, 'files'),
    out = join(home, 'out');
  mkdirSync(out);
  if (!existsSync(join(fx, 'survey.pdf'))) execFileSync('python3', [join(root, 'tests/fixtures/make.py'), fx]);
  const start = async () => {
    const s = spawn(
      join(root, 'target', process.env.FF_PROFILE ?? 'debug', 'ff-harness'),
      [join(root, 'apps/desktop/dist'), join(home, 'state'), String(port)],
      { stdio: ['ignore', 'pipe', 'inherit'] },
    );
    await new Promise((ok, no) => {
      s.stdout.once('data', ok);
      s.once('exit', () => no(new Error('the harness stopped')));
    });
    return s;
  };
  let server, browser;
  const close = async () => {
    try {
      await browser?.close();
    } finally {
      if (server && server.exitCode === null && server.signalCode === null) {
        const gone = new Promise((ok) => server.once('exit', ok));
        server.kill();
        await gone;
      }
      rmSync(home, { recursive: true, force: true });
    }
  };
  try {
    server = await start();
    const url = `http://127.0.0.1:${port}`,
      post = async (p, b) => (await fetch(url + p, { method: 'POST', body: JSON.stringify(b) })).json();
    const now = await post('/call', { do: 'settings' });
    await post('/call', {
      do: 'setSettings',
      settings: { ...now, theme, ...settings },
    });
    browser = await chromium.launch({ executablePath: process.env.FF_CHROMIUM });
    const ctx = await browser.newContext({
        viewport: { width, height },
        deviceScaleFactor: scale,
      }),
      page = await ctx.newPage(),
      errors = [],
      refused = [],
      remote = [],
      waiting = new Set();
    page.on('request', (r) => waiting.add(r));
    for (const end of ['requestfinished', 'requestfailed']) page.on(end, (r) => waiting.delete(r));
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (m) => {
      if (m.type() === 'error' && !/400/.test(m.text())) errors.push(m.text());
    });
    page.on('request', (r) => {
      if (!r.url().startsWith(url) && !r.url().startsWith('data:') && !r.url().startsWith('blob:')) remote.push(r.url());
    });
    // The page recovers from a stopped worker with a message, which a flow could otherwise pass over.
    page.on('response', async (r) => {
      if (r.status() !== 400) return;
      const said = await r.text().catch(() => '');
      refused.push(`${(r.request().postData() ?? '').slice(0, 300)} → ${said.slice(0, 200)}`);
      if (/workerCrashed|\"internal/.test(said)) errors.push(`${r.request().postData()} failed`);
    });
    // Messages leave by themselves, so they are kept for the report of a failed flow.
    const notices = [],
      began = Date.now();
    // A page binding also injects a script into sandboxed HTML previews.
    page.on('console', (m) => {
      if (m.type() === 'debug' && m.text().startsWith('notice: '))
        notices.push(`${((Date.now() - began) / 1000).toFixed(1)} s ${m.text().slice(8)}`);
    });
    const observeNotices = () => page.evaluate(() =>
      new MutationObserver((all) => {
        for (const m of all) for (const n of m.addedNodes) if (n.classList?.contains('notice')) console.debug('notice: ' + n.textContent);
      }).observe(document, { childList: true, subtree: true }),
    );
    await page.goto(url);
    await observeNotices();
    page.on('domcontentloaded', () => observeNotices().catch((e) => errors.push(String(e))));
    await page.getByRole('heading', { level: 1 }).waitFor();
    return {
      page,
      errors,
      /** What the engine said no to, in case a flow stops because of it. */
      refused,
      notices,
      remote,
      /** Requests the harness has not answered, to tell a stuck server from a stuck page. */
      waiting: () => [...waiting].map((r) => r.url().replace(url, '')),
      out,
      fx,
      post,
      home,
      /** Queues the answer to the next native dialog. */
      answer: (...files) =>
        post(
          '/shell',
          files.map((f) => (f.startsWith('/') ? f : join(fx, f))),
        ),
      drop: (...files) =>
        post(
          '/drop',
          files.map((f) => (f.startsWith('/') ? f : join(fx, f))),
        ),
      /** Puts a plain picture on the system's clipboard. */
      clip: (w, h) => post('/clip', [w, h]),
      /** Ends the application the hard way, as a crash would, and starts it again. */
      crash: async () => {
        await page.goto('about:blank');
        const gone = new Promise((ok) => server.once('exit', ok));
        server.kill('SIGKILL');
        await gone;
        server = await start();
        await page.goto(url);
        await page.getByRole('heading', { level: 1 }).waitFor();
      },
      log: () => post('/log', null),
      close,
    };
  } catch (error) {
    await close();
    throw error;
  }
}
