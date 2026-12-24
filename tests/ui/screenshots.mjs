/** Capture the shipping frontend with the real local broker and synthetic files. */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launch, root } from './app.mjs';

const output = process.env.FF_SHOTS || join(root, 'docs/screenshots');
const images = new Map();
async function capture(options, run) {
  const app = await launch({ scale: 2, ...options });
  const { page, answer } = app;
  /** Opens a tool through the search box, wherever its shortcut stands. */
  const tool = async (name) => {
    await page.keyboard.press('Control+k');
    await page.keyboard.type(name);
    await page.waitForTimeout(150);
    await page.keyboard.press('Enter');
  };
  try {
    const shot = async (name) => {
      await page.mouse.move(0, 0);
      await page.evaluate(() => document.fonts.ready);
      await page.waitForFunction(() => [...document.images].every((img) => img.complete && img.naturalWidth));
      await page.waitForTimeout(500);
      assert.equal(await page.title(), 'QuireHut');
      assert.deepEqual(app.remote, []);
      assert.deepEqual(app.errors, []);
      images.set(name, await page.screenshot({ animations: 'disabled', caret: 'hide' }));
      console.log(name);
    };
    await run({ page, answer, shot, tool, home: app.home });
  } finally {
    await app.close();
  }
}

await capture({ width: 1024, height: 640 }, ({ shot }) => shot('small-1024x640'));
await capture({ theme: 'dark' }, async ({ page, answer, shot, tool }) => {
  await shot('home-dark');
  await answer('hills.jpg');
  await tool('Resize image');
  await page.getByRole('heading', { name: 'Resize', exact: true }).waitFor();
  await page.waitForFunction(() => document.querySelector('canvas.checks')?.width > 300);
  const width = page.locator('label').filter({ hasText: /^Width/ }).locator('input').first();
  await width.fill('1600');
  await width.press('Tab');
  await page.locator('.total .big').filter({ hasText: /1600/ }).waitFor();
  await page.locator('.total .muted.num').filter({ hasText: /KB|MB|bytes/ }).waitFor();
  await shot('resize-dark');
});
await capture({}, async ({ page, answer, shot, tool }) => {
  await shot('home-light');
  await page.getByLabel('Main').getByRole('button', { name: 'All tools', exact: true }).click();
  await page.getByRole('heading', { level: 1, name: 'All tools' }).waitFor();
  await shot('all-tools');
  await tool('Compress image');
  await answer('portrait.jpg');
  await page.locator('.host:visible').getByRole('button', { name: 'Choose a file' }).click();
  await page.waitForTimeout(3000);
  await shot('compress');
});
await capture({ width: 1440, height: 900 }, async ({ page, answer, shot }) => {
  await answer('survey.pdf');
  await page.keyboard.press('Control+o');
  await page.locator('.pages canvas').first().waitFor();
  await page.locator('.strip').getByRole('tab', { name: 'Edit', exact: true }).click();
  await page.getByRole('radio', { name: 'Type', exact: true }).click();
  await page.getByRole('radio', { name: 'Flexible', exact: true }).click();
  await page.getByRole('button', { name: /^Edit paragraph: Fern cover/ }).click();
  await page.getByRole('textbox', { name: /^Paragraph text/ }).press('Control+End');
  await page.keyboard.type(' Volunteers from three villages have offered to help with the work.');
  await page.locator('.inspector').getByRole('group', { name: 'Style' }).waitFor();
  await shot('edit-pdf');
});
const notes = `# Garden plan

What to do *before* spring, and who does it.

| Work | Who | Hours |
| --- | --- | ---: |
| Repair the fence | Ada | 6 |
| Turn the compost | Ben | 3 |
| Order seeds | Ada | 1 |

\`\`\`mermaid
flowchart LR
  A[Order seeds] --> B[Sow indoors]
  B --> C{Frost over?}
  C -- yes --> D[Plant out]
  C -- no --> B
\`\`\`

- [x] Measure the beds
- [ ] Borrow a **wheelbarrow**
`;
await capture({}, async ({ page, answer, shot, tool, home }) => {
  const file = join(home, 'garden.md');
  writeFileSync(file, notes);
  await tool('Markdown Studio');
  const view = page.locator('.host:visible');
  await view.getByRole('heading', { level: 1, name: 'Markdown Studio' }).waitFor();
  await answer(file);
  await view.getByRole('button', { name: 'Open…' }).click();
  await view.getByRole('document').getByRole('heading', { name: 'Garden plan' }).waitFor();
  await view.getByRole('document').locator('svg, img').first().waitFor();
  await page.waitForTimeout(800);
  await shot('markdown');
});
mkdirSync(output, { recursive: true });
// The application packs its own pictures. WebP is a tenth of the size at this sharpness.
const raw = mkdtempSync(join(tmpdir(), 'ff-shots-'));
try {
  const files = [...images].map(([name, bytes]) => {
    writeFileSync(join(raw, name + '.png'), bytes);
    return join(raw, name + '.png');
  });
  const cli = join(root, 'target', process.env.FF_PROFILE ?? 'debug', process.platform === 'win32' ? 'quirehut-cli.exe' : 'quirehut-cli');
  const options = ['--to', 'webp', '--quality', '90', '--conflict', 'replace', '--name', '{stem}.{ext}'];
  execFileSync(cli, ['convert', ...options, '-o', output, ...files], { stdio: 'inherit' });
} finally {
  rmSync(raw, { recursive: true, force: true });
}
