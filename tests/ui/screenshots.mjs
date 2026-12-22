/** Capture the shipping frontend with the real local broker and synthetic files. */
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, root } from './app.mjs';

const output = process.env.FF_SHOTS || join(root, 'docs/screenshots');
const images = new Map();
async function capture(options, run) {
  const app = await launch(options);
  const { page, answer } = app;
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
    await run({ page, answer, shot });
  } finally {
    await app.close();
  }
}

await capture({ width: 1024, height: 640 }, ({ shot }) => shot('small-1024x640'));
await capture({ theme: 'dark' }, async ({ page, answer, shot }) => {
  await shot('home-dark');
  await answer('hills.jpg');
  await page.locator('.favs').getByRole('button', { name: /Resize image/ }).click();
  await page.getByRole('heading', { name: 'Resize', exact: true }).waitFor();
  await page.waitForFunction(() => document.querySelector('canvas.checks')?.width > 300);
  const width = page.locator('label').filter({ hasText: /^Width/ }).locator('input').first();
  await width.fill('1600');
  await width.press('Tab');
  await page.locator('.total .big').filter({ hasText: /1600/ }).waitFor();
  await page.locator('.total .muted.num').filter({ hasText: /KB|MB|bytes/ }).waitFor();
  await shot('resize-dark');
});
await capture({}, async ({ page, answer, shot }) => {
  await shot('home-light');
  await page.locator('.favs').getByRole('button', { name: /Compress image/ }).click();
  await answer('portrait.jpg');
  await page.locator('.host:visible').getByRole('button', { name: 'Choose a file' }).click();
  await page.waitForTimeout(3000);
  await shot('compress');
});
await capture({}, async ({ page, answer, shot }) => {
  await answer('survey.pdf');
  await page.getByRole('button', { name: 'Open files' }).click();
  await page.locator('.pages canvas').first().waitFor();
  await page.locator('.strip').getByRole('tab', { name: 'Edit original', exact: true }).click();
  await page.getByRole('radio', { name: 'Type', exact: true }).click();
  await page.getByRole('radio', { name: 'Flexible', exact: true }).click();
  await page.getByRole('button', { name: /^Edit paragraph: Fern cover/ }).click();
  await page.getByRole('textbox', { name: /^Paragraph text/ }).press('Control+End');
  await page.keyboard.type(' Volunteers from three villages have offered to help with the work.');
  await page.locator('.inspector').getByRole('group', { name: 'Style' }).waitFor();
  await shot('edit-pdf');
});
mkdirSync(output, { recursive: true });
for (const [name, bytes] of images) writeFileSync(join(output, name + '.png'), bytes);
