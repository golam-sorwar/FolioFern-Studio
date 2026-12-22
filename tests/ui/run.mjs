/**
 * Complete workflows through the real page, broker and workers, driven in Chromium.
 * `node tests/ui/run.mjs [name…]`. Set FF_SHOTS to a folder to keep screenshots.
 * Every flow also fails on a script error, a blocked style, or a request that leaves this computer.
 */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch } from './app.mjs';

const shots = process.env.FF_SHOTS;
const digest = (f) => createHash('sha256').update(readFileSync(f)).digest('hex');

const helpers = (app) => {
  const { page } = app;
  const view = () => page.locator('.host:visible');
  return {
    ...app,
    view,
    shot: async (name) => shots && page.screenshot({ path: join(shots, `${name}.png`) }),
    /** Opens a tool the way a person would: through the search box. */
    tool: async (name) => {
      await page.keyboard.press('Control+k');
      await page.keyboard.type(name);
      await page.waitForTimeout(150);
      await page.keyboard.press('Enter');
      await view().getByRole('heading', { level: 1, name }).waitFor();
    },
    choose: async (...files) => {
      await app.answer(...files);
      await view()
        .getByRole('button', { name: /^Choose (files|a file)$/ })
        .click();
    },
    press: (name) => view().getByRole('button', { name, exact: true }).click(),
    saveAs: async (name) => {
      await view().getByText('Ready to save').waitFor({ timeout: 60000 });
      await app.answer(join(app.out, name));
      await view().getByRole('button', { name: 'Save as…' }).click();
      await view().getByText('Saved', { exact: true }).waitFor();
      return join(app.out, name);
    },
  };
};

const flows = {
  async images({ page, answer, shot, fx, view }) {
    const before = digest(join(fx, 'hills.jpg'));
    await shot('home');
    await answer('hills.jpg');
    await page
      .locator('.favs')
      .getByRole('button', { name: /Resize image/ })
      .click();
    await page.getByRole('heading', { name: 'Resize', exact: true }).waitFor();
    await page.waitForTimeout(2500);
    await shot('resize');
    await page.getByRole('tab', { name: 'Crop' }).click();
    await page.waitForTimeout(600);
    await shot('crop');
    await page.getByRole('button', { name: 'Home' }).click();
    await page
      .locator('.favs')
      .getByRole('button', { name: /Compress image/ })
      .click();
    await answer('portrait.jpg');
    await view().getByRole('button', { name: 'Choose a file' }).click();
    await page.waitForTimeout(3000);
    await shot('compress');
    assert.equal(digest(join(fx, 'hills.jpg')), before, 'the original changed');
  },

  async document({ page, answer, shot, out }) {
    const mode = (name) => page.locator('.strip').getByRole('tab', { name, exact: true }).click();
    await answer('survey.pdf');
    await page.getByRole('button', { name: 'Open files' }).click();
    await page.locator('.pages canvas').first().waitFor();
    await page.waitForTimeout(900);
    await shot('read');
    await mode('Edit original');
    await page.getByRole('button', { name: /Edit text: Annual report/ }).click();
    await page.keyboard.type('Yearly report for the walking routes');
    await page.keyboard.press('Enter');
    await page.getByRole('button', { name: /Edit text: Yearly report/ }).waitFor();
    await shot('edit');
    await mode('Redact');
    await page.getByLabel('Text to remove').fill('01 555 0100');
    await page.getByRole('button', { name: 'Mark', exact: true }).click();
    await page.getByText('1 area marked').waitFor();
    await page.getByRole('button', { name: 'Remove marked content' }).click();
    await page.getByText('0 areas marked').waitFor({ timeout: 20000 });
    await mode('Pages');
    await page.waitForTimeout(700);
    await shot('pages');
    await answer(join(out, 'edited.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    for (let i = 0; i < 40 && !existsSync(join(out, 'edited.pdf')); i++) await page.waitForTimeout(100);
    const raw = readFileSync(join(out, 'edited.pdf'), 'latin1');
    assert.ok(!raw.includes('01 555 0100') && !/foliofern|sorwar/i.test(raw), 'the copy contains text it must not');
  },

  async trust({ page, tool, choose, answer, view, press, saveAs, shot, out, home }) {
    const ssl = (...args) => execFileSync('openssl', args, { cwd: home, stdio: 'ignore' });
    ssl(
      'req',
      '-x509',
      '-newkey',
      'rsa:2048',
      '-nodes',
      '-keyout',
      'k.pem',
      '-out',
      'c.pem',
      '-days',
      '9',
      '-subj',
      '/CN=Ada Example',
    );
    ssl('pkcs12', '-export', '-inkey', 'k.pem', '-in', 'c.pem', '-out', 'ada.p12', '-passout', 'pass:synthetic');
    await tool('Sign with a certificate');
    await choose('survey.pdf');
    await answer(join(home, 'ada.p12'));
    await press('Choose…');
    await view().getByLabel('Certificate password').fill('synthetic');
    await press('Sign');
    const signed = await saveAs('signed.pdf');
    await tool('Check document');
    await choose(signed);
    await view().getByText('Unchanged since signing').waitFor();
    await shot('check');
    await tool('Split');
    await choose('survey.pdf');
    await press('Split');
    await view().getByText('Ready to save').waitFor();
    await answer(join(out, 'pages.zip'));
    await press('Save as one ZIP file…');
    await page.getByText('ZIP file saved').waitFor();
    assert.deepEqual(readdirSync(out).sort(), ['pages.zip', 'signed.pdf']);
  },

  async convert({ tool, choose, view, press, saveAs, shot, page }) {
    await tool('Remove background');
    await choose('portrait.jpg');
    await press('Remove background');
    await view().getByText('Ready to save').waitFor({ timeout: 60000 });
    await page.waitForTimeout(600);
    await shot('cutout');
    await tool('Contact sheet');
    await choose('hills.jpg', 'portrait.jpg', 'valley.png');
    await press('Create contact sheet');
    assert.ok(readFileSync(await saveAs('sheet.pdf'), 'latin1').startsWith('%PDF-'));
    await tool('Key sentences');
    await choose('survey.pdf');
    await press('Find key sentences');
    assert.match(readFileSync(await saveAs('key.md'), 'utf8'), /\(page \d+\)/);
    await tool('Page labels');
    await choose('survey.pdf');
    await press('Set labels');
    await saveAs('labels.pdf');
  },

  async batch({ page, answer, shot, out, tool, choose, press }) {
    await page.getByRole('button', { name: 'Batch', exact: true }).click();
    await answer('hills.jpg', 'valley.png', 'tall.webp', 'portrait.jpg', 'broken.jpg', 'mark.png');
    await page.getByRole('button', { name: 'Choose files' }).click();
    await page.waitForTimeout(800);
    await page.getByRole('combobox', { name: 'Size' }).selectOption('longest');
    await answer(out);
    await page.getByRole('button', { name: 'Run on 6 files' }).click();
    await page.getByText('5 done, 1 failed').waitFor({ timeout: 30000 });
    await shot('batch');
    assert.equal(readdirSync(out).length, 5);
    await tool('Compare documents');
    await choose('survey.pdf', 'survey-revised.pdf');
    await press('Compare');
    await page.getByText('pages changed').waitFor();
    await page.waitForTimeout(900);
    await shot('compare');
  },

  /** Nothing is cut off at the smallest supported window, and the keyboard reaches the main actions. */
  async access({ page, shot }) {
    await page.setViewportSize({ width: 1024, height: 640 });
    for (const name of ['Home', 'All tools', 'Batch', 'Settings']) {
      await page.getByRole('button', { name, exact: true }).first().click();
      await page.waitForTimeout(250);
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      assert.ok(wide <= 0, `${name} is ${wide}px too wide`);
      const nameless = await page.evaluate(() =>
        [...document.querySelectorAll('button, input, select, textarea, [role=tab]')]
          .filter(
            (e) =>
              e.checkVisibility() &&
              !(
                e.textContent.trim() ||
                e.getAttribute('aria-label') ||
                e.title ||
                e.labels?.length ||
                e.getAttribute('aria-labelledby')
              ),
          )
          .map((e) => e.outerHTML.slice(0, 120)),
      );
      assert.deepEqual(nameless, [], `${name} has controls without a name`);
      await shot(`small-${name.replace(' ', '-').toLowerCase()}`);
    }
    await page.getByRole('button', { name: 'Home', exact: true }).click();
    const reached = new Set();
    for (let i = 0; i < 40; i++) {
      await page.keyboard.press('Tab');
      reached.add(await page.evaluate(() => document.activeElement?.textContent?.trim()));
      if (i === 8) await shot('focus');
    }
    assert.ok(
      [...reached].some((t) => t?.includes('Open files')),
      'Open files can’t be reached with Tab',
    );
  },
};

if (shots) mkdirSync(shots, { recursive: true });
const wanted = process.argv.slice(2);
let failed = 0;
const one = async ([name, flow], port) => {
  const started = Date.now();
  const app = await launch({ port, theme: process.env.FF_THEME ?? 'light' });
  app.page.setDefaultTimeout(10000);
  try {
    await flow(helpers(app));
    assert.deepEqual(app.errors, [], 'the page reported errors');
    assert.deepEqual(app.remote, [], 'the page contacted another computer');
    console.log(`ok   ${name} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
  } catch (e) {
    failed++;
    console.log(`FAIL ${name}: ${e.message}`, app.errors, 'unanswered:', app.waiting());
    if (shots) await app.page.screenshot({ path: join(shots, `failed-${name}.png`) });
  } finally {
    await app.close();
  }
};
const list = Object.entries(flows).filter(([n]) => !wanted.length || wanted.includes(n));
// Two at a time keeps timing realistic on small machines.
let next = 0;
await Promise.all(
  [0, 1].map(async () => {
    while (next < list.length) {
      const i = next++;
      await one(list[i], 4820 + i);
    }
  }),
);
process.exitCode = failed ? 1 : 0;
