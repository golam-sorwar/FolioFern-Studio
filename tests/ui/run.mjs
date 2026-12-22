/**
 * Complete workflows through the real page, broker and workers, driven in Chromium.
 * `node tests/ui/run.mjs [name…]`. Set FF_SHOTS to a folder to keep screenshots.
 * Every flow also fails on a script error, a blocked style, or a request that leaves this computer.
 */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { launch, root } from './app.mjs';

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
    tool: async (name, heading = name, level = 1) => {
      await page.keyboard.press('Control+k');
      await page.keyboard.type(name);
      await page.waitForTimeout(150);
      await page.keyboard.press('Enter');
      await view().getByRole('heading', { level, name: heading }).waitFor();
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

async function until(test, what) {
  for (let i = 0; i < 60; i++) {
    if (await test()) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  assert.fail(`never happened: ${what}`);
}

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
    await page.getByRole('radio', { name: 'Lines' }).click();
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

  async edit({ page, answer, shot, out }) {
    const mode = (name) => page.locator('.strip').getByRole('tab', { name, exact: true }).click();
    const radio = (name) => page.getByRole('radio', { name, exact: true }).click();
    const panel = page.locator('.inspector');
    await answer('survey.pdf');
    await page.getByRole('button', { name: 'Open files' }).click();
    await page.locator('.pages canvas').first().waitFor();
    // The tiles of the first page as one text, whatever order they were drawn in.
    const pixels = `[...document.querySelector('.pages canvas').parentElement.querySelectorAll('canvas')]
      .map((c) => c.style.cssText + c.toDataURL()).sort().join()`;
    await page.waitForTimeout(400);
    const seen = await page.evaluate(pixels);
    await mode('Edit original');
    // A double-click on text starts typing at that place, and nothing on the page moves.
    await page.getByRole('button', { name: /^Text: Fern cover/ }).dblclick();
    const typing = page.getByRole('textbox', { name: /^Paragraph text/ });
    await typing.waitFor();
    await page.locator('.edit .caret').waitFor();
    await page.waitForTimeout(400);
    assert.ok((await page.evaluate(pixels)) === seen, 'the page looks the same while a paragraph is open');
    await page.keyboard.type('x');
    await until(async () => (await page.evaluate(pixels)) !== seen, 'typing shows on the page');
    await page.keyboard.press('Control+z');
    await until(async () => (await page.evaluate(pixels)) === seen, 'undoing brings the exact page back');
    await page.keyboard.press('Escape');
    await typing.waitFor({ state: 'detached' });

    await radio('Type');
    await radio('Flexible');
    const para = page.getByRole('button', { name: /^Edit paragraph: Fern cover/ });
    const low = page.getByRole('button', { name: /^Edit paragraph: Contact the survey/ });
    const before = await low.boundingBox();
    await para.click();
    await typing.press('End');
    await typing.press('Control+End');
    await page.keyboard.type(' Volunteers from three villages have offered to help with the work, and tools are ready.');
    await panel.getByRole('group', { name: 'Style' }).waitFor();
    await shot('edit-text');
    // Style two words found by selecting them.
    await page.keyboard.press('Control+Home');
    for (let i = 0; i < 10; i++) await page.keyboard.press('Shift+ArrowRight');
    await panel.getByRole('button', { name: 'Bold' }).click();
    await panel.getByRole('button', { name: 'Apply', exact: true }).click();
    const now = page.getByRole('button', { name: /^Edit paragraph: Fern cover grew.*tools are ready\.$/ });
    await now.waitFor();
    const after = await low.boundingBox();
    assert.ok(after.y > before.y + 10, 'the text below makes room');
    await now.click();
    await typing.press('Control+Home');
    await until(
      async () => (await panel.getByRole('button', { name: 'Bold' }).getAttribute('aria-pressed')) === 'true',
      'the bar shows that the text is bold',
    );
    await typing.press('Escape');
    await typing.waitFor({ state: 'detached' });
    await shot('edit-done');

    await radio('Select');
    const pic = page.getByRole('button', { name: 'Picture 1', exact: true });
    const was = await pic.boundingBox();
    await page.mouse.move(was.x + was.width / 2, was.y + was.height / 2);
    await page.mouse.down();
    await page.mouse.move(was.x + was.width / 2 + 30, was.y + was.height / 2 + 6, { steps: 4 });
    await page.mouse.up();
    await page.waitForFunction((x) => document.querySelector('.spot.picture')?.getBoundingClientRect().x > x + 20, was.x);
    await panel.getByRole('heading', { name: 'Picture' }).waitFor();
    await shot('arrange');
    await panel.getByRole('button', { name: 'Duplicate' }).click();
    await page.getByRole('button', { name: 'Picture 2', exact: true }).waitFor();
    await page.keyboard.press('Delete');
    await page.getByRole('button', { name: 'Picture 2', exact: true }).waitFor({ state: 'detached' });
    await page.getByRole('button', { name: /^Text: Summary/ }).click();
    await panel.getByRole('button', { name: 'Turn right' }).click();
    await page.waitForFunction(() => {
      const b = document.querySelector('.held')?.getBoundingClientRect();
      return b && b.height > b.width;
    });
    await page.getByRole('button', { name: 'Undo' }).click();
    await page.waitForFunction(() => [...document.querySelectorAll('.spot.text')].every((e) => e.offsetWidth > e.offsetHeight));
    await answer(join(out, 'edited.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    for (let i = 0; i < 40 && !existsSync(join(out, 'edited.pdf')); i++) await page.waitForTimeout(100);
    const said = execFileSync('pdftotext', ['-layout', join(out, 'edited.pdf'), '-']).toString();
    assert.match(said.replace(/\s+/g, ' '), /Fern cover grew on .* next season\. Volunteers from three villages .* ready\. Contact the survey/);
  },

  /** Changes laid over the original, and still there after the application was killed. */
  async recovery({ page, answer, shot, crash }) {
    const mode = (name) => page.locator('.strip').getByRole('tab', { name, exact: true }).click();
    await answer('survey.pdf');
    await page.getByRole('button', { name: 'Open files' }).click();
    await page.locator('.pages canvas').first().waitFor();
    const compare = page.getByRole('button', { name: 'Compare with the original' });
    assert.ok(await compare.isDisabled(), 'nothing to compare yet');
    await mode('Edit original');
    await page.getByRole('button', { name: /^Text: Annual report/ }).click();
    await page.keyboard.press('Delete');
    await page.getByRole('button', { name: /^Text: Annual report/ }).waitFor({ state: 'detached' });
    await mode('Read');
    await compare.click();
    const divider = page.getByRole('slider', { name: 'Original and edited' }).first();
    await page.locator('.was canvas').first().waitFor();
    await divider.focus();
    await page.keyboard.press('ArrowRight');
    assert.equal(await divider.getAttribute('aria-valuenow'), '52');
    await page.waitForTimeout(400);
    await shot('compare');
    // The two sides show the page before and after: the deleted line is there on one side only.
    const dark = (before) =>
      page.evaluate((b) => {
        const first = document.querySelector('.pages .page');
        let n = 0;
        for (const c of first.querySelectorAll('canvas')) {
          if (!!c.closest('.was') !== b) continue;
          const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
          for (let i = 0; i < d.length; i += 4) if (d[i] < 160 && d[i + 1] < 160) n++;
        }
        return n;
      }, before);
    await until(async () => (await dark(true)) > (await dark(false)) + 50, 'the original has more on it');
    await page.keyboard.press('Escape');
    await divider.waitFor({ state: 'detached' });

    await crash();
    await page.getByRole('heading', { name: 'Changes that weren’t saved' }).waitFor();
    await shot('recovery');
    await page.getByRole('button', { name: 'Open survey.pdf with its changes' }).click();
    await page.locator('.pages canvas').first().waitFor();
    await page.getByText('Unsaved changes', { exact: true }).waitFor();
    await mode('Edit original');
    await page.getByRole('button', { name: /^Text: Valley Survey/ }).waitFor();
    assert.equal(await page.getByRole('button', { name: /^Text: Annual report/ }).count(), 0);
    await page.getByRole('button', { name: 'Undo' }).click();
    await page.getByRole('button', { name: /^Text: Annual report/ }).waitFor();
    // With everything undone nothing is kept.
    await crash();
    await page.waitForTimeout(300);
    assert.equal(await page.getByRole('heading', { name: 'Changes that weren’t saved' }).count(), 0);
  },

  /** Columns edited as one text. */
  async columns({ page, answer, shot, out }) {
    await answer(join(root, 'crates/pdf/tests/made/columns.pdf'));
    await page.getByRole('button', { name: 'Open files' }).click();
    await page.locator('.pages canvas').first().waitFor();
    await page.locator('.strip').getByRole('tab', { name: 'Edit original', exact: true }).click();
    const text = (start) => page.getByRole('button', { name: new RegExp(`^Text: ${start}`) });
    // Chosen in any order; they are read by column.
    await text('northern').click();
    await text('The valley').click({ modifiers: ['Shift'] });
    await text('full data').click({ modifiers: ['Shift'] });
    await page.getByRole('button', { name: 'Edit as one text' }).click();
    const typing = page.getByRole('textbox', { name: /^Paragraph text/ });
    await typing.waitFor();
    await page.locator('.edit .sel').first().waitFor();
    await typing.press('Control+Home');
    await page.keyboard.type('After a long and rather wet winter, the surveyors returned. ');
    await page.waitForTimeout(700);
    await shot('columns');
    await page.locator('.inspector').getByRole('button', { name: 'Apply', exact: true }).click();
    await typing.waitFor({ state: 'detached' });
    await text('After a long').waitFor();
    await answer(join(out, 'columns.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    await until(() => existsSync(join(out, 'columns.pdf')), 'the copy is saved');
    const words = execFileSync('pdftotext', ['-raw', join(out, 'columns.pdf'), '-']).toString().replace(/\s+/g, ' ');
    assert.ok(words.includes('surveyors returned. The valley survey covered') && words.includes('read at the office.'), words);
  },

  async objects({ page, answer, shot, out }) {
    const panel = page.locator('.inspector');
    // Nothing stands anywhere while a page is being read again.
    const place = async (l) => (await l.boundingBox()) ?? { x: NaN, y: NaN, width: NaN, height: NaN };
    await answer('survey.pdf');
    await page.getByRole('button', { name: 'Open files' }).click();
    await page.locator('.pages canvas').first().waitFor();
    await page.locator('.strip').getByRole('tab', { name: 'Edit original', exact: true }).click();
    const pic = page.getByRole('button', { name: 'Picture 1', exact: true });
    const title = page.getByRole('button', { name: /^Text: / }).first();
    await pic.waitFor();

    // One thing lines up with the page.
    await pic.click();
    await panel.getByRole('button', { name: 'Align left edges' }).click();
    const edge = await page.locator('.pages .layer').first().boundingBox();
    await until(async () => Math.abs((await place(pic)).x - edge.x) < 1.5, 'the picture stands at the left edge');

    // Two things move as one once they are grouped, and undoing keeps them together.
    await title.click({ modifiers: ['Shift'] });
    await panel.getByRole('heading', { name: '2 items selected' }).waitFor();
    await panel.getByRole('button', { name: 'Group', exact: true }).click();
    await page.keyboard.press('Escape');
    await title.click();
    await panel.getByRole('heading', { name: '2 items selected' }).waitFor();
    const before = [await place(pic), await place(title)];
    for (let i = 0; i < 6; i++) await page.locator('.held').press('Shift+ArrowDown');
    await until(async () => (await place(pic)).y > before[0].y + 20, 'the group moves');
    const moved = [await place(pic), await place(title)];
    assert.ok(Math.abs(moved[0].y - before[0].y - (moved[1].y - before[1].y)) < 1.5, 'both by the same distance');
    await page.getByRole('button', { name: 'Undo' }).click();
    await until(async () => Math.abs((await place(pic)).y - before[0].y) < 1, 'undone');
    await title.click();
    await panel.getByRole('heading', { name: '2 items selected' }).waitFor();
    await panel.getByRole('button', { name: 'Ungroup' }).click();
    await page.keyboard.press('Escape');

    // Dragging near something shows a guide and lands exactly on it.
    const goal = await place(title),
      from = await place(pic);
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(from.x + from.width / 2 + goal.x - from.x + 3, from.y + from.height / 2 + 9, { steps: 5 });
    await page.locator('.guide.x').waitFor();
    await shot('snapping');
    await page.mouse.up();
    await until(async () => Math.abs((await place(pic)).x - goal.x) < 1, 'the picture lines up with the text');

    // Locked things stay.
    await panel.getByRole('button', { name: 'Lock', exact: true }).click();
    const fixed = await place(pic);
    await page.mouse.move(fixed.x + 30, fixed.y + 30);
    await page.mouse.down();
    await page.mouse.move(fixed.x + 90, fixed.y + 60, { steps: 4 });
    await page.mouse.up();
    await page.keyboard.press('Delete');
    await page.waitForTimeout(400);
    assert.deepEqual(await place(pic), fixed);
    await panel.getByRole('button', { name: 'Unlock' }).click();

    // A guide from the ruler, then a crop that can be taken back.
    await panel.getByRole('button', { name: 'Rulers' }).click();
    const ruler = await page.locator('.ruler.y').first().boundingBox();
    await page.mouse.move(ruler.x + 8, ruler.y + 200);
    await page.mouse.down();
    await page.mouse.move(ruler.x + 120, ruler.y + 200, { steps: 3 });
    await page.mouse.up();
    await page.getByRole('separator', { name: /^Guide at/ }).waitFor();
    await shot('rulers');
    await panel.getByRole('button', { name: 'Crop…' }).click();
    const corner = page.getByRole('group', { name: /^Visible part/ }).getByRole('button', { name: /^bottom right/i });
    const c = await corner.boundingBox();
    await page.mouse.move(c.x + c.width / 2, c.y + c.height / 2);
    await page.mouse.down();
    await page.mouse.move(c.x + c.width / 2 - fixed.width / 2, c.y + c.height / 2 - fixed.height / 2, { steps: 4 });
    await page.mouse.up();
    await shot('crop');
    await panel.getByRole('button', { name: 'Crop', exact: true }).click();
    await until(async () => Math.abs((await place(pic)).width - fixed.width / 2) < 3, 'half of the picture shows');
    await pic.click();
    await panel.getByRole('button', { name: 'Show all of it' }).click();
    await until(async () => Math.abs((await place(pic)).width - fixed.width) < 1.5, 'all of it shows again');

    // Every match is listed first; what is unticked stays.
    await panel.getByRole('button', { name: 'Find and replace…' }).click();
    await panel.getByLabel('Find', { exact: true }).fill('survey');
    await panel.getByLabel('Replace with').fill('Moss');
    await panel.getByRole('button', { name: 'List matches' }).click();
    const said = panel.getByText(/\d+ match(es)?\. \d+ will be replaced/);
    await said.waitFor();
    const n = Number((await said.textContent()).match(/\d+/)[0]);
    assert.ok(n > 1, 'several matches');
    await panel.getByRole('checkbox', { name: /^Replace match 1 / }).uncheck();
    await shot('replace');
    await panel.getByRole('button', { name: `Replace ${n - 1}`, exact: true }).click();
    await page.getByText(new RegExp(`${n - 1} match(es)? replaced`)).waitFor();
    await answer(join(out, 'objects.pdf'));
    await page.getByRole('button', { name: 'Save a copy' }).click();
    await until(() => existsSync(join(out, 'objects.pdf')), 'saved');
    const text = execFileSync('pdftotext', [join(out, 'objects.pdf'), '-']).toString();
    assert.equal(text.match(/Moss/g)?.length, n - 1);
    assert.equal(text.match(/survey/gi)?.length, 1);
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

  /** A photographed page is found, corrected by hand, cleaned and drawn on; then many go into one PDF. */
  async scan({ page, tool, choose, answer, view, press, out, saveAs, shot, fx }) {
    const before = digest(join(fx, 'page-photo.jpg'));
    await answer('page-photo.jpg');
    await tool('Straighten a page photo', 'Scan clean-up', 2);
    await press('Straighten the page');
    const corner = page.getByRole('button', { name: 'Top left corner' });
    await corner.waitFor();
    assert.equal(await page.getByText('No clear page edge was found').count(), 0, 'the sheet is recognised');
    await corner.focus();
    await page.keyboard.press('ArrowRight');
    await shot('corners');
    await press('Show the result');
    await view().getByRole('radio', { name: 'Colour' }).click();
    await page.waitForTimeout(700);
    await shot('scan');
    await page.getByRole('tab', { name: 'Rotate' }).click();
    await view().getByRole('button', { name: 'Right' }).click();
    await page.getByRole('tab', { name: 'Mark up' }).click();
    await view().getByRole('radio', { name: 'Shapes' }).click();
    await view().getByRole('radio', { name: 'Circle' }).click();
    const box = await view().locator('.marks').boundingBox();
    await page.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.3);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.5, { steps: 4 });
    await page.mouse.up();
    await view().getByRole('button', { name: 'Remove selected shape' }).waitFor();
    await page.waitForTimeout(700);
    await shot('shapes');
    await answer(join(out, 'flat.jpg'));
    await press('Save a copy');
    for (let i = 0; i < 60 && !existsSync(join(out, 'flat.jpg')); i++) await page.waitForTimeout(100);
    assert.ok(existsSync(join(out, 'flat.jpg')));
    assert.equal(digest(join(fx, 'page-photo.jpg')), before);
    await tool('Images to PDF');
    await choose('page-photo.jpg', 'fax.tif');
    await view()
      .getByRole('switch', { name: /Straighten photographed pages/ })
      .click();
    await press('Create PDF');
    await saveAs('scans.pdf');
    await answer(join(out, 'scans.pdf'));
    await page.getByRole('button', { name: 'Home', exact: true }).click();
    await page.getByRole('button', { name: 'Open files' }).click();
    await view().getByText('Page 1 of 4').waitFor();
    await view().getByRole('button', { name: 'Two pages' }).click();
    await page.waitForTimeout(500);
    await shot('facing');
    await view().getByRole('button', { name: 'Full screen' }).click();
    const full = page.getByRole('dialog', { name: 'Full screen' });
    await full.getByText('1 of 4').waitFor();
    await page.keyboard.press('ArrowRight');
    await full.getByText('2 of 4').waitFor();
    await page.keyboard.press('End');
    await full.getByText('4 of 4').waitFor();
    await page.keyboard.press('Escape');
    await full.waitFor({ state: 'detached' });
  },

  /** Answers leave as a spreadsheet and come back as one finished form per row. */
  async forms({ tool, choose, answer, view, press, saveAs, shot, page, out, home }) {
    await tool('Form data to a file');
    await choose('form.pdf');
    await press('Save data');
    const csv = readFileSync(await saveAs('form.csv'), 'utf8');
    const heads = csv.replace('\uFEFF', '').split('\r\n')[0].split(',');
    assert.ok(heads.includes('name') && heads.includes('news'), csv);
    writeFileSync(join(home, 'people.csv'), 'name,news\nAna Ñandú,true\n"Bo, Li",false\n');
    await tool('Fill many copies of a form');
    await choose('form.pdf');
    await answer(join(home, 'people.csv'));
    await press('Choose…');
    await view().getByLabel('Name files after this column').fill('name');
    await press('Fill forms');
    await view().getByText('Ready to save').waitFor();
    await shot('forms');
    await answer(join(out, 'all.zip'));
    await press('Save as one ZIP file…');
    await page.getByText('ZIP file saved').waitFor();
    assert.ok(readFileSync(join(out, 'all.zip')).includes('form-filled-Ana Ñandú.pdf'));
    // Reloading would lose everything that is not saved.
    await page.evaluate(() => (window.kept = true));
    await page.keyboard.press('Control+r');
    await page.keyboard.press('F5');
    await page.waitForTimeout(300);
    assert.ok(await page.evaluate(() => window.kept), 'the window was reloaded');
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
      await one(list[i], (Number(process.env.FF_PORT) || 4820) + i);
    }
  }),
);
process.exitCode = failed ? 1 : 0;
