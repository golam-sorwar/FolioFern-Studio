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
    await mode('Edit original');
    const para = page.getByRole('button', { name: /^Edit paragraph: Fern cover/ });
    const low = page.getByRole('button', { name: /^Edit paragraph: Contact the survey/ });
    const before = await low.boundingBox();
    await para.click();
    const typing = page.getByRole('textbox', { name: /^Paragraph text/ });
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
    assert.equal(await panel.getByRole('button', { name: 'Bold' }).getAttribute('aria-pressed'), 'true');
    await typing.press('Escape');
    await typing.waitFor({ state: 'detached' });
    await shot('edit-done');

    await radio('Arrange');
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

  /** A missing language keeps its place, files are tried before they are kept, and nothing else stands in. */
  async languages({ page, answer, shot, out, post, tool, choose, press, view }) {
    const model = '/usr/share/tesseract-ocr/5/tessdata/por.traineddata';
    assert.ok(existsSync(model), 'this flow needs the Portuguese model of the system');
    await post('/call', {
      do: 'setSettings',
      settings: { ...(await post('/call', { do: 'settings' })), ocrLanguages: ['cym', 'eng'], ocrFavourites: ['ben'] },
    });
    await tool('Recognise text');
    await choose('scans.pdf');
    const chosen = view().getByRole('group', { name: 'Languages in the document' });
    await chosen.getByText('Welsh').waitFor();
    await chosen.getByText('Not installed').waitFor();
    await press('Recognise text');
    await view().getByText('Text recognition for Welsh isn’t installed').waitFor();
    await press('Back to settings');
    await view().getByRole('button', { name: 'Remove Welsh' }).click();
    const add = view().getByRole('searchbox', { name: 'Add a language' });
    await add.fill('bangla');
    await page.keyboard.press('Enter');
    await view().getByRole('button', { name: 'Move Bengali up' }).click();
    await shot('languages-chosen');
    await add.fill('gaeilge');
    await view().getByRole('button', { name: /^Irish/ }).click();
    const dialog = page.getByRole('dialog', { name: 'Recognition languages' });
    assert.equal(await dialog.getByRole('searchbox').inputValue(), 'gaeilge');
    await dialog.getByText(/^Not installed/).first().waitFor();
    writeFileSync(join(out, 'gle.traineddata'), 'this is no model');
    await answer(join(out, 'gle.traineddata'), model);
    await dialog.getByRole('button', { name: 'Add files…' }).click();
    await dialog.getByText('gle.traineddata wasn’t added').waitFor({ timeout: 30000 });
    await dialog.getByRole('searchbox').fill('português');
    await dialog.getByRole('button', { name: 'Remove Portuguese, Fast' }).waitFor();
    await shot('languages-dialog');
    await dialog.getByRole('button', { name: 'Remove Portuguese, Fast' }).click();
    await dialog.getByRole('button', { name: 'Remove Portuguese, Fast' }).waitFor({ state: 'detached' });
    assert.ok(existsSync(model), 'the file of the system was removed');
    await dialog.getByRole('button', { name: 'Done' }).click();
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('tab', { name: 'Text recognition' }).click();
    await page.getByRole('radio', { name: 'All', exact: true }).click();
    await page.getByRole('button', { name: 'Yiddish is a favourite' }).waitFor();
    await page.getByRole('button', { name: 'Check all' }).click();
    await page.getByText('Every language works').waitFor({ timeout: 60000 });
    await shot('settings-languages');
  },

  /** Uncertain words are shown with their picture, and what was typed is what the PDF says. */
  async review({ page, shot, tool, choose, press, saveAs, view }) {
    await tool('Check recognised text');
    await choose('scans.pdf');
    await press('Read the first page');
    const word = view().getByRole('textbox', { name: 'Text of this word' });
    await view().getByText(/\d+ uncertain word/).waitFor({ timeout: 60000 });
    await page.waitForTimeout(900);
    await shot('review');
    for (let i = 0; i < 40 && (await word.count()); i++) {
      const on = (await view().locator('.word.on').boundingBox()).y;
      const sheet = await view().locator('.surface').boundingBox();
      // Only the worn line is wrong; its first damaged word gets the name.
      await word.fill((on - sheet.y) / sheet.height > 0.6 && !(await view().getByRole('button', { name: 'Margareta' }).count()) ? 'Margareta' : '');
      await word.press('Enter');
      await page.waitForTimeout(60);
    }
    await view().getByText(/none uncertain/).waitFor();
    assert.ok(await view().getByRole('button', { name: 'Margareta' }).count(), 'the worn word was never offered');
    await view().getByRole('button', { name: 'Next page' }).click();
    await view().getByText('Page 2 of 2').waitFor();
    await view().getByRole('button', { name: 'Delivery', exact: true }).waitFor({ timeout: 60000 });
    await page.waitForTimeout(900);
    await view().getByRole('button', { name: 'receipt', exact: true }).click();
    await word.fill('receipt-two');
    await page.waitForTimeout(300);
    await shot('review-sideways');
    await word.press('Enter');
    await press('Create searchable PDF');
    const text = execFileSync('pdftotext', [await saveAs('checked.pdf'), '-']).toString();
    assert.equal(text.match(/Margareta/g)?.length, 1);
    assert.equal(text.match(/receipt-two/g)?.length, 1);
    assert.equal(text.match(/Delivery/g)?.length, 2);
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
