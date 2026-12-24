/**
 * Measures writing in Markdown Studio in the real page: `FF_PROFILE=release node tests/ui/writing-speed.mjs`.
 * Times of a key run from the event to the end of the next drawn frame. Nothing here passes or fails.
 */
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { cpus, totalmem } from 'node:os';
import { join } from 'node:path';
import { launch } from './app.mjs';

const words = 'Plain words with **weight**, *slant*, `code` and [a link](https://a.example/x) fill this line of the document.';
const part = (i) =>
  `## Part ${i}\n\n${`${words} `.repeat(4)}\n\n- one of ${i}\n- two\n  - deeper\n\n| Name | Sum |\n| --- | --: |\n| a | ${i} |\n| b | 2 |\n\n\`\`\`js\nconst a = ${i};\n\`\`\`\n\n`;
const size = (bytes) => {
  let s = '# Report\n\n';
  for (let i = 0; s.length < bytes; i++) s += part(i);
  return s;
};
const grid = (rows, columns) => {
  const row = (f) => `| ${Array.from({ length: columns }, (_, c) => f(c)).join(' | ')} |\n`;
  let s = '# Table\n\n' + row((c) => `Column ${c}`) + row(() => '---');
  for (let r = 0; r < rows; r++) s += row((c) => `${r}.${c}`);
  return `${s}\nThe end.\n`;
};
const at = (list, q) => [...list].sort((a, b) => a - b)[Math.min(list.length - 1, Math.floor(list.length * q))];
const ms = (n) => `${n.toFixed(n < 10 ? 1 : 0)} ms`;
const own = (p) => {
  for (; p > 1; p = Number(/^PPid:\s+(\d+)/m.exec(readFileSync(`/proc/${p}/status`, 'utf8'))[1])) if (p === process.pid) return true;
  return false;
};
/** Memory of processes started from here, in MiB. Linux only. */
function memory(match) {
  let kb = 0;
  for (const p of readdirSync('/proc').filter((d) => /^\d+$/.test(d)))
    try {
      if (own(Number(p)) && match(readFileSync(`/proc/${p}/cmdline`, 'utf8')))
        kb += Number(/^Pss:\s+(\d+)/m.exec(readFileSync(`/proc/${p}/smaps_rollup`, 'utf8'))[1]);
    } catch {
      // It ended in the meantime.
    }
  return Math.round(kb / 1024);
}

const cpu = cpus();
console.log(`${process.platform}, ${cpu.length} × ${cpu[0].model}, ${Math.round(totalmem() / 2 ** 30)} GB, ${process.env.FF_PROFILE ?? 'debug'} build`);
const app = await launch({ port: Number(process.env.FF_PORT) || 5990 });
process.on('uncaughtException', async (e) => {
  console.log('stopped:', e.message);
  await app.close();
  process.exit(1);
});
const { page, answer, home } = app;
page.setDefaultTimeout(30000);
const view = () => page.locator('.host:visible');
const all = () => ({
  page: memory((c) => c.includes('--type=renderer')),
  app: memory((c) => c.includes(home) || c.includes('quirehut-worker')),
});
async function open(name, text) {
  const file = join(home, name);
  writeFileSync(file, text);
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Markdown Studio');
  await page.waitForTimeout(150);
  await page.keyboard.press('Enter');
  await answer(file);
  const from = Date.now();
  await view().getByRole('button', { name: 'Open…' }).click();
  await view().getByRole('document').locator('h1').first().waitFor();
  return Date.now() - from;
}
const close = async (name) => {
  await page.getByRole('button', { name: `Close ${name}` }).click();
  const sure = page.getByRole('dialog').getByRole('button', { name: 'Discard' });
  if (await sure.isVisible().catch(() => false)) await sure.click();
};
async function type(where, count = 120) {
  const text = view().getByRole('textbox', { name: 'Markdown source' });
  await text.focus();
  await page.keyboard.press('Control+Home');
  if (where) {
    await page.keyboard.press('Control+f');
    await page.keyboard.type(where);
    await page.waitForTimeout(1500);
    await page.keyboard.press('Escape');
    await page.keyboard.press('End');
  } else await page.keyboard.press('End');
  await page.waitForTimeout(500);
  await page.evaluate(() => {
    window.took = [];
    window.shown = [];
    let since = 0;
    addEventListener(
      'keydown',
      (e) => {
        const at = e.timeStamp;
        since ||= at;
        requestAnimationFrame(() => {
          const c = new MessageChannel();
          c.port1.onmessage = () => window.took.push(performance.now() - at);
          c.port2.postMessage(0);
        });
      },
      true,
    );
    const live = [...document.querySelectorAll('.live')].find((x) => x.offsetParent);
    new MutationObserver(() => {
      if (since) window.shown.push(performance.now() - since);
      since = 0;
    }).observe(live, { childList: true, subtree: true, characterData: true });
  });
  const letters = 'some more words are written here ';
  for (let i = 0; i < count; i++) await page.keyboard.type(letters[i % letters.length], { delay: 60 });
  await page.waitForTimeout(3000);
  const [took, shown] = await page.evaluate(() => [window.took, window.shown]);
  return `key to frame: median ${ms(at(took, 0.5))}, p95 ${ms(at(took, 0.95))}, worst ${ms(Math.max(...took))} (${took.length} keys); preview behind the key: median ${shown.length ? ms(at(shown, 0.5)) : 'never'}, p95 ${shown.length ? ms(at(shown, 0.95)) : 'never'}`;
}
const wanted = process.argv.slice(2);
const run = async (name, f) => {
  if (!wanted.length || wanted.includes(name)) console.log(`${name}: ${await f()}`);
};
await run('100KB', async () => {
  const first = await open('ordinary.md', size(100_000));
  return `first view ${ms(first)}; ${await type('Part 60')}`;
});
await run('1MB', async () => {
  const first = await open('large.md', size(1_000_000));
  return `first view ${ms(first)}; ${await type('Part 600')}`;
});
await run('10MB', async () => {
  const before = all();
  const first = await open('huge.md', size(10_000_000));
  await page.waitForTimeout(3000);
  const now = all();
  return `first view ${ms(first)}; memory page ${before.page} → ${now.page} MiB, engine ${before.app} → ${now.app} MiB; ${await type('Part 6000', 60)}`;
});
await run('200x12', async () => `first view ${ms(await open('wide.md', grid(200, 12)))}; ${await type('100.11')}`);
await run('5000rows', async () => `first view ${ms(await open('long.md', grid(5000, 6)))}; ${await type('2500.5')}`);
await run('30cycles', async () => {
  const text = size(1_000_000),
    seen = [];
  for (let i = 0; i < 30; i++) {
    await open(`cycle${i}.md`, text);
    await close(`cycle${i}.md`);
    if (i % 10 === 9 || i === 0) {
      const cdp = await page.context().newCDPSession(page);
      await cdp.send('HeapProfiler.collectGarbage');
      await page.waitForTimeout(500);
      await cdp.send('Performance.enable');
      const { metrics } = await cdp.send('Performance.getMetrics'),
        of = (n) => metrics.find((x) => x.name === n).value;
      const m = all();
      seen.push(
        `after ${i + 1}: page ${m.page}, engine ${m.app} MiB, ${(of('JSHeapUsedSize') / 2 ** 20).toFixed(1)} MiB in use, ${of('Nodes')} nodes, ${of('JSEventListeners')} listeners`,
      );
      await cdp.detach();
    }
  }
  return seen.join('; ');
});
if (app.errors.length) console.log('errors:', app.errors);
await app.close();
